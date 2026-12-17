//! Certificate signatures in the app: the dialog that signs with a
//! `.p12` / `.pfx` file, and the list of the signatures already in a file.

use super::{PdfEditorApp, SideTab};
use crate::theme::{self, icon, space};
use egui::{Color32, RichText};
use pe_render::SaveMode;
use pe_sign::{Corner, Identity, Placement, SignOptions, SignatureInfo, Status};
use std::path::{Path, PathBuf};
use std::sync::{Arc, mpsc};

/// The signing dialog.
#[derive(Default)]
pub(super) struct CertSign {
    pub open: bool,
    file: Option<PathBuf>,
    /// Kept only until the certificate opens.
    password: String,
    identity: Option<Arc<Identity>>,
    reason: String,
    location: String,
    /// Where the signature box shows; `None` leaves it off the page.
    show: Option<Corner>,
    error: Option<String>,
}

type Checked = Result<Vec<SignatureInfo>, String>;

/// The signatures of the open file, checked in the background.
#[derive(Default)]
pub(super) struct Signatures {
    /// A file to check on the next frame.
    pending: Option<PathBuf>,
    rx: Option<mpsc::Receiver<Checked>>,
    pub list: Vec<SignatureInfo>,
    pub error: Option<String>,
}

impl Signatures {
    /// Checks the signatures in the file at `path` from the next frame.
    pub fn request(&mut self, path: &Path) {
        self.clear();
        self.pending = Some(path.to_owned());
    }

    /// Checks the signatures in the file at `path`.
    fn check(&mut self, path: &Path, ctx: &egui::Context) {
        let (tx, rx) = mpsc::channel();
        let path = path.to_owned();
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            let result = std::fs::read(&path).map_err(|e| e.to_string()).and_then(|b| pe_sign::verify(&b).map_err(|e| e.to_string()));
            let _ = tx.send(result);
            ctx.request_repaint();
        });
        self.rx = Some(rx);
        self.list.clear();
        self.error = None;
    }

    pub fn clear(&mut self) {
        *self = Signatures::default();
    }

    pub fn checking(&self) -> bool {
        self.rx.is_some() || self.pending.is_some()
    }

    /// Whether the sidebar shows the signatures tab.
    pub fn shown(&self) -> bool {
        self.checking() || !self.list.is_empty() || self.error.is_some()
    }

    /// Starts a requested check and takes a finished one.
    pub fn poll(&mut self, ctx: &egui::Context) {
        if let Some(path) = self.pending.take() {
            self.check(&path, ctx);
        }
        let Some(rx) = &self.rx else { return };
        match rx.try_recv() {
            Ok(Ok(list)) => {
                self.list = list;
                self.rx = None;
            }
            Ok(Err(e)) => {
                self.error = Some(e);
                self.rx = None;
            }
            Err(mpsc::TryRecvError::Empty) => {}
            Err(mpsc::TryRecvError::Disconnected) => self.rx = None,
        }
    }

    /// Whether any signature is broken or its signed bytes changed.
    pub fn any_bad(&self) -> bool {
        self.list.iter().any(|s| matches!(s.status, Status::Altered | Status::Broken(_)))
    }
}

/// A colour for good news, readable on both themes.
fn good(ui: &egui::Ui) -> Color32 {
    if ui.visuals().dark_mode { Color32::from_rgb(0x4c, 0xc9, 0x8a) } else { Color32::from_rgb(0x1a, 0x7f, 0x4b) }
}

/// One line on what a signature's state means.
fn status_line(s: &SignatureInfo) -> (bool, String) {
    match &s.status {
        Status::Intact if s.covers_whole_file => (true, "Valid: the file is exactly as it was signed".into()),
        Status::Intact => (true, "Valid for the version it signed; the file was added to after it".into()),
        Status::Altered => (false, "The signed content was changed after signing".into()),
        Status::Broken(why) => (false, format!("Broken: {why}")),
        Status::Unsupported(what) => (false, format!("Can't be checked here: {what}")),
    }
}

/// The signature list for the sidebar. Returns a page to go to.
pub(super) fn signature_list(ui: &mut egui::Ui, sigs: &Signatures, open_dialog: &mut bool) -> Option<usize> {
    let mut go = None;
    egui::ScrollArea::vertical().id_salt("signatures").auto_shrink(false).show(ui, |ui| {
        if sigs.checking() {
            ui.horizontal(|ui| {
                ui.spinner();
                ui.label("Checking signatures…");
            });
        }
        if let Some(e) = &sigs.error {
            ui.colored_label(ui.visuals().error_fg_color, format!("Couldn't check the signatures: {e}"));
        }
        for s in &sigs.list {
            theme::card(ui, |ui| {
                let (ok, line) = status_line(s);
                let (glyph, color) = if ok { (icon::SEAL_CHECK, good(ui)) } else { (icon::SEAL_WARNING, ui.visuals().error_fg_color) };
                ui.horizontal(|ui| {
                    ui.label(RichText::new(glyph).size(18.0).color(color));
                    let who = if s.signer.is_empty() { "Unknown signer" } else { s.signer.as_str() };
                    ui.label(RichText::new(who).strong());
                });
                ui.label(RichText::new(line).color(color).small());
                if let Some(t) = s.time {
                    ui.label(RichText::new(format!("Signed {}", pe_sign::format_readable(t))).small());
                }
                if let Some(r) = &s.reason {
                    ui.label(RichText::new(format!("Reason: {r}")).small());
                }
                if let Some(l) = &s.location {
                    ui.label(RichText::new(format!("Location: {l}")).small());
                }
                let vouch = if s.self_signed {
                    "Self-signed: no one else vouches for this name".to_owned()
                } else if s.issuer.is_empty() {
                    String::new()
                } else {
                    format!("Certificate issued by {}", s.issuer)
                };
                if !vouch.is_empty() {
                    ui.label(RichText::new(vouch).small().weak());
                }
                if s.cert_valid_then == Some(false) {
                    ui.label(RichText::new("The certificate was not valid when this was signed").small().color(ui.visuals().warn_fg_color));
                }
                if let Some(p) = s.page
                    && ui.small_button(format!("{} Show on page {}", icon::ARROW_SQUARE_OUT, p + 1)).clicked()
                {
                    go = Some(p);
                }
            });
            ui.add_space(space::S);
        }
        ui.label(
            RichText::new("Pagefern checks that each signature matches its certificate and the file. It doesn't check the certificate against a list of trusted authorities.")
                .small()
                .weak(),
        );
        ui.add_space(space::M);
        if ui.button(format!("{} Sign with a certificate…", icon::CERTIFICATE)).clicked() {
            *open_dialog = true;
        }
    });
    go
}

impl PdfEditorApp {
    /// Takes the result of a signature check, and opens the list when a
    /// newly opened file turns out to be signed.
    pub(super) fn poll_signatures(&mut self, ctx: &egui::Context) {
        let was_checking = self.sigs.checking();
        self.sigs.poll(ctx);
        if was_checking && !self.sigs.checking() && self.sigs.any_bad() {
            self.side_tab = SideTab::Signatures;
            self.sidebar = true;
        }
        if !self.sigs.shown() && self.side_tab == SideTab::Signatures {
            self.side_tab = SideTab::Thumbnails;
        }
    }

    /// Saves the document with its changes, signs that copy and opens it.
    fn sign_and_save(&mut self, id: &Identity, opts: &SignOptions) -> Result<PathBuf, String> {
        let (Ok(svc), Some(v)) = (&self.svc, self.viewer.as_mut()) else { return Err("Open a document first".into()) };
        let current = v.info.path.clone();
        let stem = current.as_ref().and_then(|p| p.file_stem()).map(|s| s.to_string_lossy().into_owned()).unwrap_or_else(|| "document".into());
        let mut dialog = rfd::FileDialog::new().add_filter("PDF", &["pdf"]).set_file_name(format!("{stem}-signed.pdf"));
        if let Some(dir) = current.as_ref().and_then(|p| p.parent()) {
            dialog = dialog.set_directory(dir);
        }
        let Some(target) = dialog.save_file() else { return Err(String::new()) };
        let name = target.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        let dir = target.parent().map(Path::to_path_buf).unwrap_or_default();
        // Earlier signatures stay valid only in an incremental save; an
        // unsigned file is written fresh, so the signature covers a compact
        // file.
        let mode = if v.info.signature_count > 0 && !v.edit.removes_content { SaveMode::Incremental } else { SaveMode::Full };
        let unsigned = dir.join(format!(".{name}.unsigned"));
        let state = svc.save(v.info.id, &unsigned, mode).map_err(|e| format!("Could not save the copy to sign: {e}"))?;
        v.edit = state;
        let bytes = std::fs::read(&unsigned).map_err(|e| e.to_string());
        let _ = std::fs::remove_file(&unsigned);
        let signed = pe_sign::sign(&bytes?, id, opts).map_err(|e| e.to_string())?;
        let partial = dir.join(format!(".{name}.signing"));
        std::fs::write(&partial, &signed).map_err(|e| format!("Could not write {name}: {e}"))?;
        std::fs::rename(&partial, &target).map_err(|e| {
            let _ = std::fs::remove_file(&partial);
            format!("Could not write {name}: {e}")
        })?;
        let page = v.current_page;
        self.open_now(target.clone(), None);
        if let Some(v) = self.viewer.as_mut() {
            v.go_to_page(page);
        }
        self.sigs.request(&target);
        self.side_tab = SideTab::Signatures;
        self.sidebar = true;
        Ok(target)
    }

    pub(super) fn cert_dialog(&mut self, ctx: &egui::Context) {
        if !self.cert.open {
            return;
        }
        let page = self.viewer.as_ref().map(|v| v.current_page).unwrap_or(0);
        let has_doc = self.viewer.is_some();
        let mut sign = false;
        let mut close = false;
        let c = &mut self.cert;
        let modal = egui::Modal::new(egui::Id::unique("cert-sign")).show(ctx, |ui| {
            ui.set_width(420.0);
            ui.heading(format!("{} Sign with a certificate", icon::CERTIFICATE));
            ui.add_space(space::XS);
            ui.label(
                RichText::new(
                    "A certificate signature shows who signed and whether the file changed afterwards. It needs a certificate file (.p12 or .pfx) from your organisation or a certificate authority.",
                )
                .small()
                .weak(),
            );
            ui.add_space(space::M);
            match c.identity.clone() {
                None => {
                    egui::Grid::new("cert-open").num_columns(2).spacing([12.0, 8.0]).show(ui, |ui| {
                        ui.label("Certificate file");
                        ui.horizontal(|ui| {
                            if ui.button(format!("{} Choose…", icon::FOLDER_OPEN)).clicked()
                                && let Some(p) = rfd::FileDialog::new().add_filter("Certificate", &["p12", "pfx"]).pick_file()
                            {
                                c.file = Some(p);
                                c.error = None;
                            }
                            let name = c.file.as_ref().and_then(|p| p.file_name()).map(|n| n.to_string_lossy().into_owned());
                            ui.label(RichText::new(name.unwrap_or_else(|| "none chosen".into())).weak());
                        });
                        ui.end_row();
                        ui.label("Password");
                        let r = ui.add(egui::TextEdit::singleline(&mut c.password).password(true).hint_text("the certificate file's password").desired_width(220.0));
                        if r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                            sign = c.file.is_some();
                        }
                        ui.end_row();
                    });
                    ui.add_space(space::M);
                    ui.horizontal(|ui| {
                        if theme::primary(ui, c.file.is_some(), icon::KEY, "Open certificate", "Open the certificate file with its password").clicked() {
                            sign = true;
                        }
                        close = ui.button("Cancel").clicked();
                    });
                    if sign {
                        sign = false;
                        let path = c.file.clone().expect("chosen");
                        match std::fs::read(&path).map_err(|e| e.to_string()).and_then(|b| Identity::from_pkcs12(&b, &c.password).map_err(|e| e.to_string())) {
                            Ok(id) => {
                                c.identity = Some(Arc::new(id));
                                c.password.clear();
                                c.error = None;
                            }
                            Err(e) => c.error = Some(e),
                        }
                    }
                }
                Some(id) => {
                    theme::card(ui, |ui| {
                        ui.horizontal(|ui| {
                            ui.label(RichText::new(icon::IDENTIFICATION_CARD).size(18.0));
                            ui.label(RichText::new(&id.name).strong());
                        });
                        if id.issuer == id.name {
                            ui.label(RichText::new("Self-signed: no one else vouches for this name").small().weak());
                        } else {
                            ui.label(RichText::new(format!("Issued by {}", id.issuer)).small().weak());
                        }
                        let now = pe_sign::now_unix();
                        if now > id.not_after {
                            ui.label(RichText::new("This certificate has expired").small().color(ui.visuals().error_fg_color));
                        } else if now < id.not_before {
                            ui.label(RichText::new("This certificate is not valid yet").small().color(ui.visuals().error_fg_color));
                        } else {
                            ui.label(RichText::new(format!("Valid until {}", &pe_sign::format_readable(id.not_after)[..10])).small().weak());
                        }
                        if ui.small_button("Use another certificate").clicked() {
                            c.identity = None;
                        }
                    });
                    ui.add_space(space::M);
                    egui::Grid::new("cert-sign-grid").num_columns(2).spacing([12.0, 8.0]).show(ui, |ui| {
                        ui.label("Reason");
                        ui.add(egui::TextEdit::singleline(&mut c.reason).hint_text("e.g. I approve this document").desired_width(260.0));
                        ui.end_row();
                        ui.label("Location");
                        ui.add(egui::TextEdit::singleline(&mut c.location).hint_text("optional").desired_width(260.0));
                        ui.end_row();
                        ui.label("On the page");
                        let label = |s: Option<Corner>| match s {
                            None => "Not shown".to_owned(),
                            Some(Corner::BottomRight) => format!("Box at bottom right of page {}", page + 1),
                            Some(Corner::BottomLeft) => format!("Box at bottom left of page {}", page + 1),
                            Some(Corner::TopRight) => format!("Box at top right of page {}", page + 1),
                            Some(Corner::TopLeft) => format!("Box at top left of page {}", page + 1),
                        };
                        egui::ComboBox::from_id_salt("cert-show").width(260.0).selected_text(label(c.show)).show_ui(ui, |ui| {
                            for s in [None, Some(Corner::BottomRight), Some(Corner::BottomLeft), Some(Corner::TopRight), Some(Corner::TopLeft)] {
                                ui.selectable_value(&mut c.show, s, label(s));
                            }
                        });
                        ui.end_row();
                    });
                    ui.add_space(space::S);
                    ui.label(
                        RichText::new("Your changes go into the signed copy. Edits made after signing are saved as additions, so the signature stays valid.")
                            .small()
                            .weak(),
                    );
                    ui.add_space(space::M);
                    ui.horizontal(|ui| {
                        if theme::primary(ui, has_doc, icon::SEAL_CHECK, "Sign and save as…", "Save a signed copy of this document").clicked() {
                            sign = true;
                        }
                        close = ui.button("Cancel").clicked();
                    });
                }
            }
            if let Some(e) = &c.error {
                ui.add_space(space::S);
                let mut chars = e.chars();
                let e: String = chars.next().map(|f| f.to_uppercase().chain(chars).collect()).unwrap_or_default();
                ui.colored_label(ui.visuals().error_fg_color, e);
            }
        });
        if sign && let Some(id) = self.cert.identity.clone() {
            let c = &self.cert;
            let opts = SignOptions {
                reason: Some(c.reason.trim().to_owned()).filter(|s| !s.is_empty()),
                location: Some(c.location.trim().to_owned()).filter(|s| !s.is_empty()),
                contact: None,
                placement: match c.show {
                    None => Placement::Invisible,
                    Some(corner) => Placement::Corner { page, corner },
                },
                time: None,
                keep_appearance: false,
            };
            match self.sign_and_save(&id, &opts) {
                Ok(path) => {
                    let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
                    self.notice = Some(format!("Signed as {} and saved {name}", id.name));
                    self.cert.open = false;
                    self.cert.error = None;
                }
                Err(e) if e.is_empty() => {}
                Err(e) => self.cert.error = Some(e),
            }
        } else if close || modal.should_close() {
            self.cert.open = false;
            self.cert.password.clear();
            self.cert.error = None;
        }
    }
}
