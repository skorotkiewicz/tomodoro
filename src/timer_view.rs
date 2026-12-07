use std::{
    collections::BTreeMap,
    path::{Path, PathBuf},
    time::{Instant, SystemTime},
};

use gpui_kit::component::{
    ActiveTheme as _, Disableable as _, Icon, IconName, IndexPath, Sizable as _, WindowExt as _,
    button::{Button, ButtonVariants as _},
    h_flex,
    menu::{DropdownMenu as _, PopupMenuItem},
    progress::{Progress, ProgressCircle},
    scroll::ScrollableElement as _,
    select::{SearchableVec, Select, SelectEvent, SelectItem, SelectState},
    slider::{Slider, SliderEvent, SliderState},
    switch::Switch,
    tab::{Tab, TabBar},
    v_flex,
};
use gpui_kit::{
    Anchor, App, AppContext as _, Context, ElementId, Entity, FocusHandle, FontWeight,
    InteractiveElement as _, IntoElement, KeyBinding, ParentElement as _, Render, SharedString,
    Styled as _, Subscription, Window, actions, div, prelude::FluentBuilder as _, relative, rems,
};

use crate::{
    palette, preferences_dialog, task_dialog,
    timer::{Phase, Playback, Timer},
    timer_session::{SoundPlayback, TimerCommand, TimerSession},
    workspace::{Preferences, Workspace},
};

// An outline stopwatch to match the visual weight of the bundled controls.
const TIMER_ICON: &[u8] = br#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><circle cx="12" cy="14" r="8"/><path d="M9 2h6m-3 4v-4m0 12V9m5.7-.7L20 6"/></svg>"#;

const KEY_CONTEXT: &str = "Tomodoro";

actions!(
    tomodoro,
    [
        /// Starts, pauses, or resumes the countdown.
        ToggleCountdown,
        /// Resets the current interval.
        ResetInterval,
        /// Advances to the next interval without recording a session.
        SkipInterval,
        /// Opens timer and appearance settings.
        OpenSettings,
        /// Quits the application.
        Quit,
    ]
);

/// Registers application shortcuts before opening the window.
pub(crate) fn bind_keys(cx: &mut App) {
    #[cfg(target_os = "macos")]
    let keys = ["cmd-enter", "cmd-r", "cmd-shift-right", "cmd-,", "cmd-q"];
    #[cfg(not(target_os = "macos"))]
    let keys = [
        "ctrl-enter",
        "ctrl-r",
        "ctrl-shift-right",
        "ctrl-,",
        "ctrl-q",
    ];
    let [toggle, reset, skip, settings, quit] = keys;
    cx.bind_keys([
        KeyBinding::new(toggle, ToggleCountdown, Some(KEY_CONTEXT)),
        KeyBinding::new(reset, ResetInterval, Some(KEY_CONTEXT)),
        KeyBinding::new(skip, SkipInterval, Some(KEY_CONTEXT)),
        KeyBinding::new(settings, OpenSettings, Some(KEY_CONTEXT)),
        KeyBinding::new(quit, Quit, None),
    ]);
    cx.on_action(|_: &Quit, cx| cx.quit());
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Page {
    Timer,
    Statistics,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Period {
    Week,
    Month,
    All,
}

impl Period {
    fn days(self) -> Option<u64> {
        match self {
            Self::Week => Some(7),
            Self::Month => Some(30),
            Self::All => None,
        }
    }
}

impl SelectItem for Period {
    type Value = Self;

    fn title(&self) -> SharedString {
        match self {
            Self::Week => "Last 7 days",
            Self::Month => "Last 30 days",
            Self::All => "All time",
        }
        .into()
    }

    fn value(&self) -> &Self::Value {
        self
    }
}

#[derive(Clone)]
struct TaskChoice(Option<SharedString>);

impl SelectItem for TaskChoice {
    type Value = Option<SharedString>;

    fn title(&self) -> SharedString {
        self.0
            .as_ref()
            .map_or_else(|| "No task".into(), SharedString::clone)
    }

    fn value(&self) -> &Self::Value {
        &self.0
    }
}

/// The window’s presentation of the live timer session.
pub(crate) struct TimerView {
    session: Entity<TimerSession>,
    page: Page,
    volume_slider: Entity<SliderState>,
    task_picker: Entity<SelectState<SearchableVec<TaskChoice>>>,
    period_picker: Entity<SelectState<SearchableVec<Period>>>,
    primary_focus: FocusHandle,
    _subscriptions: [Subscription; 4],
}

impl TimerView {
    pub(crate) fn new(
        session: Entity<TimerSession>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let selected_task = session
            .read(cx)
            .workspace()
            .selected_task()
            .map(SharedString::from);
        let tasks = Self::task_choices(session.read(cx).workspace());
        let task_picker = cx.new(|cx| {
            let mut select = SelectState::new(tasks, None, window, cx);
            select.set_selected_value(&selected_task, window, cx);
            select
        });
        let period_picker = cx.new(|cx| {
            SelectState::new(
                SearchableVec::new(vec![Period::Week, Period::Month, Period::All]),
                Some(IndexPath::default()),
                window,
                cx,
            )
            .searchable(false)
        });
        let task_subscription = cx.subscribe(&task_picker, |this, _, event, cx| {
            let SelectEvent::Confirm(Some(task)) = event else {
                return;
            };
            this.session
                .update(cx, |session, cx| session.choose_task(task.as_deref(), cx));
        });
        let period_subscription = cx.subscribe(
            &period_picker,
            |_, _, _: &SelectEvent<SearchableVec<Period>>, cx| cx.notify(),
        );
        let volume = session.read(cx).workspace().audio().volume();
        let volume_slider = cx.new(|_| {
            SliderState::new()
                .min(0.)
                .max(100.)
                .step(1.)
                .default_value(f32::from(volume))
        });
        let volume_subscription = cx.subscribe(&volume_slider, |this, _, event, cx| {
            this.session.update(cx, |session, cx| match event {
                SliderEvent::Change(value) => session.set_volume(value.start().round() as u8, cx),
                SliderEvent::Release(_) => session.persist(cx),
            });
        });
        let refresh = cx.observe(&session, |_, _, cx| cx.notify());
        let primary_focus = cx.focus_handle().tab_stop(true);
        primary_focus.focus(window, cx);
        Self {
            session,
            task_picker,
            period_picker,
            primary_focus,
            page: Page::Timer,
            volume_slider,
            _subscriptions: [
                task_subscription,
                period_subscription,
                volume_subscription,
                refresh,
            ],
        }
    }

    fn task_choices(workspace: &Workspace) -> SearchableVec<TaskChoice> {
        let choices = std::iter::once(TaskChoice(None))
            .chain(workspace.tasks().map(|name| TaskChoice(Some(name.into()))))
            .collect::<Vec<_>>();
        SearchableVec::new(choices)
    }

    pub(crate) fn add_task(
        &mut self,
        name: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Result<(), &'static str> {
        self.session
            .update(cx, |session, cx| session.add_task(name, cx))?;
        let workspace = self.session.read(cx).workspace();
        let tasks = Self::task_choices(workspace);
        let task = workspace.selected_task().map(SharedString::from);
        self.task_picker.update(cx, |picker, cx| {
            picker.set_items(tasks, window, cx);
            picker.set_selected_value(&task, window, cx);
        });
        Ok(())
    }

    pub(crate) fn set_preferences(&mut self, preferences: Preferences, cx: &mut Context<Self>) {
        self.session
            .update(cx, |session, cx| session.set_preferences(preferences, cx));
    }

    fn update_timer(&mut self, command: TimerCommand, cx: &mut Context<Self>) {
        self.session
            .update(cx, |session, cx| session.update_timer(command, cx));
    }

    fn open_settings(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !window.has_active_dialog(cx) {
            preferences_dialog::open(
                self.session.read(cx).workspace().preferences(),
                cx.entity().downgrade(),
                window,
                cx,
            );
        }
    }

    fn render_header(&self, cx: &Context<Self>) -> impl IntoElement {
        let theme = cx.theme();
        h_flex()
            .flex_none()
            .min_h_16()
            .px_6()
            .gap_4()
            .justify_between()
            .bg(theme.title_bar)
            .border_b_1()
            .border_color(theme.border)
            .child(
                h_flex()
                    .gap_3()
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .justify_center()
                            .size_9()
                            .bg(theme.primary)
                            .text_color(theme.primary_foreground)
                            .rounded(theme.radius)
                            .child(Icon::empty().data(TIMER_ICON).size_5()),
                    )
                    .child(
                        div()
                            .text_lg()
                            .font_weight(FontWeight::SEMIBOLD)
                            .child("Tomodoro"),
                    ),
            )
            .child(
                TabBar::new("workspace-pages")
                    .pill()
                    .child(Tab::new().label("Timer"))
                    .child(Tab::new().label("Statistics"))
                    .selected_index(usize::from(self.page == Page::Statistics))
                    .on_click(cx.listener(|this, ix, _, cx| {
                        this.page = if *ix == 0 {
                            Page::Timer
                        } else {
                            Page::Statistics
                        };
                        cx.notify();
                    })),
            )
            .child(
                Button::new("settings")
                    .ghost()
                    .label("Settings…")
                    .icon(IconName::Settings)
                    .tooltip_with_action("Settings", &OpenSettings, Some(KEY_CONTEXT))
                    .on_click(cx.listener(|this, _, window, cx| this.open_settings(window, cx))),
            )
    }

    fn render_timer(&self, cx: &Context<Self>) -> impl IntoElement {
        let theme = cx.theme();
        let session = self.session.read(cx);
        let timer = session.timer();
        let phase = timer.phase();
        let playback = timer.playback();
        let (state_label, action_label, action_icon) = match playback {
            Playback::Ready => ("Ready", "Start", IconName::Play),
            Playback::Running { .. } => ("Running", "Pause", IconName::Pause),
            Playback::Paused { .. } => ("Paused", "Resume", IconName::Play),
        };
        let now = Instant::now();
        let clock = Self::clock(timer, now);
        let phase_color = palette::phase_color(phase, cx);
        let can_choose_task = session.can_choose_task();
        let has_tasks = session.workspace().tasks().next().is_some();
        let task_description = if !can_choose_task {
            "The task is locked during this focus session."
        } else if has_tasks {
            "Completed sessions count toward this task."
        } else {
            "Add a task to track where your focus time goes."
        };
        v_flex()
            .id("timer-page")
            .min_h_0()
            .flex_1()
            .overflow_y_scrollbar()
            .child(
                v_flex()
                    .min_h_full()
                    .items_center()
                    .justify_center()
                    .gap_6()
                    .p_6()
                    .child(
                        TabBar::new("phases")
                            .segmented()
                            .selected_index(match phase {
                                Phase::Focus => 0,
                                Phase::ShortBreak => 1,
                                Phase::LongBreak => 2,
                            })
                            .children(Phase::ALL.map(|phase| Tab::new().label(phase.label())))
                            .on_click(cx.listener(|this, ix, _, cx| {
                                if let Some(&phase) = Phase::ALL.get(*ix) {
                                    this.update_timer(TimerCommand::Select(phase), cx);
                                }
                            })),
                    )
                    .child(
                        ProgressCircle::new("countdown-ring")
                            .size(rems(17.5))
                            .flex_none()
                            .rounded_full()
                            .bg(theme.group_box)
                            .color(phase_color)
                            .value(timer.remaining_fraction(now) * 100.)
                            .accessibility_label(format!(
                                "{}: {clock} remaining, {state_label}",
                                phase.label()
                            ))
                            .child(
                                v_flex()
                                    .items_center()
                                    .gap_2()
                                    .child(
                                        div()
                                            .text_sm()
                                            .font_weight(FontWeight::SEMIBOLD)
                                            .text_color(phase_color)
                                            .child(phase.label()),
                                    )
                                    .child(
                                        div()
                                            .font_family(theme.mono_font_family.clone())
                                            .text_size(rems(3.55))
                                            .line_height(relative(1.12))
                                            .font_weight(FontWeight::SEMIBOLD)
                                            .child(clock),
                                    )
                                    .child(
                                        div()
                                            .text_sm()
                                            .text_color(theme.muted_foreground)
                                            .child(state_label),
                                    ),
                            ),
                    )
                    .child(
                        h_flex()
                            .gap_3()
                            .justify_center()
                            .child(
                                Button::new("reset")
                                    .outline()
                                    .large()
                                    .icon(IconName::RotateCw)
                                    .label("Reset")
                                    .disabled(playback == Playback::Ready)
                                    .tooltip_with_action(
                                        "Reset timer",
                                        &ResetInterval,
                                        Some(KEY_CONTEXT),
                                    )
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.update_timer(TimerCommand::Reset, cx)
                                    })),
                            )
                            .child(
                                Button::new("toggle")
                                    .primary()
                                    .large()
                                    .min_w_32()
                                    .label(action_label)
                                    .icon(action_icon)
                                    .track_focus(&self.primary_focus)
                                    .tooltip_with_action(
                                        "Start, pause, or resume the timer",
                                        &ToggleCountdown,
                                        Some(KEY_CONTEXT),
                                    )
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.update_timer(TimerCommand::Toggle, cx)
                                    })),
                            )
                            .child(
                                Button::new("skip")
                                    .outline()
                                    .large()
                                    .icon(IconName::ArrowRight)
                                    .label("Skip")
                                    .tooltip_with_action(
                                        "Skip interval",
                                        &SkipInterval,
                                        Some(KEY_CONTEXT),
                                    )
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.update_timer(TimerCommand::Skip, cx)
                                    })),
                            ),
                    )
                    .child(
                        v_flex()
                            .max_w(rems(28.))
                            .w_full()
                            .gap_2()
                            .pt_4()
                            .border_t_1()
                            .border_color(theme.border)
                            .child(
                                h_flex()
                                    .gap_3()
                                    .child(
                                        div()
                                            .flex_none()
                                            .text_sm()
                                            .font_weight(FontWeight::MEDIUM)
                                            .child("Task"),
                                    )
                                    .child(
                                        Select::new(&self.task_picker)
                                            .id("focus-task")
                                            .accessibility_label("Focus task")
                                            .flex_1()
                                            .min_w_0()
                                            .disabled(!can_choose_task),
                                    )
                                    .child(
                                        Button::new("add-task")
                                            .outline()
                                            .label("Add task…")
                                            .icon(IconName::Plus)
                                            .flex_none()
                                            .on_click(cx.listener(|_, _, window, cx| {
                                                task_dialog::open(
                                                    cx.entity().downgrade(),
                                                    window,
                                                    cx,
                                                )
                                            })),
                                    ),
                            )
                            .child(
                                div()
                                    .text_sm()
                                    .text_color(theme.muted_foreground)
                                    .child(task_description),
                            )
                            .child(self.render_focus_audio(cx)),
                    ),
            )
    }

    fn render_focus_audio(&self, cx: &Context<Self>) -> impl IntoElement {
        let theme = cx.theme();
        let session = self.session.read(cx);
        let audio = session.workspace().audio();
        let track = audio.selected_track().map(track_name);
        let failure = session.sound_notice().or(match session.sound() {
            SoundPlayback::Unavailable(message) => Some(*message),
            _ => None,
        });
        let status: SharedString = if let Some(message) = failure {
            message.into()
        } else if session.is_selecting_track() {
            "Selecting audio file…".into()
        } else if audio.is_enabled() && audio.volume() == 0 {
            "Muted.".into()
        } else {
            match (session.sound(), track.as_deref()) {
                (SoundPlayback::Starting { .. }, _) => "Opening audio output…".into(),
                (SoundPlayback::Noise(_), _) => "Playing pink noise.".into(),
                (SoundPlayback::Track(_), Some(name)) => {
                    if matches!(session.timer().playback(), Playback::Paused { .. }) {
                        format!("Paused: {name}").into()
                    } else {
                        format!("Playing on repeat: {name}").into()
                    }
                }
                (_, Some(name)) => format!("Loops during focus: {name}").into(),
                _ => "Soft pink noise while the focus timer runs.".into(),
            }
        };
        v_flex()
            .mt_2()
            .gap_1()
            .pt_3()
            .border_t_1()
            .border_color(theme.border)
            .child(
                h_flex()
                    .gap_3()
                    .child(
                        Switch::new("focus-audio")
                            .label("Focus audio")
                            .checked(audio.is_enabled())
                            .on_change(cx.listener(|this, enabled, _, cx| {
                                this.session.update(cx, |session, cx| {
                                    session.set_sound_enabled(*enabled, cx)
                                });
                            })),
                    )
                    .child(self.render_sound_menu(cx))
                    .child(
                        h_flex()
                            .flex_1()
                            .min_w_0()
                            .gap_2()
                            .justify_end()
                            .text_sm()
                            .text_color(theme.muted_foreground)
                            .child(div().flex_none().child("Volume"))
                            .child(
                                Slider::new(&self.volume_slider)
                                    .accessibility_label("Focus audio volume")
                                    .w(rems(7.5))
                                    .min_w_0()
                                    .disabled(!audio.is_enabled()),
                            )
                            .child(
                                div()
                                    .w_10()
                                    .flex_none()
                                    .text_right()
                                    .child(format!("{}%", audio.volume())),
                            ),
                    ),
            )
            .child(
                div()
                    .min_w_0()
                    .text_sm()
                    .text_color(if failure.is_some() {
                        theme.danger
                    } else {
                        theme.muted_foreground
                    })
                    .when(failure.is_none(), |label| label.truncate())
                    .child(status),
            )
    }

    fn render_sound_menu(&self, cx: &Context<Self>) -> impl IntoElement {
        let current = self.session.read(cx);
        let active = current.workspace().audio().selected_track().map(track_name);
        let session = self.session.downgrade();
        Button::new("focus-sound-menu")
            .label("Sound")
            .small()
            .outline()
            .dropdown_caret(true)
            .tooltip(active.unwrap_or_else(|| "Focus noise".into()))
            .disabled(current.is_selecting_track())
            .dropdown_menu_with_anchor(Anchor::TopLeft, move |menu, window, cx| {
                let Ok(current) = session.read_with(cx, |session, _| {
                    let audio = session.workspace().audio();
                    (
                        audio.selected_track().map(PathBuf::from),
                        audio.recent_tracks().map(PathBuf::from).collect::<Vec<_>>(),
                    )
                }) else {
                    return menu;
                };
                let (selected, recent) = current;
                let mut menu = menu.max_w(rems(24.).to_pixels(window.rem_size())).item(
                    PopupMenuItem::new("Focus noise")
                        .checked(selected.is_none())
                        .on_click({
                            let session = session.clone();
                            move |_, _, cx| {
                                let _ = session.update(cx, TimerSession::select_focus_noise);
                            }
                        }),
                );
                if !recent.is_empty() {
                    menu = menu.separator().label("Recent files");
                    for path in recent {
                        menu = menu.item(
                            PopupMenuItem::new(track_name(&path))
                                .checked(selected.as_ref() == Some(&path))
                                .on_click({
                                    let session = session.clone();
                                    move |_, _, cx| {
                                        let _ = session.update(cx, |session, cx| {
                                            session.select_recent_track(path.clone(), cx);
                                        });
                                    }
                                }),
                        );
                    }
                }
                menu.separator()
                    .item(PopupMenuItem::new("Choose audio file…").on_click({
                        let session = session.clone();
                        move |_, _, cx| {
                            let _ = session.update(cx, TimerSession::choose_track);
                        }
                    }))
            })
    }

    fn render_statistics(&self, cx: &Context<Self>) -> impl IntoElement {
        let theme = cx.theme();
        let period = self
            .period_picker
            .read(cx)
            .selected_value()
            .copied()
            .unwrap_or(Period::Week);
        let mut totals: BTreeMap<Option<&str>, (usize, u64)> = BTreeMap::new();
        let (mut count, mut seconds) = (0, 0);
        let workspace = self.session.read(cx).workspace();
        for session in workspace.sessions_since(period.days(), SystemTime::now()) {
            count += 1;
            seconds += session.seconds();
            let total = totals.entry(session.task()).or_default();
            total.0 += 1;
            total.1 += session.seconds();
        }
        let mut ranked = totals.into_iter().collect::<Vec<_>>();
        ranked.sort_by_key(|(_, (_, seconds))| std::cmp::Reverse(*seconds));
        let task_count = ranked.len();

        v_flex().id("stats-page").min_h_0().flex_1().overflow_y_scrollbar()
            .child(v_flex().max_w(rems(44.)).w_full().mx_auto().p_6().gap_6()
                .child(h_flex().gap_4().justify_between()
                    .child(v_flex().gap_1().child(div().text_2xl().font_weight(FontWeight::SEMIBOLD).child("Focus statistics"))
                        .child(div().text_sm().text_color(theme.muted_foreground).child("Only completed focus sessions are counted.")))
                    .child(Select::new(&self.period_picker).id("statistics-period").w(rems(9.)).flex_none().accessibility_label("Statistics period")))
                .child(h_flex().items_stretch().gap_4().p_4().border_1().border_color(theme.border)
                    .rounded(theme.radius_lg).bg(theme.group_box)
                    .child(statistic("Focus time", format_duration(seconds), cx))
                    .child(statistic("Sessions", count.to_string(), cx).pl_4().border_l_1().border_color(theme.border))
                    .child(statistic("Average session", format_duration(seconds.checked_div(count).unwrap_or_default()), cx)
                        .pl_4().border_l_1().border_color(theme.border)))
                .child(v_flex().gap_3().child(div().text_lg().font_weight(FontWeight::SEMIBOLD).child("Time by task"))
                    .map(|column| if count == 0 {
                        column.child(div().py_6().text_sm().text_color(theme.muted_foreground)
                            .child("No focus sessions in this period. Complete a session to see it here."))
                    } else {
                        // The summary displays the most-used tasks, not the full session log.
                        column.children(ranked.into_iter().take(12).map(|(task, (count, task_seconds))| {
                            let name = task.unwrap_or("No task");
                            v_flex().gap_2().py_3().border_t_1().border_color(theme.border)
                                .child(h_flex().gap_3().justify_between()
                                    .child(div().min_w_0().font_weight(FontWeight::MEDIUM).child(name.to_owned()))
                                    .child(div().flex_none().text_sm().font_family(theme.mono_font_family.clone()).child(format_duration(task_seconds))))
                                .child(Progress::new((ElementId::from("task-total"), SharedString::from(task.unwrap_or(""))))
                                    .accessibility_label(format!("Focus time for {name}"))
                                    .value(100. * task_seconds as f32 / seconds as f32))
                                .child(div().text_xs().text_color(theme.muted_foreground)
                                    .child(if count == 1 { "1 session".to_owned() } else { format!("{count} sessions") }))
                        })).when(task_count > 12, |column| column.child(div().text_sm().text_color(theme.muted_foreground)
                            .child(format!("Showing the 12 highest totals out of {task_count}."))))
                    })))
    }

    fn clock(timer: &Timer, now: Instant) -> String {
        let seconds = timer.remaining(now).as_nanos().div_ceil(1_000_000_000) as u64;
        format!("{:02}:{:02}", seconds / 60, seconds % 60)
    }

    fn render_status(&self, cx: &Context<Self>) -> impl IntoElement {
        let theme = cx.theme();
        let session = self.session.read(cx);
        let timer = session.timer();
        let round = timer.round();
        let rounds = session.workspace().preferences().schedule().rounds();
        let phase = timer.phase();
        let round_text = if phase == Phase::Focus {
            format!("Focus round {round} of {rounds}")
        } else {
            format!("Break after round {round} of {rounds}")
        };
        h_flex()
            .flex_none()
            .min_h_12()
            .px_6()
            .gap_3()
            .justify_between()
            .text_sm()
            .text_color(theme.muted_foreground)
            .bg(theme.status_bar)
            .border_t_1()
            .border_color(theme.border)
            .child(
                h_flex()
                    .gap_3()
                    .child(round_text)
                    .child(h_flex().gap_1().children((1..=rounds).map(|ix| {
                        div().size_1p5().rounded_full().bg(if ix <= round {
                            theme.primary
                        } else {
                            theme.border
                        })
                    }))),
            )
            .child(if self.page == Page::Timer {
                format!("Next: {}", timer.next_phase().label())
            } else {
                format!("{} · {}", phase.label(), Self::clock(timer, Instant::now()))
            })
    }
}

impl Render for TimerView {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme();
        let main = match self.page {
            Page::Timer => self.render_timer(cx).into_any_element(),
            Page::Statistics => self.render_statistics(cx).into_any_element(),
        };
        v_flex()
            .size_full()
            .bg(theme.background)
            .text_color(theme.foreground)
            .key_context(KEY_CONTEXT)
            .on_action(cx.listener(|this, _: &ToggleCountdown, _, cx| {
                this.update_timer(TimerCommand::Toggle, cx);
            }))
            .on_action(cx.listener(|this, _: &ResetInterval, _, cx| {
                if this.session.read(cx).timer().playback() != Playback::Ready {
                    this.update_timer(TimerCommand::Reset, cx);
                }
            }))
            .on_action(cx.listener(|this, _: &SkipInterval, _, cx| {
                this.update_timer(TimerCommand::Skip, cx)
            }))
            .on_action(
                cx.listener(|this, _: &OpenSettings, window, cx| this.open_settings(window, cx)),
            )
            .child(self.render_header(cx))
            .when_some(self.session.read(cx).storage_notice(), |root, notice| {
                root.child(
                    div()
                        .flex_none()
                        .px_6()
                        .py_2()
                        .bg(theme.group_box)
                        .text_sm()
                        .text_color(theme.warning)
                        .child(notice),
                )
            })
            .child(main)
            .child(self.render_status(cx))
    }
}

fn track_name(path: &Path) -> SharedString {
    path.file_name()
        .unwrap_or(path.as_os_str())
        .to_string_lossy()
        .as_ref()
        .into()
}

fn statistic(label: &'static str, value: String, cx: &App) -> gpui_kit::Div {
    v_flex()
        .flex_1()
        .min_w_0()
        .gap_1()
        .child(
            div()
                .text_sm()
                .text_color(cx.theme().muted_foreground)
                .child(label),
        )
        .child(
            div()
                .text_xl()
                .font_weight(FontWeight::SEMIBOLD)
                .child(value),
        )
}

fn format_duration(seconds: u64) -> String {
    match (seconds / 3600, seconds / 60 % 60, seconds % 60) {
        (0, 0, seconds) => format!("{seconds}s"),
        (0, minutes, 0) => format!("{minutes}m"),
        (0, minutes, seconds) => format!("{minutes}m {seconds}s"),
        (hours, 0, _) => format!("{hours}h"),
        (hours, minutes, _) => format!("{hours}h {minutes}m"),
    }
}
