use std::{
    collections::BTreeMap,
    path::PathBuf,
    time::{Duration, Instant, SystemTime},
};

use gpui_kit::component::{
    ActiveTheme as _, Disableable as _, Icon, IconName, IndexPath, Sizable as _, WindowExt as _,
    button::{Button, ButtonVariants as _},
    h_flex,
    notification::Notification,
    progress::{Progress, ProgressCircle},
    scroll::ScrollableElement as _,
    select::{SearchableVec, Select, SelectEvent, SelectItem, SelectState},
    slider::{Slider, SliderEvent, SliderState},
    switch::Switch,
    tab::{Tab, TabBar},
    v_flex,
};
use gpui_kit::{
    App, AppContext as _, AsyncWindowContext, Context, ElementId, Entity, FocusHandle, FontWeight,
    InteractiveElement as _, IntoElement, KeyBinding, ParentElement as _, Render, SharedString,
    Styled as _, Subscription, Task, Window, actions, div, prelude::FluentBuilder as _, relative,
    rems,
};

use crate::{
    palette, preferences_dialog, task_dialog,
    timer::{Phase, Playback, Timer},
    white_noise::WhiteNoise,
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

enum NoisePlayback {
    Silent,
    Starting { _task: Task<()> },
    Playing(WhiteNoise),
    Unavailable,
}

/// The single-window workspace and owner of the timer task.
pub(crate) struct TimerView {
    timer: Timer,
    workspace: Workspace,
    path: Option<PathBuf>,
    storage_notice: Option<&'static str>,
    page: Page,
    volume_slider: Entity<SliderState>,
    noise: NoisePlayback,
    task_picker: Entity<SelectState<SearchableVec<TaskChoice>>>,
    period_picker: Entity<SelectState<SearchableVec<Period>>>,
    primary_focus: FocusHandle,
    ticker: Option<Task<()>>,
    _subscriptions: [Subscription; 3],
}

impl TimerView {
    pub(crate) fn new(
        workspace: Workspace,
        path: Option<PathBuf>,
        storage_notice: Option<&'static str>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let timer = Timer::new(workspace.preferences().schedule());
        let task_picker = cx.new(|cx| {
            let mut select = SelectState::new(Self::task_choices(&workspace), None, window, cx);
            let selected_task = workspace.selected_task().map(SharedString::from);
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
        let task_subscription = cx.subscribe_in(&task_picker, window, |this, _, event, _, cx| {
            let SelectEvent::Confirm(Some(task)) = event else {
                return;
            };
            if this.can_choose_task() {
                this.workspace.set_selected_task(task.as_deref());
                this.persist();
                cx.notify();
            }
        });
        let period_subscription = cx.subscribe(
            &period_picker,
            |_, _, _: &SelectEvent<SearchableVec<Period>>, cx| cx.notify(),
        );
        let volume_slider = cx.new(|_| {
            SliderState::new()
                .min(0.)
                .max(100.)
                .step(1.)
                .default_value(f32::from(workspace.audio().volume()))
        });
        let volume_subscription = cx.subscribe(&volume_slider, |this, _, event, cx| match event {
            SliderEvent::Change(value) => {
                this.workspace
                    .audio_mut()
                    .set_volume(value.start().round() as u8);
                this.sync_noise(cx);
                cx.notify();
            }
            SliderEvent::Release(_) => {
                this.persist();
                cx.notify();
            }
        });
        let primary_focus = cx.focus_handle().tab_stop(true);
        primary_focus.focus(window, cx);
        Self {
            timer,
            workspace,
            path,
            storage_notice,
            task_picker,
            period_picker,
            primary_focus,
            page: Page::Timer,
            volume_slider,
            noise: NoisePlayback::Silent,
            ticker: None,
            _subscriptions: [task_subscription, period_subscription, volume_subscription],
        }
    }

    fn task_choices(workspace: &Workspace) -> SearchableVec<TaskChoice> {
        let choices = std::iter::once(TaskChoice(None))
            .chain(workspace.tasks().map(|name| TaskChoice(Some(name.into()))))
            .collect::<Vec<_>>();
        SearchableVec::new(choices)
    }

    fn can_choose_task(&self) -> bool {
        self.timer.phase() != Phase::Focus || self.timer.playback() == Playback::Ready
    }

    pub(crate) fn add_task(
        &mut self,
        name: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Result<(), &'static str> {
        self.workspace.add_task(name)?;
        if self.can_choose_task() {
            self.workspace.set_selected_task(Some(name.trim()));
        }
        let task = self.workspace.selected_task().map(SharedString::from);
        self.task_picker.update(cx, |picker, cx| {
            picker.set_items(Self::task_choices(&self.workspace), window, cx);
            picker.set_selected_value(&task, window, cx);
        });
        self.persist();
        cx.notify();
        Ok(())
    }

    pub(crate) fn set_preferences(&mut self, preferences: Preferences, cx: &mut Context<Self>) {
        let changed_theme = self.workspace.preferences().light_theme() != preferences.light_theme();
        self.workspace.set_preferences(preferences);
        self.timer.set_schedule(preferences.schedule());
        if changed_theme {
            palette::apply(preferences.light_theme(), cx);
        }
        self.persist();
        cx.notify();
    }

    fn persist(&mut self) {
        if let Some(path) = &self.path {
            self.storage_notice = match self.workspace.save(path) {
                Ok(()) => None,
                Err(error) => {
                    eprintln!("Couldn't save {}: {error}", path.display());
                    Some("Couldn’t save changes. Check that the data folder is writable.")
                }
            };
        }
    }

    fn update_timer(&mut self, command: TimerCommand, window: &mut Window, cx: &mut Context<Self>) {
        let now = Instant::now();
        let completed = self.complete(now, window, cx);
        match command {
            TimerCommand::Toggle if !completed => self.timer.toggle(now),
            TimerCommand::Toggle => {}
            TimerCommand::Reset => self.timer.reset(),
            TimerCommand::Skip => self.timer.skip(),
            TimerCommand::Select(phase) => self.timer.select(phase),
        }
        self.sync_noise(cx);
        self.ticker = None;
        if matches!(self.timer.playback(), Playback::Running { .. }) {
            self.ticker = Some(cx.spawn_in(
                window,
                async move |view, cx: &mut AsyncWindowContext| {
                    loop {
                        let next_tick = view.update_in(cx, |this, window, cx| {
                            let now = Instant::now();
                            this.complete(now, window, cx);
                            this.sync_noise(cx);
                            cx.notify();
                            if let Playback::Running { .. } = this.timer.playback() {
                                let remaining = this.timer.remaining(now);
                                let fractional =
                                    Duration::from_nanos(u64::from(remaining.subsec_nanos()));
                                Some(if fractional.is_zero() {
                                    Duration::from_secs(1)
                                } else {
                                    fractional
                                })
                            } else {
                                None
                            }
                        });
                        let Ok(Some(wait)) = next_tick else { break };
                        cx.background_executor().timer(wait).await;
                    }
                },
            ));
        }
        cx.notify();
    }

    fn noise_volume(&self) -> Option<u8> {
        self.workspace
            .audio()
            .volume_during(self.timer.phase(), self.timer.playback())
    }

    fn sync_noise(&mut self, cx: &mut Context<Self>) {
        let Some(volume) = self.noise_volume() else {
            self.noise = NoisePlayback::Silent;
            return;
        };
        match &self.noise {
            NoisePlayback::Silent => {
                // Opening a device can block. Owning the task lets a pause or skip cancel it.
                let stream = cx.background_spawn(async move { WhiteNoise::start(volume) });
                let task = cx.spawn(async move |view, cx| {
                    let result = stream.await;
                    let _ = view.update(cx, |this, cx| {
                        this.noise = match result {
                            Ok(stream) => match this.noise_volume() {
                                Some(volume) => {
                                    stream.set_volume(volume);
                                    NoisePlayback::Playing(stream)
                                }
                                None => NoisePlayback::Silent,
                            },
                            Err(error) => {
                                eprintln!("Couldn't play white noise: {error}");
                                NoisePlayback::Unavailable
                            }
                        };
                        cx.notify();
                    });
                });
                self.noise = NoisePlayback::Starting { _task: task };
            }
            NoisePlayback::Playing(stream) if stream.has_failed() => {
                self.noise = NoisePlayback::Unavailable;
            }
            NoisePlayback::Playing(stream) => stream.set_volume(volume),
            NoisePlayback::Starting { .. } | NoisePlayback::Unavailable => {}
        }
    }

    fn complete(&mut self, now: Instant, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let Some(completion) = self.timer.complete(now) else {
            return false;
        };
        let title = if completion.phase() == Phase::Focus {
            self.workspace
                .record_focus(completion.duration().as_secs(), SystemTime::now());
            self.persist();
            "Focus session complete"
        } else {
            "Break complete"
        };
        let message = if matches!(self.timer.playback(), Playback::Running { .. }) {
            format!("{} started.", self.timer.phase().label())
        } else {
            format!("{} is ready when you are.", self.timer.phase().label())
        };
        window.push_notification(Notification::new().title(title).message(message), cx);
        true
    }

    fn open_settings(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !window.has_active_dialog(cx) {
            preferences_dialog::open(
                self.workspace.preferences(),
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
        let phase = self.timer.phase();
        let playback = self.timer.playback();
        let (state_label, action_label, action_icon) = match playback {
            Playback::Ready => ("Ready", "Start", IconName::Play),
            Playback::Running { .. } => ("Running", "Pause", IconName::Pause),
            Playback::Paused { .. } => ("Paused", "Resume", IconName::Play),
        };
        let now = Instant::now();
        let clock = self.clock(now);
        let phase_color = palette::phase_color(phase, cx);
        let can_choose_task = self.can_choose_task();
        let has_tasks = self.workspace.tasks().next().is_some();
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
                            .on_click(cx.listener(|this, ix, window, cx| {
                                if let Some(&phase) = Phase::ALL.get(*ix) {
                                    this.update_timer(TimerCommand::Select(phase), window, cx);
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
                            .value(self.timer.remaining_fraction(now) * 100.)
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
                                    .on_click(cx.listener(|this, _, window, cx| {
                                        this.update_timer(TimerCommand::Reset, window, cx)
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
                                    .on_click(cx.listener(|this, _, window, cx| {
                                        this.update_timer(TimerCommand::Toggle, window, cx)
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
                                    .on_click(cx.listener(|this, _, window, cx| {
                                        this.update_timer(TimerCommand::Skip, window, cx)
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
                            .child(self.render_noise(cx)),
                    ),
            )
    }

    fn render_noise(&self, cx: &Context<Self>) -> impl IntoElement {
        let theme = cx.theme();
        let audio = self.workspace.audio();
        let status = match self.noise {
            NoisePlayback::Starting { .. } => "Opening audio output…",
            NoisePlayback::Playing(_) => "Playing during focus.",
            NoisePlayback::Unavailable => {
                "Audio unavailable. Check your output device and resume to retry."
            }
            NoisePlayback::Silent if audio.is_enabled() && audio.volume() == 0 => "Muted.",
            NoisePlayback::Silent => "Plays only while a focus session is running.",
        };
        v_flex()
            .mt_2()
            .gap_1()
            .pt_3()
            .border_t_1()
            .border_color(theme.border)
            .child(
                h_flex()
                    .gap_4()
                    .child(
                        Switch::new("white-noise")
                            .label("White noise")
                            .checked(audio.is_enabled())
                            .on_change(cx.listener(|this, enabled, _, cx| {
                                this.workspace.audio_mut().set_enabled(*enabled);
                                this.sync_noise(cx);
                                this.persist();
                                cx.notify();
                            })),
                    )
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
                                    .accessibility_label("White noise volume")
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
                    .text_sm()
                    .text_color(theme.muted_foreground)
                    .child(status),
            )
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
        for session in self
            .workspace
            .sessions_since(period.days(), SystemTime::now())
        {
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

    fn clock(&self, now: Instant) -> String {
        let seconds = self.timer.remaining(now).as_nanos().div_ceil(1_000_000_000) as u64;
        format!("{:02}:{:02}", seconds / 60, seconds % 60)
    }

    fn render_status(&self, cx: &Context<Self>) -> impl IntoElement {
        let theme = cx.theme();
        let round = self.timer.round();
        let rounds = self.workspace.preferences().schedule().rounds();
        let phase = self.timer.phase();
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
                format!("Next: {}", self.timer.next_phase().label())
            } else {
                format!("{} · {}", phase.label(), self.clock(Instant::now()))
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
            .on_action(cx.listener(|this, _: &ToggleCountdown, window, cx| {
                this.update_timer(TimerCommand::Toggle, window, cx);
            }))
            .on_action(cx.listener(|this, _: &ResetInterval, window, cx| {
                if this.timer.playback() != Playback::Ready {
                    this.update_timer(TimerCommand::Reset, window, cx);
                }
            }))
            .on_action(cx.listener(|this, _: &SkipInterval, window, cx| {
                this.update_timer(TimerCommand::Skip, window, cx)
            }))
            .on_action(
                cx.listener(|this, _: &OpenSettings, window, cx| this.open_settings(window, cx)),
            )
            .child(self.render_header(cx))
            .when_some(self.storage_notice, |root, notice| {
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

enum TimerCommand {
    Toggle,
    Reset,
    Skip,
    Select(Phase),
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
