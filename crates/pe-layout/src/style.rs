//! Text styles with every field settled.

use crate::{Cx, Dash, R, Rgba, Stroke};
use pe_template::Scope;
use pe_template::model::{ColorSpec, Line, LineStyle, Style, TextAlign, Transform, parse_color};

/// A text style with nothing left to inherit.
#[derive(Debug, Clone, PartialEq)]
pub struct TStyle {
    pub font: String,
    pub size: f32,
    pub bold: bool,
    pub italic: bool,
    pub color: Rgba,
    pub line_height: f32,
    pub letter_spacing: f32,
    pub align: TextAlign,
    pub underline: bool,
    pub strike: bool,
    pub transform: Transform,
    pub tabular: bool,
}

impl Default for TStyle {
    fn default() -> TStyle {
        TStyle {
            font: "Sans".into(),
            size: 10.0,
            bold: false,
            italic: false,
            color: [0x1f, 0x23, 0x28, 255],
            line_height: 1.25,
            letter_spacing: 0.0,
            align: TextAlign::Start,
            underline: false,
            strike: false,
            transform: Transform::None,
            tabular: false,
        }
    }
}

pub const BLACK: Rgba = [0, 0, 0, 255];

impl Cx<'_> {
    /// `parent` with `s` over it.
    pub fn style(&mut self, parent: &TStyle, s: &Style, scope: &Scope, path: &str) -> R<TStyle> {
        if s.is_empty() {
            return Ok(parent.clone());
        }
        let mut out = parent.clone();
        if let Some(f) = &s.font {
            out.font = f.clone();
        }
        if let Some(v) = s.size {
            out.size = v;
        }
        if let Some(w) = s.weight {
            out.bold = w >= 600;
        }
        if let Some(v) = s.italic {
            out.italic = v;
        }
        if let Some(c) = &s.color
            && let Some(c) = self.color(c, scope, path)? {
                out.color = c;
            }
        if let Some(v) = s.line_height {
            out.line_height = v;
        }
        if let Some(v) = s.letter_spacing {
            out.letter_spacing = v;
        }
        if let Some(v) = s.align {
            out.align = v;
        }
        if let Some(v) = s.underline {
            out.underline = v;
        }
        if let Some(v) = s.strike {
            out.strike = v;
        }
        if let Some(v) = s.transform {
            out.transform = v;
        }
        if let Some(v) = s.tabular_numbers {
            out.tabular = v;
        }
        Ok(out)
    }

    /// A colour; None for `none`.
    pub fn color(&mut self, c: &ColorSpec, scope: &Scope, path: &str) -> R<Option<Rgba>> {
        Ok(match c {
            ColorSpec::None => None,
            ColorSpec::Rgba(c) => Some(*c),
            ColorSpec::Tpl(t) => {
                let s = self.text(t, scope, path)?;
                match parse_color(&s) {
                    Some(c) => c,
                    None => {
                        self.warn(path, format!("'{s}' is not a colour (#rrggbb); black is used"));
                        Some(BLACK)
                    }
                }
            }
        })
    }

    pub fn stroke(&mut self, l: &Line, scope: &Scope, path: &str) -> R<Option<Stroke>> {
        let Some(color) = self.color(&l.color, scope, path)? else { return Ok(None) };
        if l.width <= 0.0 {
            return Ok(None);
        }
        let dash = match l.style {
            LineStyle::Solid => Dash::Solid,
            LineStyle::Dashed => Dash::Dashed,
            LineStyle::Dotted => Dash::Dotted,
        };
        Ok(Some(Stroke { width: l.width, color, dash }))
    }
}

/// Applies a text transform.
pub fn transform(s: &str, t: Transform) -> String {
    match t {
        Transform::None => s.to_owned(),
        Transform::Upper => s.to_uppercase(),
        Transform::Lower => s.to_lowercase(),
        Transform::Title => {
            let mut out = String::with_capacity(s.len());
            let mut start = true;
            for c in s.chars() {
                if start && c.is_alphabetic() {
                    out.extend(c.to_uppercase());
                    start = false;
                } else {
                    out.push(c);
                    if c.is_whitespace() || c == '-' {
                        start = true;
                    } else if c.is_alphabetic() {
                        start = false;
                    }
                }
            }
            out
        }
    }
}
