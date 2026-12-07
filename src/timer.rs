use std::time::{Duration, Instant};

/// The three intervals in a Pomodoro cycle.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum Phase {
    #[default]
    Focus,
    ShortBreak,
    LongBreak,
}

impl Phase {
    pub(crate) const ALL: [Self; 3] = [Self::Focus, Self::ShortBreak, Self::LongBreak];

    pub(crate) fn label(self) -> &'static str {
        match self {
            Self::Focus => "Focus",
            Self::ShortBreak => "Short break",
            Self::LongBreak => "Long break",
        }
    }
}

/// Durations and automatic transition preferences for a Pomodoro cycle.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Schedule {
    minutes: [u16; 3],
    rounds: u8,
    auto_focus: bool,
    auto_break: bool,
}

impl Schedule {
    pub(crate) const MAX_MINUTES: u16 = 180;
    pub(crate) const MAX_ROUNDS: u8 = 18;

    pub(crate) fn new(
        minutes: [u16; 3],
        rounds: u8,
        auto_focus: bool,
        auto_break: bool,
    ) -> Option<Self> {
        (minutes
            .iter()
            .all(|value| (1..=Self::MAX_MINUTES).contains(value))
            && (1..=Self::MAX_ROUNDS).contains(&rounds))
        .then_some(Self {
            minutes,
            rounds,
            auto_focus,
            auto_break,
        })
    }

    pub(crate) fn minutes(self, phase: Phase) -> u16 {
        let ix = match phase {
            Phase::Focus => 0,
            Phase::ShortBreak => 1,
            Phase::LongBreak => 2,
        };
        self.minutes[ix]
    }

    pub(crate) fn rounds(self) -> u8 {
        self.rounds
    }

    pub(crate) fn autostart(self, phase: Phase) -> bool {
        match phase {
            Phase::Focus => self.auto_focus,
            Phase::ShortBreak | Phase::LongBreak => self.auto_break,
        }
    }

    fn duration(self, phase: Phase) -> Duration {
        Duration::from_secs(u64::from(self.minutes(phase)) * 60)
    }
}

impl Default for Schedule {
    fn default() -> Self {
        Self {
            minutes: [25, 5, 15],
            rounds: 4,
            auto_focus: true,
            auto_break: true,
        }
    }
}

/// Current playback state, including the clock data needed to resume.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Playback {
    Ready,
    Running { deadline: Instant },
    Paused { remaining: Duration },
}

/// The interval that ended naturally rather than being skipped.
#[derive(Debug, PartialEq, Eq)]
pub(crate) struct Completion {
    phase: Phase,
    duration: Duration,
}

impl Completion {
    pub(crate) fn phase(&self) -> Phase {
        self.phase
    }

    pub(crate) fn duration(&self) -> Duration {
        self.duration
    }
}

/// A monotonic countdown and its position in a Pomodoro cycle.
pub(crate) struct Timer {
    schedule: Schedule,
    phase: Phase,
    round: u8,
    duration: Duration,
    playback: Playback,
}

impl Timer {
    pub(crate) fn new(schedule: Schedule) -> Self {
        Self {
            schedule,
            phase: Phase::Focus,
            round: 1,
            duration: schedule.duration(Phase::Focus),
            playback: Playback::Ready,
        }
    }

    pub(crate) fn phase(&self) -> Phase {
        self.phase
    }

    pub(crate) fn round(&self) -> u8 {
        self.round
    }

    pub(crate) fn playback(&self) -> Playback {
        self.playback
    }

    pub(crate) fn remaining(&self, now: Instant) -> Duration {
        match self.playback {
            Playback::Ready => self.duration,
            Playback::Running { deadline } => deadline.saturating_duration_since(now),
            Playback::Paused { remaining } => remaining,
        }
    }

    pub(crate) fn remaining_fraction(&self, now: Instant) -> f32 {
        self.remaining(now).as_secs_f32() / self.duration.as_secs_f32()
    }

    pub(crate) fn set_schedule(&mut self, schedule: Schedule) {
        self.schedule = schedule;
        self.round = self.round.min(schedule.rounds());
        if self.playback == Playback::Ready {
            self.reset();
        }
    }

    pub(crate) fn toggle(&mut self, now: Instant) {
        let remaining = self.remaining(now);
        self.playback = match self.playback {
            Playback::Running { .. } => Playback::Paused { remaining },
            Playback::Ready | Playback::Paused { .. } => Playback::Running {
                deadline: now + remaining,
            },
        };
    }

    pub(crate) fn reset(&mut self) {
        self.duration = self.schedule.duration(self.phase);
        self.playback = Playback::Ready;
    }

    pub(crate) fn select(&mut self, phase: Phase) {
        if phase != self.phase {
            self.phase = phase;
            self.reset();
        }
    }

    pub(crate) fn next_phase(&self) -> Phase {
        match self.phase {
            Phase::Focus if self.round == self.schedule.rounds() => Phase::LongBreak,
            Phase::Focus => Phase::ShortBreak,
            Phase::ShortBreak | Phase::LongBreak => Phase::Focus,
        }
    }

    pub(crate) fn skip(&mut self) {
        let next = self.next_phase();
        match self.phase {
            Phase::Focus => {}
            Phase::ShortBreak => self.round = (self.round + 1).min(self.schedule.rounds()),
            Phase::LongBreak => self.round = 1,
        }
        self.select(next);
    }

    pub(crate) fn complete(&mut self, now: Instant) -> Option<Completion> {
        if !matches!(self.playback, Playback::Running { deadline } if now >= deadline) {
            return None;
        }
        let completion = Completion {
            phase: self.phase,
            duration: self.duration,
        };
        self.skip();
        if self.schedule.autostart(self.phase) {
            self.toggle(now);
        }
        Some(completion)
    }
}

#[cfg(test)]
mod tests {
    use super::{Phase, Playback, Schedule, Timer};
    use std::time::{Duration, Instant};

    #[test]
    fn pauses_and_resumes_without_counting_paused_time() {
        let start = Instant::now();
        let mut timer = Timer::new(Schedule::default());
        timer.toggle(start);
        let elapsed = Duration::from_millis(32_500);
        timer.toggle(start + elapsed);
        let resume = start + Duration::from_secs(90);
        let expected = Duration::from_secs(25 * 60) - elapsed;
        assert_eq!(timer.remaining(resume), expected);
        timer.toggle(resume);
        assert_eq!(
            timer.remaining(resume + Duration::from_secs(1)),
            expected - Duration::from_secs(1)
        );
    }

    #[test]
    fn completes_once_and_starts_the_next_round_with_a_fresh_deadline() {
        let mut timer = Timer::new(Schedule::default());
        let start = Instant::now();
        timer.toggle(start);
        let late_tick = start + Duration::from_secs(27 * 60);
        let completion = timer
            .complete(late_tick)
            .expect("The focus deadline has passed");
        assert_eq!(completion.phase(), Phase::Focus);
        assert_eq!(completion.duration(), Duration::from_secs(25 * 60));
        assert_eq!(timer.phase(), Phase::ShortBreak);
        assert_eq!(timer.remaining(late_tick), Duration::from_secs(5 * 60));
        assert_eq!(timer.complete(late_tick), None);
    }

    #[test]
    fn skips_without_recording_and_resets_the_cycle_after_the_long_break() {
        let start = Instant::now();
        let mut timer = Timer::new(Schedule::default());
        for round in 1..=4 {
            assert_eq!(timer.round(), round);
            timer.toggle(start);
            timer.skip();
            let expected = if round == 4 {
                Phase::LongBreak
            } else {
                Phase::ShortBreak
            };
            assert_eq!(timer.phase(), expected);
            assert_eq!(timer.playback(), Playback::Ready);
            assert_eq!(timer.complete(start + Duration::from_secs(30 * 60)), None);
            timer.skip();
        }
        assert_eq!(timer.phase(), Phase::Focus);
        assert_eq!(timer.round(), 1);
    }

    #[test]
    fn applies_new_lengths_to_future_intervals_not_an_active_session() {
        let start = Instant::now();
        let mut timer = Timer::new(Schedule::default());
        timer.toggle(start);
        let schedule = Schedule::new([10, 3, 5], 2, false, false).expect("Valid preferences");
        timer.set_schedule(schedule);
        assert_eq!(timer.remaining(start), Duration::from_secs(25 * 60));
        timer.complete(start + Duration::from_secs(25 * 60));
        assert_eq!(timer.playback(), Playback::Ready);
        assert_eq!(timer.remaining(start), Duration::from_secs(3 * 60));
    }
}
