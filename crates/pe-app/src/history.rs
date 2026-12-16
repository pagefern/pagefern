//! The list of changes made to a document, as the edit pane shows it: a
//! line for each change, where on the page it is, and which one a click on
//! the page lands on.

use pe_render::{EditOp, FieldValue, MarkupKind, PageRect};

/// A short line saying what a change did.
pub fn describe(op: &EditOp) -> String {
    fn clip(s: &str) -> String {
        let one = s.split_whitespace().collect::<Vec<_>>().join(" ");
        if one.chars().count() > 24 { format!("“{}…”", one.chars().take(23).collect::<String>()) } else { format!("“{one}”") }
    }
    let p = |page: &usize| format!("p.{}", page + 1);
    match op {
        EditOp::RotatePage { page, quarter_turns } => {
            format!("Turned {} {}", p(page), if *quarter_turns < 0 { "left" } else { "right" })
        }
        EditOp::DeletePage { page } => format!("Deleted {}", p(page)),
        EditOp::MovePage { from, to } => format!("Moved p.{} to p.{}", from + 1, to + 1),
        EditOp::InsertBlankPage { at, .. } => format!("Blank page at p.{}", at + 1),
        EditOp::Markup { page, kind, .. } => {
            let k = match kind {
                MarkupKind::Highlight => "Highlight",
                MarkupKind::Underline => "Underline",
                MarkupKind::StrikeOut => "Strike-out",
            };
            format!("{k}, {}", p(page))
        }
        EditOp::Note { page, text, .. } => format!("Note {} {}", clip(text), p(page)),
        EditOp::SetField { page, value, .. } => match value {
            FieldValue::Text(t) => format!("Field {} {}", clip(t), p(page)),
            FieldValue::Checked(c) => format!("Field {} {}", if *c { "ticked" } else { "cleared" }, p(page)),
            FieldValue::Choice(i) => format!("Field option {} {}", i + 1, p(page)),
        },
        EditOp::ReplaceText { page, text, .. } => format!("Text → {} {}", clip(text), p(page)),
        EditOp::ReplaceParagraph { page, text, .. } => format!("Paragraph → {} {}", clip(text), p(page)),
        EditOp::AddText { page, text, .. } => format!("Added {} {}", clip(text), p(page)),
        EditOp::CopyArea { page, redact, .. } => format!("{} {}", if *redact { "Covered area" } else { "Copied area" }, p(page)),
        EditOp::CoverArea { page, patches, .. } => {
            format!("Covered area, {} patch{} {}", patches.len(), if patches.len() == 1 { "" } else { "es" }, p(page))
        }
        EditOp::DuplicatePage { page } => format!("Duplicated {}", p(page)),
        EditOp::AddImage { page, .. } => format!("Picture {}", p(page)),
        EditOp::AddInk { page, filled, .. } => format!("{} signature {}", if *filled { "Typed" } else { "Drawn" }, p(page)),
        EditOp::AddSmartText { page, text, .. } => format!("Smart text {} {}", clip(text), p(page)),
        EditOp::Redact { page, areas, .. } => format!("Redacted {} area{} {}", areas.len(), if areas.len() == 1 { "" } else { "s" }, p(page)),
        EditOp::RemoveHiddenInfo { .. } => "Removed hidden information".to_string(),
        EditOp::AddShapes { page, shapes } => match shapes.as_slice() {
            [one] => format!("{} {}", shape_name(one), p(page)),
            many => format!("Drew {} shapes {}", many.len(), p(page)),
        },
        EditOp::AddStamp { page, stamp, .. } => format!("Stamp {} {}", clip(&stamp.label()), p(page)),
        EditOp::AddHiddenText { page, lines } => format!("Made searchable, {} word{} {}", lines.len(), if lines.len() == 1 { "" } else { "s" }, p(page)),
        EditOp::InsertPages { at, path, pages, .. } => {
            let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
            let which = if pages.trim().is_empty() { "all pages".to_string() } else { format!("pages {}", pages.trim()) };
            format!("Inserted {which} of {name} at p.{}", at + 1)
        }
        EditOp::CropPage { page, margins } => {
            if margins.iter().all(|m| *m == 0.0) { format!("Uncropped {}", p(page)) } else { format!("Cropped {}", p(page)) }
        }
        EditOp::Batch { ops } => match ops.first() {
            Some(EditOp::RotatePage { quarter_turns, .. }) => {
                format!("Turned {} pages {}", ops.len(), if *quarter_turns < 0 { "left" } else { "right" })
            }
            Some(EditOp::CropPage { .. }) => format!("Cropped {} pages", ops.len()),
            Some(EditOp::DeletePage { .. }) => format!("Deleted {} pages", ops.len()),
            Some(EditOp::AddHiddenText { .. }) => format!("Made {} pages searchable", ops.len()),
            Some(EditOp::Redact { .. }) => {
                let areas: usize = ops.iter().map(|o| if let EditOp::Redact { areas, .. } = o { areas.len() } else { 0 }).sum();
                let pages = ops.iter().filter(|o| matches!(o, EditOp::Redact { .. })).count();
                format!("Redacted {areas} area{} on {pages} page{}", if areas == 1 { "" } else { "s" }, if pages == 1 { "" } else { "s" })
            }
            _ => format!("{} changes together", ops.len()),
        },
    }
}

/// Whether a change adds, removes or reorders pages, which shifts the page
/// numbers of every change before it.
fn moves_pages(op: &EditOp) -> bool {
    match op {
        EditOp::DeletePage { .. }
        | EditOp::MovePage { .. }
        | EditOp::InsertBlankPage { .. }
        | EditOp::DuplicatePage { .. }
        | EditOp::InsertPages { .. } => true,
        EditOp::Batch { ops } => ops.iter().any(moves_pages),
        _ => false,
    }
}

/// The page a change is on and the areas it covers there, for changes that
/// sit somewhere on a page.
pub fn region(op: &EditOp) -> Option<(usize, Vec<PageRect>)> {
    match op {
        EditOp::Markup { page, rects, .. } => Some((*page, rects.clone())),
        EditOp::Note { page, x, y, .. } => Some((*page, vec![PageRect { x: *x, y: *y, w: 20.0, h: 20.0 }])),
        EditOp::AddText { page, x, y, text, size, .. } => {
            // Near enough for a click: the standard fonts average about half
            // an em per letter.
            let lines: Vec<&str> = text.lines().collect();
            let longest = lines.iter().map(|l| l.chars().count()).max().unwrap_or(1) as f32;
            let n = lines.len().max(1) as f32;
            Some((*page, vec![PageRect { x: *x, y: *y, w: (longest * size * 0.55).max(*size), h: n * size * 1.2 }]))
        }
        EditOp::CopyArea { page, dest, .. } => Some((*page, vec![*dest])),
        EditOp::CoverArea { page, dest, .. } => Some((*page, vec![*dest])),
        EditOp::Redact { page, areas, .. } => Some((*page, areas.clone())),
        EditOp::AddImage { page, rect, .. }
        | EditOp::AddInk { page, rect, .. }
        | EditOp::AddSmartText { page, rect, .. }
        | EditOp::AddStamp { page, rect, .. } => Some((*page, vec![*rect])),
        EditOp::AddShapes { page, shapes } => Some((*page, shapes.iter().map(|s| s.bounds()).collect())),
        _ => None,
    }
}

/// What a drawn shape is called in the history.
fn shape_name(s: &pe_render::draw::Shape) -> &'static str {
    use pe_render::draw::ShapeKind;
    match &s.kind {
        ShapeKind::Pen(_) if s.highlighter => "Highlighter",
        ShapeKind::Pen(_) => "Drawing",
        ShapeKind::Line { start_arrow: false, end_arrow: false, .. } => "Line",
        ShapeKind::Line { .. } => "Arrow",
        ShapeKind::Rect(_) => "Rectangle",
        ShapeKind::Ellipse(_) => "Oval",
    }
}

/// Where a change sits now: its region, unless a later change moved pages
/// around, which leaves its page number out of date.
pub fn region_now(history: &[EditOp], index: usize) -> Option<(usize, Vec<PageRect>)> {
    if history.get(index + 1..).is_some_and(|later| later.iter().any(moves_pages)) {
        return None;
    }
    history.get(index).and_then(region)
}

/// The newest change whose area holds page point (x, y).
pub fn hit(history: &[EditOp], page: usize, x: f32, y: f32) -> Option<usize> {
    (0..history.len()).rev().find(|&i| {
        region_now(history, i).is_some_and(|(p, rects)| p == page && rects.iter().any(|r| r.contains(x, y)))
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use pe_render::{AreaShape, StdFont};

    fn cover(x: f32) -> EditOp {
        EditOp::CoverArea { page: 0, shape: AreaShape::Rect, dest: PageRect { x, y: 100.0, w: 50.0, h: 20.0 }, patches: vec![], soft: 1.0 }
    }

    #[test]
    fn a_click_finds_the_newest_change_under_it() {
        let h = vec![
            cover(100.0),
            EditOp::AddText { page: 0, x: 120.0, y: 100.0, text: "Hi there".into(), font: StdFont::Sans, size: 12.0, color: [0; 3], face: None },
            EditOp::RotatePage { page: 0, quarter_turns: 1 },
        ];
        assert_eq!(hit(&h, 0, 125.0, 105.0), Some(1), "the text is newer and on top");
        assert_eq!(hit(&h, 0, 105.0, 115.0), Some(0));
        assert_eq!(hit(&h, 0, 400.0, 400.0), None);
        assert_eq!(hit(&h, 1, 125.0, 105.0), None, "other page");
    }

    #[test]
    fn a_change_before_a_page_move_is_not_found_on_the_page() {
        let h = vec![cover(100.0), EditOp::DeletePage { page: 3 }];
        assert_eq!(hit(&h, 0, 110.0, 110.0), None);
        assert!(region_now(&h, 0).is_none() && region(&h[0]).is_some());
    }

    #[test]
    fn descriptions_name_the_page_and_shorten_text() {
        assert_eq!(describe(&cover(1.0)), "Covered area, 0 patches p.1");
        let long = EditOp::ReplaceText { page: 2, index: 0, text: "a fairly long piece of replacement text".into() };
        assert_eq!(describe(&long), "Text → “a fairly long piece of …” p.3");
        let r = PageRect { x: 1.0, y: 2.0, w: 30.0, h: 10.0 };
        let ink = EditOp::AddInk { page: 0, rect: r, strokes: vec![], pen: 0.05, color: [0; 3], filled: false };
        assert_eq!(describe(&ink), "Drawn signature p.1");
        assert_eq!(region(&ink), Some((0, vec![r])));
        assert_eq!(describe(&EditOp::AddImage { page: 4, rect: r, data: vec![] }), "Picture p.5");
    }
}
