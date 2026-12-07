use std::{
    env, fs, io,
    path::{Path, PathBuf},
    time::{SystemTime, UNIX_EPOCH},
};

use url::Url;

use crate::timer::{Phase, Playback, Schedule};

const HEADER: &str = "tomodoro\t1";
const MAX_TASK_NAME: usize = 80;
const MAX_RECENT_TRACKS: usize = 5;

/// User preferences shared by the timer, the settings dialog, and storage.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Preferences {
    schedule: Schedule,
    light_theme: bool,
    timer_sounds: bool,
}

impl Default for Preferences {
    fn default() -> Self {
        Self::new(Schedule::default(), false /* Use the dark theme. */)
    }
}

impl Preferences {
    pub(crate) fn new(schedule: Schedule, light_theme: bool) -> Self {
        Self {
            schedule,
            light_theme,
            timer_sounds: true,
        }
    }

    pub(crate) fn schedule(self) -> Schedule {
        self.schedule
    }

    pub(crate) fn light_theme(self) -> bool {
        self.light_theme
    }

    pub(crate) fn timer_sounds(self) -> bool {
        self.timer_sounds
    }

    pub(crate) fn set_timer_sounds(&mut self, enabled: bool) {
        self.timer_sounds = enabled;
    }
}

/// Persisted focus audio and most-recently selected local files.
#[derive(Debug, PartialEq, Eq)]
pub(crate) struct AudioPreferences {
    enabled: bool,
    volume: u8,
    track_selected: bool,
    recent_tracks: Vec<PathBuf>,
}

impl Default for AudioPreferences {
    fn default() -> Self {
        Self {
            enabled: false,
            volume: 25,
            track_selected: false,
            recent_tracks: Vec::new(),
        }
    }
}

impl AudioPreferences {
    pub(crate) fn is_enabled(&self) -> bool {
        self.enabled
    }

    pub(crate) fn set_enabled(&mut self, enabled: bool) {
        self.enabled = enabled;
    }

    pub(crate) fn volume(&self) -> u8 {
        self.volume
    }

    pub(crate) fn set_volume(&mut self, volume: u8) {
        self.volume = volume.min(100);
    }

    pub(crate) fn selected_track(&self) -> Option<&Path> {
        if self.track_selected {
            self.recent_tracks.first().map(PathBuf::as_path)
        } else {
            None
        }
    }

    pub(crate) fn recent_tracks(&self) -> impl Iterator<Item = &Path> {
        self.recent_tracks.iter().map(PathBuf::as_path)
    }

    pub(crate) fn select_noise(&mut self) {
        self.track_selected = false;
    }

    pub(crate) fn select_track(&mut self, path: PathBuf) -> Result<(), &'static str> {
        // File URLs keep tabs and newlines in filenames out of the TSV structure.
        if Url::from_file_path(&path).is_err() {
            return Err("Choose an audio file with a valid local path.");
        }
        self.recent_tracks.retain(|entry| entry != &path);
        self.recent_tracks.insert(0, path);
        self.recent_tracks.truncate(MAX_RECENT_TRACKS);
        self.track_selected = true;
        Ok(())
    }

    pub(crate) fn volume_during(&self, phase: Phase, playback: Playback) -> Option<u8> {
        (self.enabled
            && self.volume > 0
            && phase == Phase::Focus
            && matches!(playback, Playback::Running { .. }))
        .then_some(self.volume)
    }
}

/// One completed focus session, optionally associated with a named task.
#[derive(Debug, PartialEq, Eq)]
pub(crate) struct Session {
    ended_at: u64,
    seconds: u64,
    task: Option<String>,
}

impl Session {
    pub(crate) fn seconds(&self) -> u64 {
        self.seconds
    }

    pub(crate) fn task(&self) -> Option<&str> {
        self.task.as_deref()
    }
}

/// Offline preferences, task names, and completed focus sessions.
#[derive(Debug, Default, PartialEq, Eq)]
pub(crate) struct Workspace {
    preferences: Preferences,
    audio: AudioPreferences,
    tasks: Vec<String>,
    selected_task: Option<String>,
    sessions: Vec<Session>,
}

impl Workspace {
    pub(crate) fn preferences(&self) -> Preferences {
        self.preferences
    }

    pub(crate) fn set_preferences(&mut self, preferences: Preferences) {
        self.preferences = preferences;
    }

    pub(crate) fn audio(&self) -> &AudioPreferences {
        &self.audio
    }

    pub(crate) fn audio_mut(&mut self) -> &mut AudioPreferences {
        &mut self.audio
    }

    pub(crate) fn tasks(&self) -> impl Iterator<Item = &str> {
        self.tasks.iter().map(String::as_str)
    }

    pub(crate) fn selected_task(&self) -> Option<&str> {
        self.selected_task.as_deref()
    }

    pub(crate) fn set_selected_task(&mut self, task: Option<&str>) {
        self.selected_task = task
            .filter(|task| self.tasks().any(|name| name == *task))
            .map(str::to_owned);
    }

    pub(crate) fn add_task(&mut self, name: &str) -> Result<(), &'static str> {
        let name = name.trim();
        if name.is_empty() {
            return Err("Enter a task name.");
        }
        if name.chars().count() > MAX_TASK_NAME || name.chars().any(char::is_control) {
            return Err("Use up to 80 characters without line breaks or tabs.");
        }
        if self
            .tasks()
            .any(|existing| existing.eq_ignore_ascii_case(name))
        {
            return Err("A task with that name already exists.");
        }
        self.tasks.push(name.to_owned());
        Ok(())
    }

    pub(crate) fn record_focus(&mut self, seconds: u64, now: SystemTime) {
        self.sessions.push(Session {
            ended_at: unix_seconds(now),
            seconds,
            task: self.selected_task.clone(),
        });
    }

    pub(crate) fn sessions_since(
        &self,
        elapsed_days: Option<u64>,
        now: SystemTime,
    ) -> impl Iterator<Item = &Session> {
        let cutoff = elapsed_days.map(|days| unix_seconds(now).saturating_sub(days * 24 * 60 * 60));
        self.sessions
            .iter()
            .filter(move |session| cutoff.is_none_or(|cutoff| session.ended_at >= cutoff))
    }

    pub(crate) fn load(path: &Path) -> io::Result<Self> {
        match fs::read_to_string(path) {
            Ok(text) => Self::decode(&text).ok_or_else(|| {
                io::Error::new(io::ErrorKind::InvalidData, "Unrecognized Tomodoro data")
            }),
            Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(Self::default()),
            Err(error) => Err(error),
        }
    }

    pub(crate) fn save(&self, path: &Path) -> io::Result<()> {
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent)?;
        }
        let temporary = path.with_extension(format!("{}.tmp", std::process::id()));
        fs::write(&temporary, self.encode())?;
        fs::rename(temporary, path)
    }

    fn encode(&self) -> String {
        use std::fmt::Write as _;

        let preferences = self.preferences;
        let schedule = preferences.schedule();
        let mut text = format!(
            "{HEADER}\n{}\t{}\t{}\t{}\t{}\t{}\t{}\n",
            schedule.minutes(Phase::Focus),
            schedule.minutes(Phase::ShortBreak),
            schedule.minutes(Phase::LongBreak),
            schedule.rounds(),
            schedule.autostart(Phase::Focus),
            schedule.autostart(Phase::ShortBreak),
            preferences.light_theme(),
        );
        if !preferences.timer_sounds() {
            text.push_str("timer-sounds\tfalse\n");
        }
        let defaults = AudioPreferences::default();
        if self.audio.enabled != defaults.enabled || self.audio.volume != defaults.volume {
            let _ = writeln!(text, "noise\t{}\t{}", self.audio.enabled, self.audio.volume);
        }
        for url in self
            .audio
            .recent_tracks()
            .filter_map(|path| Url::from_file_path(path).ok())
        {
            let _ = writeln!(text, "sound-track\t{url}");
        }
        if self.audio.selected_track().is_some() {
            text.push_str("sound-source\tfile\n");
        }
        for task in self.tasks() {
            let _ = writeln!(text, "task\t{task}");
        }
        if let Some(task) = self.selected_task() {
            let _ = writeln!(text, "selected\t{task}");
        }
        for session in &self.sessions {
            let _ = writeln!(
                text,
                "focus\t{}\t{}\t{}",
                session.ended_at,
                session.seconds,
                session.task().unwrap_or("")
            );
        }
        text
    }

    fn decode(text: &str) -> Option<Self> {
        let mut lines = text.lines();
        if lines.next()? != HEADER {
            return None;
        }
        let mut settings = lines.next()?.split('\t');
        let schedule = Schedule::new(
            [
                settings.next()?.parse().ok()?,
                settings.next()?.parse().ok()?,
                settings.next()?.parse().ok()?,
            ],
            settings.next()?.parse().ok()?,
            settings.next()?.parse().ok()?,
            settings.next()?.parse().ok()?,
        )?;
        let preferences = Preferences::new(schedule, settings.next()?.parse().ok()?);
        if settings.next().is_some() {
            return None;
        }
        let mut workspace = Self {
            preferences,
            ..Self::default()
        };
        for line in lines {
            let (kind, fields) = line.split_once('\t')?;
            match kind {
                "timer-sounds" => workspace.preferences.set_timer_sounds(fields.parse().ok()?),
                "noise" => {
                    let (enabled, volume) = fields.split_once('\t')?;
                    let volume = volume.parse().ok().filter(|&value| value <= 100)?;
                    workspace.audio.set_enabled(enabled.parse().ok()?);
                    workspace.audio.set_volume(volume);
                }
                "sound-track" => {
                    let path = Url::parse(fields).ok()?.to_file_path().ok()?;
                    let tracks = &mut workspace.audio.recent_tracks;
                    if tracks.len() < MAX_RECENT_TRACKS && !tracks.contains(&path) {
                        tracks.push(path);
                    }
                }
                "sound-source" if fields == "file" => workspace.audio.track_selected = true,
                "task" => workspace.add_task(fields).ok()?,
                "selected" => {
                    workspace.set_selected_task(Some(fields));
                    workspace.selected_task()?;
                }
                "focus" => {
                    let (ended_at, rest) = fields.split_once('\t')?;
                    let (seconds, task) = rest.split_once('\t')?;
                    let seconds = seconds.parse().ok()?;
                    if !(1..=u64::from(Schedule::MAX_MINUTES) * 60).contains(&seconds)
                        || (!task.is_empty() && !workspace.tasks().any(|name| name == task))
                    {
                        return None;
                    }
                    workspace.sessions.push(Session {
                        ended_at: ended_at.parse().ok()?,
                        seconds,
                        task: (!task.is_empty()).then(|| task.to_owned()),
                    });
                }
                _ => return None,
            }
        }
        if workspace.audio.track_selected && workspace.audio.recent_tracks.is_empty() {
            return None;
        }
        Some(workspace)
    }
}

fn unix_seconds(now: SystemTime) -> u64 {
    now.duration_since(UNIX_EPOCH).unwrap_or_default().as_secs()
}

/// The data path is resolved without relying on the source checkout.
pub(crate) fn workspace_path() -> Option<PathBuf> {
    let home = || {
        env::var_os("HOME")
            .filter(|path| !path.is_empty())
            .map(PathBuf::from)
    };
    let base = if cfg!(target_os = "windows") {
        env::var_os("LOCALAPPDATA")
            .filter(|path| !path.is_empty())
            .map(PathBuf::from)
    } else if cfg!(target_os = "macos") {
        home().map(|path| path.join("Library/Application Support"))
    } else {
        env::var_os("XDG_DATA_HOME")
            .map(PathBuf::from)
            .filter(|path| path.is_absolute())
            .or_else(|| home().map(|path| path.join(".local/share")))
    }?;
    Some(base.join("tomodoro").join("workspace.tsv"))
}

#[cfg(test)]
mod tests {
    use super::{Preferences, Workspace};
    use crate::timer::{Phase, Playback, Schedule};
    use std::time::{Duration, UNIX_EPOCH};

    #[test]
    fn round_trips_settings_tasks_and_focus_history() {
        let schedule = Schedule::new([35, 7, 18], 3, false, true).expect("Valid schedule");
        let mut workspace = Workspace::default();
        workspace.set_preferences(Preferences::new(schedule, true));
        workspace
            .add_task("  Draft résumé  ")
            .expect("Valid task name");
        workspace.set_selected_task(Some("Draft résumé"));
        workspace.record_focus(35 * 60, UNIX_EPOCH);
        workspace.set_selected_task(None);
        workspace.record_focus(35 * 60, UNIX_EPOCH + Duration::from_secs(1));
        assert_eq!(Workspace::decode(&workspace.encode()), Some(workspace));
    }

    #[test]
    fn enables_timer_sounds_for_old_workspaces_and_saves_mute() {
        let old_workspace = "tomodoro\t1\n25\t5\t15\t4\tfalse\tfalse\tfalse\n";
        let mut workspace = Workspace::decode(old_workspace).expect("v1 data is still supported");
        assert!(
            workspace.preferences().timer_sounds(),
            "Chimes default to on"
        );
        workspace.preferences.set_timer_sounds(false);
        assert_eq!(Workspace::decode(&workspace.encode()), Some(workspace));
    }

    #[test]
    fn reads_old_workspaces_and_persists_focus_noise_preferences() {
        let old_workspace = "tomodoro\t1\n25\t5\t15\t4\tfalse\tfalse\tfalse\ntask\tRead\n";
        let mut workspace = Workspace::decode(old_workspace).expect("v1 data is still supported");
        assert_eq!(workspace.audio(), &super::AudioPreferences::default());
        workspace.audio_mut().set_enabled(true);
        workspace.audio_mut().set_volume(11);
        assert_eq!(Workspace::decode(&workspace.encode()), Some(workspace));
    }

    #[test]
    fn remembers_five_unique_recent_sounds_and_restores_the_selected_track() {
        let mut workspace = Workspace::default();
        let tracks: Vec<_> = (0..6)
            .map(|index| std::env::temp_dir().join(format!("rain #{index} %.wav")))
            .collect();
        for path in &tracks {
            workspace
                .audio_mut()
                .select_track(path.to_path_buf())
                .expect("Temporary directory gives an absolute local path");
        }
        workspace
            .audio_mut()
            .select_track(tracks[3].to_path_buf())
            .expect("A recent track can be selected again");
        let audio = workspace.audio();
        assert_eq!(audio.selected_track(), Some(tracks[3].as_path()));
        assert_eq!(
            audio.recent_tracks().collect::<Vec<_>>(),
            [3, 5, 4, 2, 1].map(|index| tracks[index].as_path())
        );
        assert_eq!(
            Workspace::decode(&workspace.encode()).as_ref(),
            Some(&workspace)
        );

        workspace.audio_mut().select_noise();
        assert_eq!(workspace.audio().selected_track(), None);
        assert_eq!(workspace.audio().recent_tracks().count(), 5);
        assert_eq!(Workspace::decode(&workspace.encode()), Some(workspace));
    }

    #[cfg(unix)]
    #[test]
    fn preserves_paths_that_cannot_be_written_verbatim_to_the_workspace() {
        use std::{ffi::OsStr, os::unix::ffi::OsStrExt as _};

        let mut workspace = Workspace::default();
        let file_name = OsStr::from_bytes(b"night\tnoise\n\xff.ogg");
        workspace
            .audio_mut()
            .select_track(std::env::temp_dir().join(file_name))
            .expect("File URLs can encode arbitrary POSIX filenames");
        assert_eq!(Workspace::decode(&workspace.encode()), Some(workspace));
    }

    #[test]
    fn only_a_running_unmuted_focus_session_plays_audio() {
        use std::time::{Duration, Instant};

        let mut audio = super::AudioPreferences::default();
        let running = Playback::Running {
            deadline: Instant::now() + Duration::from_secs(60),
        };
        assert_eq!(audio.volume_during(Phase::Focus, running), None);
        audio.set_enabled(true);
        assert_eq!(audio.volume_during(Phase::Focus, running), Some(25));
        assert_eq!(audio.volume_during(Phase::ShortBreak, running), None);
        assert_eq!(audio.volume_during(Phase::LongBreak, running), None);
        assert_eq!(audio.volume_during(Phase::Focus, Playback::Ready), None);
        let paused = Playback::Paused {
            remaining: Duration::from_secs(30),
        };
        assert_eq!(audio.volume_during(Phase::Focus, paused), None);
        audio.set_volume(0);
        assert_eq!(audio.volume_during(Phase::Focus, running), None);
    }

    #[test]
    fn rejects_invalid_task_names_and_unknown_data_versions() {
        let mut workspace = Workspace::default();
        assert!(workspace.add_task(" ").is_err());
        assert!(workspace.add_task("a\tb").is_err());
        assert!(workspace.add_task(&"a".repeat(81)).is_err());
        assert!(workspace.add_task("Draft").is_ok());
        assert!(workspace.add_task("draft").is_err());
        assert!(Workspace::decode("tomodoro\t999").is_none());
    }

    #[test]
    fn filters_statistics_by_completion_time() {
        let mut workspace = Workspace::default();
        let now = UNIX_EPOCH + Duration::from_secs(8 * 24 * 60 * 60);
        workspace.record_focus(60, UNIX_EPOCH);
        workspace.record_focus(120, now - Duration::from_secs(60));
        assert_eq!(
            workspace
                .sessions_since(Some(7), now)
                .map(|s| s.seconds())
                .sum::<u64>(),
            120
        );
        assert_eq!(workspace.sessions_since(None, now).count(), 2);
    }
}
