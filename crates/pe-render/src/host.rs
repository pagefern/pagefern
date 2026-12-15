//! The isolated renderer: a child process running the worker, and the
//! parent-side proxy that talks to it, restarts it after a crash and replays
//! what was lost.
//!
//! Crash handling, in order:
//! 1. Before every request and every tile, the host writes and flushes a
//!    `Busy` frame, so the parent knows what the worker was doing when the
//!    stream ended.
//! 2. When the stream ends, the parent fails the request that was running
//!    (or marks the page whose tile was rendering as failed, so it is never
//!    tried again), starts a new host, reopens every document under its old
//!    id, and resends the requests and tiles that had no answer yet.
//! 3. More than five crashes in thirty seconds means something is wrong
//!    beyond one bad page; the proxy then stops and every call fails with
//!    `WorkerGone`.

use crate::protocol::{Busy, Call, FromHost, Reply, Source, ToHost, read_frame, write_frame};
use crate::worker::{self, Hooks, Msg};
use crate::{DocId, RenderError, Result, TileKey, TileResult, find_pdfium_library};
use crossbeam_channel::{Sender, bounded, unbounded};
use std::collections::{HashMap, HashSet, VecDeque};
use std::ffi::OsStr;
use std::io::{self, BufReader, BufWriter, Stdout, Write};
use std::path::PathBuf;
use std::process::{Child, ChildStdin, ChildStdout, Command, Stdio};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, Instant};

/// First argument that turns a program into a render host.
pub const HOST_FLAG: &str = "--pe-render-host";

const MAX_RESTARTS: usize = 5;
const RESTART_WINDOW: Duration = Duration::from_secs(30);

/// Which executable runs the isolated renderer.
#[derive(Debug, Clone)]
pub enum HostExe {
    /// This program, started again with [`HOST_FLAG`]. The program must call
    /// [`run_host_if_requested`] at the top of `main`.
    CurrentExe,
    /// Another executable that does the same, such as `pe-render-host`.
    Path(PathBuf),
}

/// Call first thing in `main`. If this process was started as a render host,
/// it serves requests on stdin and stdout and exits when the parent goes away;
/// otherwise it returns at once.
pub fn run_host_if_requested() {
    let mut args = std::env::args_os().skip(1);
    if args.next().as_deref() != Some(OsStr::new(HOST_FLAG)) {
        return;
    }
    let library = args.next().map(PathBuf::from).filter(|p| !p.as_os_str().is_empty());
    host_main(library);
    std::process::exit(0);
}

type Out = Arc<Mutex<BufWriter<Stdout>>>;

fn send(out: &Out, msg: &FromHost) -> bool {
    let mut w = out.lock().unwrap_or_else(|e| e.into_inner());
    write_frame(&mut *w, msg).is_ok() && w.flush().is_ok()
}

fn host_main(library: Option<PathBuf>) {
    let out: Out = Arc::new(Mutex::new(BufWriter::new(io::stdout())));
    let (tx, rx) = unbounded::<Msg>();
    let (ready_tx, ready_rx) = bounded(1);
    let busy_out = out.clone();
    let hooks = Hooks {
        busy: Some(Box::new(move |b| {
            send(&busy_out, &FromHost::Busy(b));
        })),
        allow_crash: true,
    };
    std::thread::spawn(move || worker::run(library, rx, ready_tx, hooks));
    let ready = ready_rx.recv().unwrap_or(Err(RenderError::WorkerGone));
    let ok = ready.is_ok();
    send(&out, &FromHost::Ready(ready));
    if !ok {
        return;
    }

    let (reply_tx, reply_rx) = unbounded::<(u64, Reply)>();
    let reply_out = out.clone();
    std::thread::spawn(move || {
        for (id, reply) in reply_rx {
            if !send(&reply_out, &FromHost::Reply { id, reply }) {
                break;
            }
        }
    });

    let mut tile_txs: HashMap<u64, Sender<TileResult>> = HashMap::new();
    let mut stdin = BufReader::new(io::stdin().lock());
    // Ends when the parent goes away or the stream breaks.
    while let Ok(Some(msg)) = read_frame::<ToHost>(&mut stdin) {
        let msg = match msg {
            ToHost::Call { id, call } => Msg::Call { id, call, reply: reply_tx.clone() },
            ToHost::Close { doc } => Msg::Close { doc },
            ToHost::Generation { handle, generation } => Msg::Generation { handle, generation },
            ToHost::Tiles { handle, keys, generation } => {
                let results = tile_txs
                    .entry(handle)
                    .or_insert_with(|| {
                        let (t, r) = unbounded::<TileResult>();
                        let tile_out = out.clone();
                        std::thread::spawn(move || {
                            for result in r {
                                if !send(&tile_out, &FromHost::Tile { handle, result }) {
                                    break;
                                }
                            }
                        });
                        t
                    })
                    .clone();
                Msg::Tiles { handle, keys, generation, results }
            }
        };
        if tx.send(msg).is_err() {
            break;
        }
    }
}

struct Pending {
    call: Call,
    /// `None` for the proxy's own calls (reopening documents after a restart).
    reply: Option<Sender<Reply>>,
}

struct HandleState {
    results: Sender<TileResult>,
    generation: u64,
    /// Tiles sent to the host with no result yet, and their generation.
    inflight: HashMap<TileKey, u64>,
}

struct State {
    epoch: u64,
    stdin: Option<BufWriter<ChildStdin>>,
    child: Option<Child>,
    next_id: u64,
    pending: HashMap<u64, Pending>,
    handles: HashMap<u64, HandleState>,
    docs: HashMap<DocId, (Source, Option<String>)>,
    busy: Option<Busy>,
    failed_pages: HashSet<(DocId, usize)>,
    /// Edits, undos, redos and history changes that succeeded, per document, replayed in
    /// order after a restart so the reopened document has the same changes.
    edits: HashMap<DocId, Vec<Call>>,
    recent_restarts: VecDeque<Instant>,
    gone: bool,
}

pub(crate) struct Proxy {
    state: Mutex<State>,
    restarts: AtomicU64,
    library: Option<PathBuf>,
    exe: HostExe,
}

impl Proxy {
    pub(crate) fn start(library: Option<PathBuf>, exe: HostExe) -> io::Result<Arc<Self>> {
        let proxy = Arc::new(Proxy {
            state: Mutex::new(State {
                epoch: 0,
                stdin: None,
                child: None,
                next_id: 1,
                pending: HashMap::new(),
                handles: HashMap::new(),
                docs: HashMap::new(),
                busy: None,
                failed_pages: HashSet::new(),
                edits: HashMap::new(),
                recent_restarts: VecDeque::new(),
                gone: false,
            }),
            restarts: AtomicU64::new(0),
            library: library.or_else(find_pdfium_library),
            exe,
        });
        {
            let mut st = proxy.lock();
            proxy.spawn(&mut st)?;
        }
        Ok(proxy)
    }

    fn lock(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(|e| e.into_inner())
    }

    pub(crate) fn restart_count(&self) -> u64 {
        self.restarts.load(Ordering::SeqCst)
    }

    fn spawn(self: &Arc<Self>, st: &mut State) -> io::Result<()> {
        let exe = match &self.exe {
            HostExe::CurrentExe => std::env::current_exe()?,
            HostExe::Path(p) => p.clone(),
        };
        let mut cmd = Command::new(exe);
        cmd.arg(HOST_FLAG)
            .arg(self.library.as_ref().map(|p| p.as_os_str().to_owned()).unwrap_or_default())
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::inherit());
        let mut child = cmd.spawn()?;
        let stdin = child.stdin.take().ok_or_else(|| io::Error::other("no stdin"))?;
        let stdout = child.stdout.take().ok_or_else(|| io::Error::other("no stdout"))?;
        let mut stdout = BufReader::new(stdout);
        match read_frame::<FromHost>(&mut stdout) {
            Ok(Some(FromHost::Ready(Ok(())))) => {}
            Ok(Some(FromHost::Ready(Err(e)))) => {
                let _ = child.wait();
                return Err(io::Error::other(e.to_string()));
            }
            _ => {
                let _ = child.kill();
                let _ = child.wait();
                return Err(io::Error::other("the render host did not start"));
            }
        }
        st.epoch += 1;
        st.stdin = Some(BufWriter::new(stdin));
        st.child = Some(child);
        st.busy = None;
        let epoch = st.epoch;
        let me = Arc::clone(self);
        std::thread::Builder::new()
            .name("pdfium-host-reader".into())
            .spawn(move || me.read_loop(epoch, stdout))?;
        Ok(())
    }

    fn write(st: &mut State, msg: &ToHost) {
        if let Some(w) = st.stdin.as_mut() {
            // A failed write means the host died; the reader sees the end of
            // its stream and restarts it, replaying this message.
            let _ = write_frame(w, msg).and_then(|_| w.flush());
        }
    }

    fn read_loop(self: Arc<Self>, epoch: u64, mut stdout: BufReader<ChildStdout>) {
        loop {
            match read_frame::<FromHost>(&mut stdout) {
                Ok(Some(msg)) => self.on_message(epoch, msg),
                _ => {
                    self.on_exit(epoch);
                    return;
                }
            }
        }
    }

    fn on_message(&self, epoch: u64, msg: FromHost) {
        let mut st = self.lock();
        if st.epoch != epoch {
            return;
        }
        match msg {
            FromHost::Ready(_) => {}
            FromHost::Busy(b) => st.busy = Some(b),
            FromHost::Reply { id, reply } => {
                if let Some(p) = st.pending.remove(&id) {
                    if let (Call::Open { source, password, .. }, Reply::Opened(info)) = (&p.call, &reply) {
                        st.docs.insert(info.id, (source.clone(), password.clone()));
                    }
                    if let (
                        Call::Edit { doc, .. }
                        | Call::Undo { doc }
                        | Call::Redo { doc }
                        | Call::ReplaceEdit { doc, .. }
                        | Call::RemoveEdit { doc, .. },
                        Reply::Edited(..),
                    ) =
                        (&p.call, &reply)
                        && p.reply.is_some()
                    {
                        st.edits.entry(*doc).or_default().push(p.call.clone());
                        // Page numbers may have shifted.
                        let doc = *doc;
                        st.failed_pages.retain(|(d, _)| *d != doc);
                    }
                    if let Some(tx) = p.reply {
                        let _ = tx.send(reply);
                    }
                }
            }
            FromHost::Tile { handle, result } => {
                if let Some(h) = st.handles.get_mut(&handle) {
                    if h.inflight.get(&result.key) == Some(&result.generation) {
                        h.inflight.remove(&result.key);
                    }
                    let _ = h.results.send(result);
                }
            }
        }
    }

    fn on_exit(self: &Arc<Self>, epoch: u64) {
        let mut st = self.lock();
        if st.epoch != epoch || st.gone {
            return;
        }
        st.stdin = None;
        if let Some(mut child) = st.child.take() {
            let _ = child.wait();
        }
        log::warn!("render host exited unexpectedly; restarting");

        // Count the restart before anyone hears of the crash: a caller woken by
        // the failed reply below may read the count straight away (on Windows it
        // usually does, before this thread gets to run again).
        let now = Instant::now();
        st.recent_restarts.retain(|t| now.duration_since(*t) < RESTART_WINDOW);
        let giving_up = st.recent_restarts.len() >= MAX_RESTARTS;
        if !giving_up {
            st.recent_restarts.push_back(now);
            self.restarts.fetch_add(1, Ordering::SeqCst);
        }

        match st.busy.take() {
            Some(Busy::Tile { handle, key }) => {
                st.failed_pages.insert((key.doc, key.page));
                if let Some(h) = st.handles.get_mut(&handle) {
                    let generation = h.inflight.remove(&key).unwrap_or(h.generation);
                    let _ = h.results.send(TileResult {
                        key,
                        generation,
                        image: Err(RenderError::PageFailed(key.page).to_string()),
                    });
                }
            }
            Some(Busy::Call(id)) => {
                if let Some(p) = st.pending.remove(&id)
                    && let Some(tx) = p.reply {
                        let _ = tx.send(Reply::Err(RenderError::RendererCrashed));
                    }
            }
            None => {}
        }

        if giving_up {
            log::error!("render host crashed {MAX_RESTARTS} times in {RESTART_WINDOW:?}; giving up");
            Self::give_up(&mut st);
            return;
        }
        if let Err(e) = self.spawn(&mut st) {
            log::error!("could not restart the render host: {e}");
            Self::give_up(&mut st);
            return;
        }

        // Reopen documents first: the host handles messages in order, so the
        // replayed requests below find them open.
        let docs: Vec<_> = st.docs.iter().map(|(id, (s, p))| (*id, s.clone(), p.clone())).collect();
        for (doc, source, password) in docs {
            let id = st.next_id;
            st.next_id += 1;
            let call = Call::Open { source, password, id: Some(doc) };
            st.pending.insert(id, Pending { call: call.clone(), reply: None });
            Self::write(&mut st, &ToHost::Call { id, call });
        }
        let edits: Vec<Call> = st.edits.values().flatten().cloned().collect();
        for call in edits {
            let id = st.next_id;
            st.next_id += 1;
            st.pending.insert(id, Pending { call: call.clone(), reply: None });
            Self::write(&mut st, &ToHost::Call { id, call });
        }

        let mut replay: Vec<(u64, Call)> = st
            .pending
            .iter()
            .filter(|(_, p)| p.reply.is_some())
            .map(|(id, p)| (*id, p.call.clone()))
            .collect();
        replay.sort_by_key(|(id, _)| *id);
        for (id, call) in replay {
            Self::write(&mut st, &ToHost::Call { id, call });
        }

        let handles: Vec<(u64, u64, Vec<TileKey>)> = st
            .handles
            .iter()
            .map(|(handle, h)| {
                let keys = h
                    .inflight
                    .iter()
                    .filter(|(k, g)| **g >= h.generation && !st.failed_pages.contains(&(k.doc, k.page)))
                    .map(|(k, _)| *k)
                    .collect();
                (*handle, h.generation, keys)
            })
            .collect();
        for (handle, generation, keys) in handles {
            Self::write(&mut st, &ToHost::Generation { handle, generation });
            if !keys.is_empty() {
                Self::write(&mut st, &ToHost::Tiles { handle, keys, generation });
            }
        }
    }

    fn give_up(st: &mut State) {
        st.gone = true;
        st.stdin = None;
        for (_, p) in st.pending.drain() {
            if let Some(tx) = p.reply {
                let _ = tx.send(Reply::Err(RenderError::WorkerGone));
            }
        }
        for h in st.handles.values_mut() {
            for (key, generation) in h.inflight.drain() {
                let _ = h.results.send(TileResult {
                    key,
                    generation,
                    image: Err(RenderError::WorkerGone.to_string()),
                });
            }
        }
    }

    pub(crate) fn call(&self, call: Call) -> Result<Reply> {
        let (tx, rx) = bounded(1);
        {
            let mut st = self.lock();
            if st.gone {
                return Err(RenderError::WorkerGone);
            }
            if let Some((doc, page)) = call_page(&call)
                && st.failed_pages.contains(&(doc, page)) {
                    return Err(RenderError::PageFailed(page));
                }
            let id = st.next_id;
            st.next_id += 1;
            st.pending.insert(id, Pending { call: call.clone(), reply: Some(tx) });
            Self::write(&mut st, &ToHost::Call { id, call });
        }
        rx.recv().map_err(|_| RenderError::WorkerGone)
    }

    pub(crate) fn close(&self, doc: DocId) {
        let mut st = self.lock();
        st.docs.remove(&doc);
        st.edits.remove(&doc);
        st.failed_pages.retain(|(d, _)| *d != doc);
        for h in st.handles.values_mut() {
            h.inflight.retain(|k, _| k.doc != doc);
        }
        Self::write(&mut st, &ToHost::Close { doc });
    }

    pub(crate) fn set_generation(&self, handle: u64, generation: u64) {
        let mut st = self.lock();
        if let Some(h) = st.handles.get_mut(&handle) {
            h.generation = h.generation.max(generation);
            let g = h.generation;
            h.inflight.retain(|_, kg| *kg >= g);
        }
        Self::write(&mut st, &ToHost::Generation { handle, generation });
    }

    pub(crate) fn request_tiles(
        &self,
        handle: u64,
        keys: Vec<TileKey>,
        generation: u64,
        results: Sender<TileResult>,
    ) {
        let mut st = self.lock();
        let failed = st.failed_pages.clone();
        let gone = st.gone;
        let h = st.handles.entry(handle).or_insert_with(|| HandleState {
            results: results.clone(),
            generation: 0,
            inflight: HashMap::new(),
        });
        let mut send_keys = Vec::with_capacity(keys.len());
        for key in keys {
            if gone || failed.contains(&(key.doc, key.page)) {
                let err = if gone { RenderError::WorkerGone } else { RenderError::PageFailed(key.page) };
                let _ = h.results.send(TileResult { key, generation, image: Err(err.to_string()) });
            } else {
                h.inflight.insert(key, generation);
                send_keys.push(key);
            }
        }
        if !send_keys.is_empty() {
            Self::write(&mut st, &ToHost::Tiles { handle, keys: send_keys, generation });
        }
    }
}

/// The page a call works on, if it is about one page.
fn call_page(call: &Call) -> Option<(DocId, usize)> {
    match call {
        Call::PageText { doc, page }
        | Call::PageChars { doc, page }
        | Call::PageLinks { doc, page }
        | Call::PageComments { doc, page }
        | Call::PageFields { doc, page }
        | Call::PageTextRuns { doc, page }
        | Call::MissingGlyphs { doc, page, .. }
        | Call::PageParagraphs { doc, page }
        | Call::RenderArea { doc, page, .. }
        | Call::RenderPage { doc, page, .. } => Some((*doc, *page)),
        _ => None,
    }
}
