use async_channel::Sender;
use gpui_kit::{AnyWindowHandle, App, AsyncApp, Entity};
use ksni::{MenuItem, TrayMethods as _, menu::StandardItem};

use crate::{open_main_window, timer_session::TimerSession};

#[derive(Clone, Copy)]
enum Command {
    Toggle,
    Quit,
}

impl Command {
    fn label(self) -> &'static str {
        match self {
            Self::Toggle => "Show / Hide Tomodoro",
            Self::Quit => "Quit Tomodoro",
        }
    }
}

struct TomodoroTray {
    commands: Sender<Command>,
}

impl ksni::Tray for TomodoroTray {
    fn id(&self) -> String {
        crate::APP_ID.into()
    }

    fn title(&self) -> String {
        "Tomodoro".into()
    }

    fn icon_name(&self) -> String {
        "appointment-soon".into()
    }

    fn activate(&mut self, _: i32, _: i32) {
        let _ = self.commands.try_send(Command::Toggle);
    }

    fn menu(&self) -> Vec<MenuItem<Self>> {
        [Command::Toggle, Command::Quit]
            .into_iter()
            .map(|command| {
                StandardItem {
                    label: command.label().into(),
                    activate: Box::new(move |tray: &mut Self| {
                        let _ = tray.commands.try_send(command);
                    }),
                    ..Default::default()
                }
                .into()
            })
            .collect()
    }
}

/// Registers the Linux tray without making the window depend on it.
pub(crate) fn register(window: AnyWindowHandle, session: Entity<TimerSession>, cx: &App) {
    cx.spawn(async move |cx: &mut AsyncApp| {
        let (commands, requests) = async_channel::unbounded();
        let tray = match (TomodoroTray { commands }).spawn().await {
            Ok(tray) => tray,
            Err(error) => {
                eprintln!("Couldn't register the Tomodoro tray icon: {error}");
                return;
            }
        };

        let mut window = Some(window);
        let mut quit = false;
        while let Ok(command) = requests.recv().await {
            match command {
                Command::Toggle => cx.update(|cx| {
                    if let Some(handle) = window.take()
                        && handle
                            .update(cx, |_, window, _| window.remove_window())
                            .is_ok()
                    {
                        return;
                    }
                    match open_main_window(&session, cx) {
                        Ok(handle) => window = Some(handle),
                        Err(error) => eprintln!("Couldn't reopen Tomodoro: {error}"),
                    }
                }),
                Command::Quit => {
                    quit = true;
                    break;
                }
            }
        }
        tray.shutdown().await;
        if quit {
            cx.update(|cx| cx.quit());
        }
    })
    .detach();
}
