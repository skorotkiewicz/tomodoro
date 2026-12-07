use std::{
    env, fs, io,
    path::{Path, PathBuf},
    time::{SystemTime, UNIX_EPOCH},
};

use crate::timer::{Phase, Schedule};

const HEADER: &str = "tomodoro\t1";
const MAX_TASK_NAME: usize = 80;

/// User preferences shared by the timer, the settings dialog, and storage.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct Preferences {
    schedule: Schedule,
    light_theme: bool,
}

impl Preferences {
    pub(crate) fn new(schedule: Schedule, light_theme: bool) -> Self {
        Self {
            schedule,
            light_theme,
        }
    }

    pub(crate) fn schedule(self) -> Schedule {
        self.schedule
    }

    pub(crate) fn light_theme(self) -> bool {
        self.light_theme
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
                "task" => workspace.add_task(fields).ok()?,
                "selected" => {
                    workspace.set_selected_task(Some(fields));
                    if workspace.selected_task().is_none() {
                        return None;
                    }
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
    use crate::timer::Schedule;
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
