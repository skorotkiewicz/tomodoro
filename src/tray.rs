#[cfg(target_os = "linux")]
use async_channel::Sender;
#[cfg(target_os = "linux")]
use gpui_kit::Entity;
use gpui_kit::{AnyWindowHandle, App, AsyncApp};
#[cfg(target_os = "linux")]
use ksni::{MenuItem, TrayMethods as _, menu::StandardItem};

#[cfg(target_os = "linux")]
use crate::{open_main_window, timer_session::TimerSession};

#[derive(Clone, Copy)]
pub(crate) enum Command {
    #[cfg(target_os = "linux")]
    Toggle,
    #[cfg(any(target_os = "macos", target_os = "windows"))]
    Show,
    Quit,
}

impl Command {
    pub(crate) fn label(self) -> &'static str {
        match self {
            #[cfg(target_os = "linux")]
            Self::Toggle => "Show / Hide Tomodoro",
            #[cfg(any(target_os = "macos", target_os = "windows"))]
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

/// Registers the platform tray without making the window depend on it.
pub(crate) fn register(
    window: AnyWindowHandle,
    #[cfg(target_os = "linux")] session: Entity<TimerSession>,
    cx: &App,
) {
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

        #[cfg(target_os = "linux")]
        let mut window = Some(window);
        let mut quit = false;
        while let Ok(command) = requests.recv().await {
            match command {
                #[cfg(target_os = "linux")]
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
                #[cfg(any(target_os = "macos", target_os = "windows"))]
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
