//! The look of the app: one spacing scale, rounded corners, calm colours
//! with one accent (Pagefern's fern green), light and dark themes, the
//! Phosphor icon set, and the few widgets the shell is built from.

use egui::{Atom, Color32, CornerRadius, FontFamily, FontId, Margin, Response, RichText, Shadow, Stroke, TextStyle, Theme, Ui, Vec2};
pub use egui_phosphor::regular as icon;

/// The spacing scale: every gap and padding is one of these.
pub mod space {
    pub const XS: f32 = 4.0;
    pub const S: f32 = 6.0;
    pub const M: f32 = 8.0;
    pub const L: f32 = 12.0;
    pub const XL: f32 = 16.0;
}

/// Corner radius of buttons, fields and tabs.
pub const RADIUS: u8 = 7;
/// Height of a toolbar or pane button.
pub const BUTTON_H: f32 = 30.0;
/// Size of an icon in a button.
pub const ICON_SIZE: f32 = 17.0;

/// The palette of one theme.
struct Palette {
    dark: bool,
    /// Panels and toolbars.
    panel: Color32,
    /// Windows, menus and pages of fields.
    window: Color32,
    /// Behind the pages of the document.
    canvas: Color32,
    /// Raised surfaces inside a panel: tab strips, groups.
    raised: Color32,
    /// Field backgrounds.
    field: Color32,
    text: Color32,
    weak_text: Color32,
    /// Hairlines between panels and around groups.
    line: Color32,
    /// Button fill at rest, on hover and when pressed.
    rest: Color32,
    hover: Color32,
    press: Color32,
    accent: Color32,
    /// The accent behind selected items and text.
    accent_soft: Color32,
}

const LIGHT: Palette = Palette {
    dark: false,
    panel: Color32::from_rgb(0xf6, 0xf7, 0xf7),
    window: Color32::from_rgb(0xff, 0xff, 0xff),
    canvas: Color32::from_rgb(0xe6, 0xe9, 0xea),
    raised: Color32::from_rgb(0xec, 0xef, 0xef),
    field: Color32::from_rgb(0xff, 0xff, 0xff),
    text: Color32::from_rgb(0x1c, 0x25, 0x24),
    weak_text: Color32::from_rgb(0x64, 0x72, 0x70),
    line: Color32::from_rgb(0xdf, 0xe4, 0xe4),
    rest: Color32::from_rgb(0xec, 0xef, 0xef),
    hover: Color32::from_rgb(0xe2, 0xe7, 0xe7),
    press: Color32::from_rgb(0xd5, 0xdc, 0xdc),
    accent: Color32::from_rgb(0x0d, 0x7a, 0x6f),
    accent_soft: Color32::from_rgb(0xd2, 0xec, 0xe8),
};

const DARK: Palette = Palette {
    dark: true,
    panel: Color32::from_rgb(0x17, 0x1a, 0x1b),
    window: Color32::from_rgb(0x1e, 0x22, 0x23),
    canvas: Color32::from_rgb(0x0f, 0x11, 0x12),
    raised: Color32::from_rgb(0x22, 0x27, 0x28),
    field: Color32::from_rgb(0x12, 0x15, 0x16),
    text: Color32::from_rgb(0xe2, 0xe8, 0xe7),
    weak_text: Color32::from_rgb(0x93, 0xa1, 0x9f),
    line: Color32::from_rgb(0x2a, 0x30, 0x31),
    rest: Color32::from_rgb(0x25, 0x2a, 0x2c),
    hover: Color32::from_rgb(0x2e, 0x35, 0x37),
    press: Color32::from_rgb(0x38, 0x41, 0x43),
    accent: Color32::from_rgb(0x2b, 0xb3, 0xa1),
    accent_soft: Color32::from_rgb(0x1a, 0x45, 0x40),
};

/// Sets fonts, icons, spacing and both themes. Call once at start.
pub fn install(ctx: &egui::Context) {
    let mut fonts = egui::FontDefinitions::default();
    egui_phosphor::add_to_fonts(&mut fonts, egui_phosphor::Variant::Regular);
    ctx.set_fonts(fonts);
    for (theme, pal) in [(Theme::Light, &LIGHT), (Theme::Dark, &DARK)] {
        ctx.style_mut_of(theme, |s| style(s, pal));
    }
}

fn style(s: &mut egui::Style, p: &Palette) {
    s.text_styles = [
        (TextStyle::Small, FontId::new(11.0, FontFamily::Proportional)),
        (TextStyle::Body, FontId::new(13.5, FontFamily::Proportional)),
        (TextStyle::Button, FontId::new(13.5, FontFamily::Proportional)),
        (TextStyle::Heading, FontId::new(18.0, FontFamily::Proportional)),
        (TextStyle::Monospace, FontId::new(12.5, FontFamily::Monospace)),
    ]
    .into();

    let sp = &mut s.spacing;
    sp.item_spacing = Vec2::new(space::M, space::S);
    sp.button_padding = Vec2::new(space::L - 2.0, space::XS + 1.0);
    sp.interact_size = Vec2::new(40.0, 26.0);
    sp.indent = space::XL;
    sp.window_margin = Margin::same(14);
    sp.menu_margin = Margin::same(6);
    sp.icon_spacing = space::S;
    sp.combo_height = 300.0;

    let v = &mut s.visuals;
    *v = if p.dark { egui::Visuals::dark() } else { egui::Visuals::light() };
    let r = CornerRadius::same(RADIUS);
    v.panel_fill = p.panel;
    v.window_fill = p.window;
    v.extreme_bg_color = p.canvas;
    v.faint_bg_color = p.raised;
    v.text_edit_bg_color = Some(p.field);
    v.window_corner_radius = CornerRadius::same(12);
    v.menu_corner_radius = CornerRadius::same(10);
    v.window_stroke = Stroke::new(1.0, p.line);
    let shadow_alpha = if p.dark { 110 } else { 28 };
    v.window_shadow = Shadow { offset: [0, 8], blur: 24, spread: 0, color: Color32::from_black_alpha(shadow_alpha) };
    v.popup_shadow = Shadow { offset: [0, 4], blur: 14, spread: 0, color: Color32::from_black_alpha(shadow_alpha) };
    v.hyperlink_color = p.accent;
    v.selection.bg_fill = p.accent_soft;
    v.selection.stroke = Stroke::new(1.0, p.accent);
    v.collapsing_header_frame = false;
    v.indent_has_left_vline = false;
    v.slider_trailing_fill = true;
    v.handle_shape = egui::style::HandleShape::Circle;
    v.override_text_color = None;
    v.weak_text_color = Some(p.weak_text);

    let w = &mut v.widgets;
    w.noninteractive.bg_fill = p.window;
    w.noninteractive.weak_bg_fill = p.panel;
    w.noninteractive.bg_stroke = Stroke::new(1.0, p.line);
    w.noninteractive.fg_stroke = Stroke::new(1.0, p.text);
    w.noninteractive.corner_radius = r;
    for (wv, fill) in [(&mut w.inactive, p.rest), (&mut w.hovered, p.hover), (&mut w.active, p.press), (&mut w.open, p.hover)] {
        wv.bg_fill = fill;
        wv.weak_bg_fill = fill;
        wv.bg_stroke = Stroke::NONE;
        wv.corner_radius = r;
        wv.fg_stroke = Stroke::new(1.0, p.text);
        wv.expansion = 0.0;
    }
    w.hovered.bg_stroke = Stroke::new(1.0, p.line);
    // Sliders and checkboxes draw their filled part in bg_fill.
    w.inactive.bg_fill = p.raised;
}

/// The theme the user picked: follows the system, or always light or dark.
pub fn theme_button(ui: &mut Ui) {
    let pref = ui.ctx().options(|o| o.theme_preference);
    let (glyph, tip, next) = match pref {
        egui::ThemePreference::System => (icon::CIRCLE_HALF, "Theme: follows your system. Click for light.", egui::ThemePreference::Light),
        egui::ThemePreference::Light => (icon::SUN, "Theme: light. Click for dark.", egui::ThemePreference::Dark),
        egui::ThemePreference::Dark => (icon::MOON, "Theme: dark. Click to follow your system.", egui::ThemePreference::System),
    };
    if icon_button(ui, glyph, tip).clicked() {
        ui.ctx().set_theme(next);
    }
}

fn glyph(icon: &str) -> RichText {
    RichText::new(icon).size(ICON_SIZE)
}

/// A square icon button with no frame until hovered.
pub fn icon_button(ui: &mut Ui, icon: &str, tip: &str) -> Response {
    icon_button_enabled(ui, true, icon, tip)
}

/// An icon button that can be greyed out.
pub fn icon_button_enabled(ui: &mut Ui, enabled: bool, icon: &str, tip: &str) -> Response {
    ui.add_enabled(enabled, egui::Button::new(glyph(icon)).frame_when_inactive(false).min_size(Vec2::splat(BUTTON_H)))
        .on_hover_text(tip)
        .on_disabled_hover_text(tip)
}

/// An icon button that stays lit while `on`.
pub fn icon_toggle(ui: &mut Ui, on: bool, icon: &str, tip: &str) -> Response {
    ui.add(egui::Button::selectable(on, glyph(icon)).frame_when_inactive(on).min_size(Vec2::splat(BUTTON_H))).on_hover_text(tip)
}

/// A button with an icon and a label.
pub fn labelled(ui: &mut Ui, enabled: bool, icon: &str, label: &str, tip: &str) -> Response {
    ui.add_enabled(enabled, egui::Button::new((glyph(icon), label)).min_size(Vec2::new(0.0, BUTTON_H)))
        .on_hover_text(tip)
        .on_disabled_hover_text(tip)
}

/// The main action of a group: filled with the accent.
pub fn primary(ui: &mut Ui, enabled: bool, icon: &str, label: &str, tip: &str) -> Response {
    let accent = ui.visuals().hyperlink_color;
    let text_color = if ui.visuals().dark_mode { Color32::from_rgb(0x08, 0x1a, 0x18) } else { Color32::WHITE };
    ui.add_enabled(
        enabled,
        egui::Button::new((glyph(icon).color(text_color), RichText::new(label).color(text_color))).fill(accent).min_size(Vec2::new(0.0, BUTTON_H)),
    )
    .on_hover_text(tip)
    .on_disabled_hover_text(tip)
}

/// A full-width row in a list of tools: icon and name on the left, lit
/// while the tool is on.
pub fn tool_row(ui: &mut Ui, on: bool, icon: &str, label: &str, tip: &str) -> bool {
    // Leave room for the scroll bar, which floats over the content.
    let w = ui.available_width() - space::M;
    ui.add(
        egui::Button::selectable(on, (glyph(icon), label, Atom::grow()))
            .frame_when_inactive(on)
            .min_size(Vec2::new(w, BUTTON_H + 2.0)),
    )
    .on_hover_text(tip)
    .clicked()
}

/// A segmented control: one tab per choice, on a raised strip.
pub fn tabs<T: PartialEq + Copy>(ui: &mut Ui, current: &mut T, choices: &[(T, &str, String)]) {
    let width = ui.available_width();
    tabs_in(ui, width, current, choices);
}

/// [`tabs`] in a strip `width` wide.
pub fn tabs_in<T: PartialEq + Copy>(ui: &mut Ui, width: f32, current: &mut T, choices: &[(T, &str, String)]) {
    let fill = ui.visuals().faint_bg_color;
    egui::Frame::new().fill(fill).corner_radius(CornerRadius::same(RADIUS + 2)).inner_margin(Margin::same(3)).show(ui, |ui| {
        ui.spacing_mut().item_spacing.x = 2.0;
        let n = choices.len().max(1) as f32;
        let w = ((width - 8.0 - 2.0 * (n - 1.0)) / n).floor();
        ui.horizontal(|ui| {
            for (value, glyph_str, label) in choices {
                let on = *current == *value;
                let text = RichText::new(label.as_str());
                let text = if on { text.strong() } else { text };
                let mut b = egui::Button::new((RichText::new(*glyph_str).size(15.0), text)).min_size(Vec2::new(w, BUTTON_H - 4.0));
                if on {
                    b = b.fill(ui.visuals().window_fill).stroke(Stroke::new(1.0, ui.visuals().widgets.noninteractive.bg_stroke.color));
                } else {
                    b = b.frame_when_inactive(false);
                }
                if ui.add(b).clicked() {
                    *current = *value;
                }
            }
        });
    });
}

/// A small heading over a group of controls.
pub fn section(ui: &mut Ui, title: &str) {
    ui.add_space(space::S);
    ui.label(RichText::new(title).small().strong().color(ui.visuals().weak_text_color()));
}

/// A card: a softly raised group of controls.
pub fn card<R>(ui: &mut Ui, add: impl FnOnce(&mut Ui) -> R) -> R {
    egui::Frame::new()
        .fill(ui.visuals().faint_bg_color)
        .corner_radius(CornerRadius::same(RADIUS + 3))
        .inner_margin(Margin::same(10))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            add(ui)
        })
        .inner
}

/// The frame of a side panel: the panel colour with a hairline edge.
pub fn panel_frame(ui: &Ui) -> egui::Frame {
    egui::Frame::new().fill(ui.visuals().panel_fill).inner_margin(Margin::symmetric(10, 8))
}
