use std::{
    future::Future,
    path::PathBuf,
    time::{Duration, Instant, SystemTime},
};

use gpui_kit::{AppContext as _, Context, EventEmitter, PathPromptOptions, Task};

use crate::{
    focus_noise::FocusNoise,
    looping_track::LoopingTrack,
    palette,
    timer::{Completion, Phase, Playback, Timer},
    workspace::{Preferences, Workspace},
};

/// The active focus sound; a paused track stays open to preserve its position.
pub(crate) enum SoundPlayback {
    Silent,
    Starting { _task: Task<()> },
    Noise(FocusNoise),
    Track(LoopingTrack),
    Unavailable(&'static str),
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
    sound: SoundPlayback,
    track_selection: Option<Task<()>>,
    sound_notice: Option<&'static str>,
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
            sound: SoundPlayback::Silent,
            track_selection: None,
            sound_notice: None,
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

    pub(crate) fn sound(&self) -> &SoundPlayback {
        &self.sound
    }

    pub(crate) fn is_selecting_track(&self) -> bool {
        self.track_selection.is_some()
    }

    pub(crate) fn sound_notice(&self) -> Option<&'static str> {
        self.sound_notice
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

    pub(crate) fn set_sound_enabled(&mut self, enabled: bool, cx: &mut Context<Self>) {
        self.workspace.audio_mut().set_enabled(enabled);
        self.sync_sound(cx);
        self.persist(cx);
    }

    pub(crate) fn set_volume(&mut self, volume: u8, cx: &mut Context<Self>) {
        self.workspace.audio_mut().set_volume(volume);
        self.sync_sound(cx);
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
        self.sync_sound(cx);
        self.ticker = None;
        if matches!(self.timer.playback(), Playback::Running { .. }) {
            self.ticker = Some(cx.spawn(async move |session, cx| {
                loop {
                    let next_tick = session.update(cx, |this, cx| {
                        let now = Instant::now();
                        this.complete(now, cx);
                        this.sync_sound(cx);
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

    pub(crate) fn select_focus_noise(&mut self, cx: &mut Context<Self>) {
        self.workspace.audio_mut().select_noise();
        self.sound_notice = None;
        self.restart_sound(cx);
    }

    pub(crate) fn choose_track(&mut self, cx: &mut Context<Self>) {
        if self.is_selecting_track() {
            return;
        }
        let prompt = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: Some("Choose audio file".into()),
        });
        self.select_track(
            async move {
                match prompt.await {
                    Ok(Ok(paths)) => Ok(paths.and_then(|paths| paths.into_iter().next())),
                    _ => Err("Couldn’t open the file picker. Try choosing an audio file again."),
                }
            },
            cx,
        );
    }

    pub(crate) fn select_recent_track(&mut self, path: PathBuf, cx: &mut Context<Self>) {
        self.select_track(async { Ok(Some(path)) }, cx);
    }

    fn select_track(
        &mut self,
        selection: impl Future<Output = Result<Option<PathBuf>, &'static str>> + 'static,
        cx: &mut Context<Self>,
    ) {
        if self.is_selecting_track() {
            return;
        }
        self.sound_notice = None;
        self.track_selection = Some(cx.spawn(async move |session, cx| {
            let result = match selection.await {
                Ok(Some(path)) => {
                    cx.background_spawn(
                        async move { LoopingTrack::check(&path).map(|()| Some(path)) },
                    )
                    .await
                }
                other => other,
            };
            let _ = session.update(cx, |this, cx| {
                this.track_selection = None;
                this.sound_notice = match result {
                    Ok(Some(path)) => match this.workspace.audio_mut().select_track(path) {
                        Ok(()) => {
                            this.restart_sound(cx);
                            None
                        }
                        Err(error) => Some(error),
                    },
                    Ok(None) => None,
                    Err(error) => Some(error),
                };
                cx.notify();
            });
        }));
        cx.notify();
    }

    fn restart_sound(&mut self, cx: &mut Context<Self>) {
        self.sound = SoundPlayback::Silent;
        self.sync_sound(cx);
        self.persist(cx);
    }

    fn sync_sound(&mut self, cx: &mut Context<Self>) {
        let audio = self.workspace.audio();
        let phase = self.timer.phase();
        let playback = self.timer.playback();
        if !audio.is_enabled() || phase != Phase::Focus || playback == Playback::Ready {
            self.sound = SoundPlayback::Silent;
            return;
        }
        let volume = audio.volume_during(phase, playback);
        match &self.sound {
            SoundPlayback::Silent if volume.is_some() => {
                let track = audio.selected_track().map(PathBuf::from);
                // Opening a device and decoding the file may block. Do both off the UI thread.
                let worker = cx.background_spawn(async move {
                    if let Some(path) = track {
                        LoopingTrack::open(&path).map(SoundPlayback::Track)
                    } else {
                        FocusNoise::start(0)
                            .map(SoundPlayback::Noise)
                            .map_err(|error| {
                                eprintln!("Couldn't play focus noise: {error}");
                                "No audio output is available. Check your output device."
                            })
                    }
                });
                let task = cx.spawn(async move |session, cx| {
                    let result = worker.await;
                    let _ = session.update(cx, |this, cx| {
                        this.sound = result.unwrap_or_else(SoundPlayback::Unavailable);
                        this.sync_sound(cx);
                        cx.notify();
                    });
                });
                self.sound = SoundPlayback::Starting { _task: task };
            }
            SoundPlayback::Noise(stream) => match volume {
                Some(_) if stream.has_failed() => {
                    self.sound = SoundPlayback::Unavailable(
                        "Audio output was interrupted. Check your output device.",
                    );
                }
                Some(volume) => stream.set_volume(volume),
                None => self.sound = SoundPlayback::Silent,
            },
            SoundPlayback::Track(track) => {
                if let Some(error) = track.failure() {
                    self.sound = SoundPlayback::Unavailable(error);
                } else {
                    track.set_playing(volume);
                }
            }
            SoundPlayback::Unavailable(_) if volume.is_none() => {
                self.sound = SoundPlayback::Silent;
            }
            SoundPlayback::Silent
            | SoundPlayback::Starting { .. }
            | SoundPlayback::Unavailable(_) => {}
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
