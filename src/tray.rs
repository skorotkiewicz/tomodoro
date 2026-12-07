#[cfg(target_os = "linux")]
use async_channel::Sender;
use gpui_kit::{AnyWindowHandle, App, AsyncApp};
#[cfg(target_os = "linux")]
use ksni::{MenuItem, TrayMethods as _, menu::StandardItem};

#[derive(Clone, Copy)]
pub(crate) enum Command {
    Show,
    Quit,
}

impl Command {
    pub(crate) fn label(self) -> &'static str {
        match self {
            Self::Show => "Show Tomodoro",
            Self::Quit => "Quit Tomodoro",
        }
    }
}

#[cfg(target_os = "linux")]
struct TomodoroTray {
    commands: Sender<Command>,
}

#[cfg(target_os = "linux")]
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
        let _ = self.commands.try_send(Command::Show);
    }

    fn menu(&self) -> Vec<MenuItem<Self>> {
        [Command::Show, Command::Quit]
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

/// Registers the platform tray without making the window depend on it.
pub(crate) fn register(window: AnyWindowHandle, cx: &App) {
    cx.spawn(async move |cx: &mut AsyncApp| {
        let (commands, requests) = async_channel::unbounded();
        #[cfg(target_os = "linux")]
        let tray = match (TomodoroTray { commands }).spawn().await {
            Ok(tray) => tray,
            Err(error) => {
                eprintln!("Couldn't register the Tomodoro tray icon: {error}");
                return;
            }
        };
        #[cfg(any(target_os = "macos", target_os = "windows"))]
        if let Err(error) = cx.update(|cx| crate::native_tray::register(commands, cx)) {
            eprintln!("Couldn't register the Tomodoro tray icon: {error}");
            return;
        }

        let mut quit = false;
        while let Ok(command) = requests.recv().await {
            match command {
                Command::Show => {
                    let shown = cx.update(|cx| {
                        #[cfg(target_os = "macos")]
                        cx.activate(true);
                        window.update(cx, |_, window, _| window.activate_window())
                    });
                    if shown.is_err() {
                        break;
                    }
                }
                Command::Quit => {
                    quit = true;
                    break;
                }
            }
        }
        #[cfg(target_os = "linux")]
        tray.shutdown().await;
        if quit {
            cx.update(|cx| cx.quit());
        }
    })
    .detach();
}
