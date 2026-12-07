use std::{
    path::PathBuf,
    time::{Duration, Instant, SystemTime},
};

use gpui_kit::{AppContext as _, Context, EventEmitter, Task};

use crate::{
    palette,
    timer::{Completion, Phase, Playback, Timer},
    white_noise::WhiteNoise,
    workspace::{Preferences, Workspace},
};

/// The active white-noise output, if any.
pub(crate) enum NoisePlayback {
    Silent,
    Starting { _task: Task<()> },
    Playing(WhiteNoise),
    Unavailable,
}

/// A user command for the active interval.
pub(crate) enum TimerCommand {
    Toggle,
    Reset,
    Skip,
    Select(Phase),
}

/// Owns the live countdown, audio, and workspace even without an open window.
pub(crate) struct TimerSession {
    timer: Timer,
    workspace: Workspace,
    path: Option<PathBuf>,
    storage_notice: Option<&'static str>,
    noise: NoisePlayback,
    ticker: Option<Task<()>>,
}

impl EventEmitter<Completion> for TimerSession {}

impl TimerSession {
    pub(crate) fn new(
        workspace: Workspace,
        path: Option<PathBuf>,
        storage_notice: Option<&'static str>,
    ) -> Self {
        Self {
            timer: Timer::new(workspace.preferences().schedule()),
            workspace,
            path,
            storage_notice,
            noise: NoisePlayback::Silent,
            ticker: None,
        }
    }

    pub(crate) fn timer(&self) -> &Timer {
        &self.timer
    }

    pub(crate) fn workspace(&self) -> &Workspace {
        &self.workspace
    }

    pub(crate) fn storage_notice(&self) -> Option<&'static str> {
        self.storage_notice
    }

    pub(crate) fn noise(&self) -> &NoisePlayback {
        &self.noise
    }

    pub(crate) fn can_choose_task(&self) -> bool {
        self.timer.phase() != Phase::Focus || self.timer.playback() == Playback::Ready
    }

    pub(crate) fn choose_task(&mut self, task: Option<&str>, cx: &mut Context<Self>) {
        if self.can_choose_task() {
            self.workspace.set_selected_task(task);
            self.persist(cx);
        }
    }

    pub(crate) fn add_task(
        &mut self,
        name: &str,
        cx: &mut Context<Self>,
    ) -> Result<(), &'static str> {
        self.workspace.add_task(name)?;
        if self.can_choose_task() {
            self.workspace.set_selected_task(Some(name.trim()));
        }
        self.persist(cx);
        Ok(())
    }

    pub(crate) fn set_noise_enabled(&mut self, enabled: bool, cx: &mut Context<Self>) {
        self.workspace.audio_mut().set_enabled(enabled);
        self.sync_noise(cx);
        self.persist(cx);
    }

    pub(crate) fn set_volume(&mut self, volume: u8, cx: &mut Context<Self>) {
        self.workspace.audio_mut().set_volume(volume);
        self.sync_noise(cx);
        cx.notify();
    }

    pub(crate) fn set_preferences(&mut self, preferences: Preferences, cx: &mut Context<Self>) {
        let changed_theme = self.workspace.preferences().light_theme() != preferences.light_theme();
        self.workspace.set_preferences(preferences);
        self.timer.set_schedule(preferences.schedule());
        if changed_theme {
            palette::apply(preferences.light_theme(), cx);
        }
        self.persist(cx);
    }

    pub(crate) fn persist(&mut self, cx: &mut Context<Self>) {
        if let Some(path) = &self.path {
            self.storage_notice = match self.workspace.save(path) {
                Ok(()) => None,
                Err(error) => {
                    eprintln!("Couldn't save {}: {error}", path.display());
                    Some("Couldn’t save changes. Check that the data folder is writable.")
                }
            };
        }
        cx.notify();
    }

    pub(crate) fn update_timer(&mut self, command: TimerCommand, cx: &mut Context<Self>) {
        let now = Instant::now();
        let completed = self.complete(now, cx);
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
            self.ticker = Some(cx.spawn(async move |session, cx| {
                loop {
                    let next_tick = session.update(cx, |this, cx| {
                        let now = Instant::now();
                        this.complete(now, cx);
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
            }));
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

    fn complete(&mut self, now: Instant, cx: &mut Context<Self>) -> bool {
        let Some(completion) = self.timer.complete(now) else {
            return false;
        };
        if completion.phase() == Phase::Focus {
            self.workspace
                .record_focus(completion.duration().as_secs(), SystemTime::now());
            self.persist(cx);
        }
        cx.emit(completion);
        true
    }
}
