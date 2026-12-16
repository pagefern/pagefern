//! Choosing a font for added text: one of the standard PDF fonts, which
//! only have Western European letters, or any font installed on this
//! computer. When the text has letters the chosen font lacks, an installed
//! font that has them is picked, and the pane says which.

use eframe::egui::{self, RichText};
use pe_render::StdFont;
use pe_render::smart::FontSource;
use pe_render::writing::{self, InstalledFont};

/// Starts looking through the installed fonts in the background, so the
/// font list is ready by the time someone opens it.
pub fn warm_up() {
    std::thread::spawn(|| {
        writing::installed_fonts();
    });
}

/// The installed font `source` names, if it is one.
fn installed(source: &FontSource) -> Option<&'static InstalledFont> {
    let FontSource::File { path, index } = source else { return None };
    writing::installed_fonts_ready()?.iter().find(|f| &f.path == path && f.index == *index)
}

/// A short name for the font text is set in.
pub fn label(std: StdFont, face: Option<&FontSource>) -> String {
    match face {
        None => std.label().to_string(),
        Some(src) => match installed(src) {
            Some(f) => f.name.clone(),
            None => match src {
                FontSource::Embedded { name, .. } => name.clone(),
                FontSource::File { path, .. } => path.file_stem().map_or_else(|| "Installed font".into(), |s| s.to_string_lossy().into_owned()),
            },
        },
    }
}

/// The font text will really be set in, after looking at its letters.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Choice {
    /// The installed font to use, or `None` for the standard font.
    pub face: Option<FontSource>,
    /// Says that another font was picked for some letters, and which.
    pub note: Option<String>,
    /// Why the text cannot be added as it is.
    pub problem: Option<String>,
    /// Still looking through the installed fonts; ask again next frame.
    pub pending: bool,
}

impl Choice {
    pub fn ok(&self) -> bool {
        self.problem.is_none() && !self.pending
    }
}

/// Works out the font for `text`, remembering the answer until the text or
/// the chosen font changes, since it reads font files.
#[derive(Default)]
pub struct Chooser {
    key: Option<(String, StdFont, Option<FontSource>)>,
    out: Choice,
}

impl Chooser {
    pub fn get(&mut self, text: &str, std: StdFont, face: Option<&FontSource>) -> &Choice {
        let key = (text.to_string(), std, face.cloned());
        if self.key.as_ref() != Some(&key) || self.out.pending {
            self.out = choose(text, std, face);
            self.key = Some(key);
        }
        &self.out
    }
}

/// See [`Chooser`].
pub fn choose(text: &str, std: StdFont, face: Option<&FontSource>) -> Choice {
    let chosen = Choice { face: face.cloned(), ..Choice::default() };
    if text.trim().is_empty() {
        return chosen;
    }
    let missing = match face {
        None => StdFont::missing(text),
        Some(src) => match writing::missing_letters(src, text) {
            Ok(m) => m,
            Err(_) => return Choice { problem: Some("That font could not be read. Pick another one.".into()), ..chosen },
        },
    };
    if missing.is_empty() {
        return chosen;
    }
    if writing::installed_fonts_ready().is_none() {
        return Choice { pending: true, ..chosen };
    }
    let bold = matches!(std, StdFont::SansBold | StdFont::SerifBold) || face.and_then(installed).is_some_and(|f| f.bold);
    let name = label(std, face);
    // Name the scripts it lacks, since vowel signs alone read badly.
    let scripts = writing::writing_names(writing::writings_in(&missing));
    let lacks = if scripts.is_empty() { missing.clone() } else { format!("{} letters", scripts.join(" or ")) };
    match writing::font_for(text, bold) {
        Some(f) => Choice { face: Some(f.source()), note: Some(format!("{name} has no {lacks}, so this is set in {}.", f.name)), ..chosen },
        None => {
            let scripts = scripts.join(", ");
            let problem = if missing.chars().any(writing::no_fixed_meaning) {
                "Some of these are private-use characters, which each font draws differently. Pick the font they came from, or remove them.".to_string()
            } else if scripts.is_empty() {
                format!("No font on this computer has {missing}. Remove it or install a font that has it.")
            } else {
                format!("No font on this computer can write all of this ({scripts}). Install a font for it, such as one of the Noto fonts.")
            };
            Choice { problem: Some(problem), ..chosen }
        }
    }
}

/// The font list: the standard fonts, then the installed ones, with a box
/// to search them by name or by script ("Tamil", "Arabic").
pub fn menu(ui: &mut egui::Ui, id_salt: &str, std: &mut StdFont, face: &mut Option<FontSource>, width: f32) {
    let search_id = egui::Id::unique((id_salt, "font-search"));
    let open_id = egui::Id::unique((id_salt, "font-open"));
    let mut search: String = ui.data_mut(|d| d.get_temp(search_id).unwrap_or_default());
    let was_open: bool = ui.data_mut(|d| d.get_temp(open_id).unwrap_or(false));
    let list = egui::ComboBox::from_id_salt(id_salt)
        .width(width)
        .height(340.0)
        .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside)
        .selected_text(label(*std, face.as_ref()))
        .show_ui(ui, |ui| {
            let resp = ui.add(
                egui::TextEdit::singleline(&mut search)
                    .hint_text(format!("{}  Search fonts or scripts", crate::theme::icon::MAGNIFYING_GLASS))
                    .desired_width(f32::INFINITY),
            );
            if !was_open {
                resp.request_focus();
            }
            let q = search.trim().to_lowercase();
            let hit = |name: &str, scripts: &str| q.is_empty() || name.to_lowercase().contains(&q) || scripts.to_lowercase().contains(&q);
            let mut shown = 0;
            let std_fonts: Vec<StdFont> = StdFont::ALL.into_iter().filter(|f| hit(f.label(), "latin")).collect();
            if !std_fonts.is_empty() {
                ui.label(RichText::new("Standard fonts (Western European letters)").small().weak());
            }
            for f in std_fonts {
                shown += 1;
                if ui.selectable_label(face.is_none() && *std == f, f.label()).clicked() {
                    *std = f;
                    *face = None;
                    ui.close();
                }
            }
            ui.separator();
            ui.label(RichText::new("Installed fonts").small().weak());
            match writing::installed_fonts_ready() {
                None => {
                    ui.label(RichText::new("Looking through the installed fonts…").weak());
                    ui.ctx().request_repaint_after(std::time::Duration::from_millis(200));
                    shown += 1;
                }
                Some(fonts) => {
                    for f in fonts {
                        let scripts = writing::writing_names(f.writings).join(", ");
                        if !hit(&f.name, &scripts) {
                            continue;
                        }
                        shown += 1;
                        let src = f.source();
                        let mut text = egui::text::LayoutJob::default();
                        let style = ui.style();
                        RichText::new(&f.name).append_to(&mut text, style, egui::FontSelection::Default, egui::Align::Center);
                        if f.writings & !1 != 0 {
                            RichText::new(format!("   {scripts}")).small().weak().append_to(&mut text, style, egui::FontSelection::Default, egui::Align::Center);
                        }
                        if ui.selectable_label(face.as_ref() == Some(&src), text).clicked() {
                            *face = Some(src);
                            ui.close();
                        }
                    }
                }
            }
            if shown == 0 {
                ui.label(RichText::new("No font has that in its name or scripts.").weak());
            }
        });
    let open = list.inner.is_some();
    ui.data_mut(|d| {
        d.insert_temp(search_id, if open { search } else { String::new() });
        d.insert_temp(open_id, open);
    });
}

/// A font family to preview text in an installed font. It is loaded the
/// first time it is asked for and is ready a frame later; until then this
/// gives `None` and the usual font (which falls back to the system's fonts
/// for other scripts) stands in.
pub fn preview_family(ctx: &egui::Context, source: &FontSource) -> Option<egui::FontFamily> {
    let FontSource::File { path, index } = source else { return None };
    let name = format!("pagefern-preview:{}:{index}", path.display());
    let family = egui::FontFamily::Name(name.clone().into());
    if ctx.fonts(|f| f.definitions().families.contains_key(&family)) {
        return Some(family);
    }
    let asked = egui::Id::unique(("font-preview-asked", &name));
    if !ctx.data_mut(|d| d.get_temp::<bool>(asked).unwrap_or(false)) {
        ctx.data_mut(|d| d.insert_temp(asked, true));
        if let Ok((data, index)) = source.load() {
            let data = egui::FontData::from_blob(data, index);
            ctx.add_font(egui::epaint::text::FontInsert::new(
                &name,
                data,
                vec![egui::epaint::text::InsertFontFamily { family, priority: egui::epaint::text::FontPriority::Highest }],
            ));
            ctx.request_repaint();
        }
    }
    None
}
