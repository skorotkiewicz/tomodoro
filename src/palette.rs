use gpui_kit::{
    App, Hsla,
    component::{ActiveTheme, Theme, ThemeMode},
    rgb,
};

use crate::timer::Phase;

/// Installs Tomodoro's light or dark colors in GPUI Kit's semantic theme.
pub(crate) fn apply(light: bool, cx: &mut App) {
    Theme::change(
        if light {
            ThemeMode::Light
        } else {
            ThemeMode::Dark
        },
        None,
        cx,
    );
    Theme::update(cx, |theme| {
        let colors = &mut theme.colors;
        let (base, surface, raised, text, muted, border, accent, on_accent, hover, pressed) =
            if light {
                (
                    0xf9f8fd, 0xf0edf9, 0xe7e2f4, 0x252137, 0x645d79, 0xd8d1e8, 0x5942a6, 0xffffff,
                    0x49348b, 0x3b2b70,
                )
            } else {
                (
                    0x1c1b2b, 0x232236, 0x302d46, 0xf4f1ff, 0xb4adc9, 0x3c3854, 0xc3b2ff, 0x221838,
                    0xd5c8ff, 0xb19deb,
                )
            };
        colors.background = rgb(base).into();
        colors.foreground = rgb(text).into();
        colors.title_bar = rgb(surface).into();
        colors.status_bar = rgb(surface).into();
        colors.muted = rgb(raised).into();
        colors.muted_foreground = rgb(muted).into();
        colors.group_box = rgb(surface).into();
        colors.group_box_foreground = colors.foreground;
        colors.popover = rgb(surface).into();
        colors.popover_foreground = colors.foreground;
        colors.list = colors.popover;
        colors.list_hover = colors.muted;
        colors.list_active = colors.muted;
        colors.list_active_border = rgb(accent).into();
        colors.border = rgb(border).into();
        colors.input = colors.border;
        colors.ring = rgb(accent).into();
        colors.primary = rgb(accent).into();
        colors.primary_foreground = rgb(on_accent).into();
        colors.primary_hover = rgb(hover).into();
        colors.primary_active = rgb(pressed).into();
        colors.button_primary = colors.primary;
        colors.button_primary_foreground = colors.primary_foreground;
        colors.button_primary_hover = colors.primary_hover;
        colors.button_primary_active = colors.primary_active;
        colors.accent = colors.muted;
        colors.accent_foreground = colors.foreground;
        colors.button = colors.group_box;
        colors.button_foreground = colors.foreground;
        colors.button_hover = colors.muted;
        colors.button_active = colors.muted;
        colors.tab_bar_segmented = colors.group_box;
        colors.tab_foreground = colors.muted_foreground;
        colors.tab_active = colors.muted;
        colors.tab_active_foreground = colors.foreground;
        colors.progress_bar = colors.primary;
    });
}

/// Countdown colors distinguish intervals, which are also labeled in text.
pub(crate) fn phase_color(phase: Phase, cx: &App) -> Hsla {
    rgb(match (cx.theme().is_dark(), phase) {
        (true, Phase::Focus) => 0xff8e91,
        (true, Phase::ShortBreak) => 0x72dec6,
        (true, Phase::LongBreak) => 0x83ccf3,
        (false, Phase::Focus) => 0xb63b4d,
        (false, Phase::ShortBreak) => 0x116c5c,
        (false, Phase::LongBreak) => 0x246893,
    })
    .into()
}
