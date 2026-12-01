use ely_core::theme::{Mode, Palette, Theme};
use gpui::{App, Hsla, Rgba};

pub(super) const FONT: &str = "MiSans";

pub(crate) fn apply_brand_theme(mode: Mode, cx: &mut App) {
    let dark = mode == Mode::Dark;
    let mut colors = if dark {
        Palette::dark(false)
    } else {
        Palette::light(false)
    };
    let color = |hex| Hsla::from(Rgba::try_from(hex).expect("WCMusic theme color"));
    if dark {
        colors.bg = color("#171A1F");
        colors.fg = color("#E5E7EB");
        colors.surface = color("#20242A");
        colors.sunken = color("#282D34");
        colors.accent = color("#78A9CF");
        colors.on_accent = color("#10283B");
        colors.fg_muted = color("#A2A8B0");
        colors.selection = color("#293742");
        colors.border = color("#FFFFFF17");
        colors.border_strong = color("#FFFFFF21");
        colors.danger = color("#CB5A5A");
    } else {
        colors.bg = color("#FFFFFF");
        colors.fg = color("#454A4F");
        colors.surface = color("#FFFFFF");
        colors.sunken = color("#F1F3F5");
        colors.accent = color("#558DB6");
        colors.on_accent = color("#FFFFFF");
        colors.fg_muted = color("#91969B");
        colors.selection = color("#E2EDF5");
        colors.border = color("#DCE2E7");
        colors.border_strong = color("#D6E3EC");
        colors.danger = color("#C44F4F");
    }
    colors.overlay = colors.surface;
    colors.hover = colors.selection;
    colors.active = colors.selection;
    colors.accent_hover = Hsla {
        l: (colors.accent.l + 0.04).min(1.0),
        ..colors.accent
    };
    colors.focus = colors.accent.opacity(0.5);
    colors.shadow = gpui::transparent_black();
    Theme::update(cx, |theme| {
        theme.font_family = FONT.into();
        theme.radius_scale = 0.67;
    });
    Theme::set_palette(mode, Some(colors), cx);
    Theme::set_mode_now(mode, cx);
}

pub(super) fn sidebar(dark: bool) -> Hsla {
    gpui::rgb(if dark { 0x1B1E23 } else { 0xEAF1F6 }).into()
}

pub(super) fn selected_text(dark: bool) -> Hsla {
    gpui::rgb(if dark { 0xDBECF8 } else { 0x346D96 }).into()
}
