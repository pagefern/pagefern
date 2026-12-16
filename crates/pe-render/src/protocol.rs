//! Messages between the app and the render worker, and their framing on a
//! byte stream (a little-endian `u32` length, then a bincode body).

use crate::{
    Comment, DocId, DocInfo, FormField, EditOp, EditState, Link, SaveMode, RenderError, RgbaImage, SearchHit, TextChar, TextRun, Paragraph, PageRect, TileKey, TileResult,
};
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use std::io::{self, Read, Write};
use std::path::PathBuf;

/// Largest frame accepted, to stop a corrupt length from allocating gigabytes.
const MAX_FRAME: u32 = 512 * 1024 * 1024;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub(crate) enum Source {
    File(PathBuf),
    Bytes(#[serde(with = "serde_bytes")] Vec<u8>),
}

/// A request that gets exactly one [`Reply`].
#[derive(Debug, Clone, Serialize, Deserialize)]
pub(crate) enum Call {
    /// `id` forces the document id (used when reopening after a restart).
    Open { source: Source, password: Option<String>, id: Option<DocId> },
    PageText { doc: DocId, page: usize },
    Search { doc: DocId, query: String, match_case: bool },
    RenderPage { doc: DocId, page: usize, scale: f32, rotation: u8 },
    PageChars { doc: DocId, page: usize },
    PageLinks { doc: DocId, page: usize },
    PageComments { doc: DocId, page: usize },
    PageFields { doc: DocId, page: usize },
    PageTextRuns { doc: DocId, page: usize },
    MissingGlyphs { doc: DocId, page: usize, index: usize, text: String },
    PageParagraphs { doc: DocId, page: usize },
    RenderArea { doc: DocId, page: usize, rect: PageRect, scale: f32 },
    SampleInfo { doc: DocId, page: usize, rect: PageRect },
    Edit { doc: DocId, op: EditOp },
    Undo { doc: DocId },
    Redo { doc: DocId },
    History { doc: DocId },
    ReplaceEdit { doc: DocId, index: usize, op: EditOp },
    RemoveEdit { doc: DocId, index: usize },
    Save { doc: DocId, path: PathBuf, mode: SaveMode },
    SavePages { doc: DocId, pages: Vec<usize>, path: PathBuf },
    Ping,
    Crash,
    ArmCrashOnPage(usize),
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub(crate) enum Reply {
    Opened(DocInfo),
    Text(String),
    Hits(Vec<SearchHit>),
    Image(RgbaImage),
    Chars(Vec<TextChar>),
    Links(Vec<Link>),
    Comments(Vec<Comment>),
    Fields(Vec<FormField>),
    TextRuns(Vec<TextRun>),
    Missing(String),
    Paragraphs(Vec<Paragraph>),
    Sample(crate::smart::SampleInfo),
    Edited(DocInfo, EditState),
    Saved(EditState),
    History(Vec<EditOp>),
    Pong,
    Done,
    Err(RenderError),
}

/// What the worker is about to do, sent by the isolated host so the parent
/// can tell which request crashed it.
#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
pub(crate) enum Busy {
    Call(u64),
    Tile { handle: u64, key: TileKey },
}

/// App to host.
#[derive(Debug, Serialize, Deserialize)]
pub(crate) enum ToHost {
    Call { id: u64, call: Call },
    Close { doc: DocId },
    Tiles { handle: u64, keys: Vec<TileKey>, generation: u64 },
    Generation { handle: u64, generation: u64 },
}

/// Host to app.
#[derive(Debug, Serialize, Deserialize)]
pub(crate) enum FromHost {
    Ready(Result<(), RenderError>),
    Reply { id: u64, reply: Reply },
    Tile { handle: u64, result: TileResult },
    Busy(Busy),
}

pub(crate) fn write_frame<T: Serialize>(w: &mut impl Write, msg: &T) -> io::Result<()> {
    let body = bincode::serialize(msg).map_err(io::Error::other)?;
    let len = u32::try_from(body.len()).map_err(io::Error::other)?;
    w.write_all(&len.to_le_bytes())?;
    w.write_all(&body)
}

/// Reads one frame; `Ok(None)` at a clean end of stream.
pub(crate) fn read_frame<T: DeserializeOwned>(r: &mut impl Read) -> io::Result<Option<T>> {
    let mut len = [0u8; 4];
    match r.read_exact(&mut len) {
        Ok(()) => {}
        Err(e) if e.kind() == io::ErrorKind::UnexpectedEof => return Ok(None),
        Err(e) => return Err(e),
    }
    let len = u32::from_le_bytes(len);
    if len > MAX_FRAME {
        return Err(io::Error::other(format!("frame of {len} bytes is too large")));
    }
    let mut body = vec![0u8; len as usize];
    r.read_exact(&mut body)?;
    bincode::deserialize(&body).map(Some).map_err(io::Error::other)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn frames_round_trip() {
        let mut buf = Vec::new();
        let msg = ToHost::Call {
            id: 7,
            call: Call::Open {
                source: Source::Bytes(vec![1, 2, 3]),
                password: Some("pw".into()),
                id: None,
            },
        };
        write_frame(&mut buf, &msg).unwrap();
        write_frame(&mut buf, &ToHost::Close { doc: DocId(3) }).unwrap();
        let mut r = &buf[..];
        match read_frame::<ToHost>(&mut r).unwrap() {
            Some(ToHost::Call { id: 7, call: Call::Open { source: Source::Bytes(b), .. } }) => {
                assert_eq!(b, vec![1, 2, 3])
            }
            other => panic!("{other:?}"),
        }
        assert!(matches!(read_frame::<ToHost>(&mut r).unwrap(), Some(ToHost::Close { .. })));
        assert!(read_frame::<ToHost>(&mut r).unwrap().is_none());
    }
}
