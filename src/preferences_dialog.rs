use std::cell::Cell;

use gpui_kit::component::{
    ActiveTheme as _, WindowExt as _,
    button::{Button, ButtonVariants as _},
    checkbox::Checkbox,
    form::{Field, Form},
    h_flex,
    input::{Input, InputEvent, InputState},
    v_flex,
};
use gpui_kit::{
    App, AppContext as _, Context, Entity, Focusable as _, IntoElement, ParentElement as _, Render,
    Styled as _, Subscription, WeakEntity, Window, div, prelude::FluentBuilder as _, rems,
};

use crate::{
    timer::{Phase, Schedule},
    timer_view::TimerView,
    workspace::Preferences,
};

/// Opens an editor whose draft is discarded if the settings dialog is dismissed.
pub(crate) fn open(
    preferences: Preferences,
    owner: WeakEntity<TimerView>,
    window: &mut Window,
    cx: &mut App,
) {
    let editor = cx.new(|cx| PreferencesDialog::new(preferences, owner, window, cx));
    let initial_focus = Cell::new(true);
    window.open_dialog(cx, move |dialog, window, cx| {
        if initial_focus.replace(false) {
            editor
                .read(cx)
                .focus
                .read(cx)
                .focus_handle(cx)
                .focus(window, cx);
        }
        dialog
            .title("Settings")
            .centered()
            .width(rems(27.).to_pixels(window.rem_size()))
            .overlay_closable(false /* Keep a draft until it is saved or canceled. */)
            .child(editor.clone())
    });
}

struct PreferencesDialog {
    owner: WeakEntity<TimerView>,
    focus: Entity<InputState>,
    short_break: Entity<InputState>,
    long_break: Entity<InputState>,
    rounds: Entity<InputState>,
    auto_focus: bool,
    auto_break: bool,
    light_theme: bool,
    timer_sounds: bool,
    error: Option<&'static str>,
    _subscriptions: Vec<Subscription>,
}

impl PreferencesDialog {
    fn new(
        preferences: Preferences,
        owner: WeakEntity<TimerView>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let schedule = preferences.schedule();
        let defaults = Schedule::default();
        let [focus, short_break, long_break] = Phase::ALL.map(|phase| {
            cx.new(|cx| {
                InputState::new(window, cx)
                    .default_value(schedule.minutes(phase).to_string())
                    .placeholder(defaults.minutes(phase).to_string())
            })
        });
        let rounds = cx.new(|cx| {
            InputState::new(window, cx)
                .default_value(schedule.rounds().to_string())
                .placeholder(defaults.rounds().to_string())
        });
        let subscriptions = [&focus, &short_break, &long_break, &rounds]
            .into_iter()
            .map(|input| {
                cx.subscribe_in(input, window, |this, _, event, window, cx| {
                    if matches!(event, InputEvent::PressEnter { .. }) {
                        this.save(window, cx);
                    }
                })
            })
            .collect();
        Self {
            owner,
            focus,
            short_break,
            long_break,
            rounds,
            auto_focus: schedule.autostart(Phase::Focus),
            auto_break: schedule.autostart(Phase::ShortBreak),
            light_theme: preferences.light_theme(),
            timer_sounds: preferences.timer_sounds(),
            error: None,
            _subscriptions: subscriptions,
        }
    }

    fn preferences(&self, cx: &App) -> Result<Preferences, &'static str> {
        let parse_minutes = |input: &Entity<InputState>, message| {
            input
                .read(cx)
                .value()
                .trim()
                .parse::<u16>()
                .ok()
                .filter(|value| (1..=Schedule::MAX_MINUTES).contains(value))
                .ok_or(message)
        };
        let minutes = [
            parse_minutes(&self.focus, "Focus length must be 1–180 minutes.")?,
            parse_minutes(
                &self.short_break,
                "Short break length must be 1–180 minutes.",
            )?,
            parse_minutes(&self.long_break, "Long break length must be 1–180 minutes.")?,
        ];
        let rounds = self
            .rounds
            .read(cx)
            .value()
            .trim()
            .parse::<u8>()
            .ok()
            .filter(|value| (1..=Schedule::MAX_ROUNDS).contains(value))
            .ok_or("Rounds per cycle must be between 1 and 18.")?;
        let schedule = Schedule::new(minutes, rounds, self.auto_focus, self.auto_break)
            .ok_or("Check the interval lengths and rounds per cycle.")?;
        let mut preferences = Preferences::new(schedule, self.light_theme);
        preferences.set_timer_sounds(self.timer_sounds);
        Ok(preferences)
    }

    fn save(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        match self.preferences(cx) {
            Ok(preferences) => {
                let _ = self
                    .owner
                    .update(cx, |view, cx| view.set_preferences(preferences, cx));
                window.close_dialog(cx);
            }
            Err(error) => {
                self.error = Some(error);
                cx.notify();
            }
        }
    }
}

impl Render for PreferencesDialog {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme();
        v_flex()
            .gap_4()
            .child(
                div()
                    .text_sm()
                    .text_color(theme.muted_foreground)
                    .child("New durations don’t change a running or paused interval."),
            )
            .child(
                Form::new()
                    .columns(2)
                    .child(duration_field("Focus (min)", "setting-focus", &self.focus))
                    .child(duration_field(
                        "Short break (min)",
                        "setting-short-break",
                        &self.short_break,
                    ))
                    .child(duration_field(
                        "Long break (min)",
                        "setting-long-break",
                        &self.long_break,
                    ))
                    .child(duration_field(
                        "Rounds per cycle",
                        "setting-rounds",
                        &self.rounds,
                    )),
            )
            .child(
                v_flex()
                    .gap_2()
                    .pt_3()
                    .border_t_1()
                    .border_color(theme.border)
                    .child(
                        Checkbox::new("auto-focus")
                            .label("Start focus automatically after breaks")
                            .checked(self.auto_focus)
                            .on_change(cx.listener(|this, checked, _, cx| {
                                this.auto_focus = *checked;
                                cx.notify();
                            })),
                    )
                    .child(
                        Checkbox::new("auto-break")
                            .label("Start breaks automatically after focus")
                            .checked(self.auto_break)
                            .on_change(cx.listener(|this, checked, _, cx| {
                                this.auto_break = *checked;
                                cx.notify();
                            })),
                    )
                    .child(
                        Checkbox::new("timer-sounds")
                            .label("Play a sound when the timer ends")
                            .checked(self.timer_sounds)
                            .on_change(cx.listener(|this, checked, _, cx| {
                                this.timer_sounds = *checked;
                                cx.notify();
                            })),
                    )
                    .child(
                        Checkbox::new("light-theme")
                            .label("Use light theme")
                            .checked(self.light_theme)
                            .on_change(cx.listener(|this, checked, _, cx| {
                                this.light_theme = *checked;
                                cx.notify();
                            })),
                    ),
            )
            .when_some(self.error, |form, error| {
                form.child(div().text_sm().text_color(theme.danger).child(error))
            })
            .child(
                h_flex()
                    .justify_end()
                    .gap_2()
                    .pt_2()
                    .child(
                        Button::new("cancel-settings")
                            .outline()
                            .label("Cancel")
                            .on_click(|_, window, cx| window.close_dialog(cx)),
                    )
                    .child(
                        Button::new("save-settings")
                            .primary()
                            .label("Save")
                            .on_click(cx.listener(|this, _, window, cx| this.save(window, cx))),
                    ),
            )
    }
}

fn duration_field(label: &'static str, id: &'static str, input: &Entity<InputState>) -> Field {
    Field::new()
        .label(label)
        .child(Input::new(input).id(id).aria_label(label).w_full())
}
