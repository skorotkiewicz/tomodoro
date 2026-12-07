use gpui_kit::component::{WindowExt as _, notification::Notification};
use gpui_kit::{App, Entity, SystemNotification};

use crate::{
    timer::{Completion, Phase, Playback},
    timer_chime,
    timer_session::TimerSession,
};

/// Routes completion alerts for the session, even when it has no window.
pub(crate) fn register(session: &Entity<TimerSession>, cx: &mut App) {
    cx.subscribe(session, |session, completion: &Completion, cx| {
        let session = session.read(cx);
        if session.workspace().preferences().timer_sounds() {
            timer_chime::play(cx);
        }
        let timer = session.timer();
        let title = match completion.phase() {
            Phase::Focus => "Focus session complete",
            Phase::ShortBreak | Phase::LongBreak => "Break complete",
        };
        let phase = timer.phase().label();
        let message = if matches!(timer.playback(), Playback::Running { .. }) {
            format!("{phase} started.")
        } else {
            format!("{phase} is ready to start.")
        };

        // Some platforms can report a main window even when the app is in the background.
        if let Some(window) = cx.active_window()
            && let Ok(true) = window.update(cx, |_, window, cx| {
                if !window.is_window_active() {
                    return false;
                }
                window.push_notification(
                    Notification::new().title(title).message(message.as_str()),
                    cx,
                );
                true
            })
        {
            return;
        }

        cx.show_system_notification(SystemNotification {
            tag: "interval-complete".into(),
            title: title.into(),
            body: message.into(),
            actions: Vec::new(),
        });
    })
    .detach();
}
