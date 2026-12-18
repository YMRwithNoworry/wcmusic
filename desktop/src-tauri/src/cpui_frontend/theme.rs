use cpui::{Color, Theme};

pub(super) fn theme(dark: bool) -> Theme {
    let (
        background,
        foreground,
        surface,
        sunken,
        accent,
        accent_hover,
        accent_foreground,
        muted_foreground,
        selection,
        border,
        border_strong,
        danger,
    ) = if dark {
        (
            Color::hex(0x171A1F),
            Color::hex(0xE5E7EB),
            Color::hex(0x20242A),
            Color::hex(0x282D34),
            Color::hex(0x78A9CF),
            Color::hex(0x87B3D4),
            Color::hex(0x10283B),
            Color::hex(0xA2A8B0),
            Color::hex(0x293742),
            Color::hex(0xFFFFFF).alpha(23.0 / 255.0),
            Color::hex(0xFFFFFF).alpha(33.0 / 255.0),
            Color::hex(0xCB5A5A),
        )
    } else {
        (
            Color::hex(0xFFFFFF),
            Color::hex(0x454A4F),
            Color::hex(0xFFFFFF),
            Color::hex(0xF1F3F5),
            Color::hex(0x558DB6),
            Color::hex(0x6397BC),
            Color::hex(0xFFFFFF),
            Color::hex(0x91969B),
            Color::hex(0xE2EDF5),
            Color::hex(0xDCE2E7),
            Color::hex(0xD6E3EC),
            Color::hex(0xC44F4F),
        )
    };

    let mut theme = if dark { Theme::dark() } else { Theme::light() };
    theme.background = background;
    theme.foreground = foreground;
    theme.surface = surface;
    theme.muted = sunken;
    theme.muted_foreground = muted_foreground;
    theme.border = border;
    theme.border_strong = border_strong;
    theme.accent = accent;
    theme.accent_hover = accent_hover;
    theme.accent_active = selection;
    theme.accent_foreground = accent_foreground;
    theme.secondary = selection;
    theme.secondary_foreground = foreground;
    theme.danger = danger;
    theme.ring = accent.alpha(0.5);
    theme.shadow = Color::hex(0x000000).alpha(0.0);
    theme.tooltip = surface;
    theme.tooltip_foreground = foreground;
    theme.selection = selection;
    theme.control_height_lg = 36.0;

    // The GPUI palette scales the shared 6 px radius to 0.67.
    theme.with_radius(4.0)
}
