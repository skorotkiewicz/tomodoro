use async_channel::Sender;
use gpui_kit::{AnyWindowHandle, App, AsyncApp};
use ksni::{MenuItem, TrayMethods as _, menu::StandardItem};

struct TomodoroTray {
    commands: Sender<Command>,
}

#[derive(Clone, Copy)]
enum Command {
    Show,
    Quit,
}

impl ksni::Tray for TomodoroTray {
    fn id(&self) -> String {
        "com.tomodoro.desktop".into()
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
        vec![
            StandardItem {
                label: "Show Tomodoro".into(),
                activate: Box::new(|tray: &mut Self| {
                    let _ = tray.commands.try_send(Command::Show);
                }),
                ..Default::default()
            }
            .into(),
            StandardItem {
                label: "Quit Tomodoro".into(),
                activate: Box::new(|tray: &mut Self| {
                    let _ = tray.commands.try_send(Command::Quit);
                }),
                ..Default::default()
            }
            .into(),
        ]
    }
}

/// Registers a Linux StatusNotifierItem without making the window depend on a tray host.
pub(crate) fn register(window: AnyWindowHandle, cx: &App) {
    cx.spawn(async move |cx: &mut AsyncApp| {
        let (commands, requests) = async_channel::unbounded();
        let tray = match (TomodoroTray { commands }).spawn().await {
            Ok(tray) => tray,
            Err(error) => {
                eprintln!("Couldn't register the Tomodoro tray icon: {error}");
                return;
            }
        };
        while let Ok(command) = requests.recv().await {
            match command {
                Command::Show => {
                    let shown =
                        cx.update(|cx| window.update(cx, |_, window, _| window.activate_window()));
                    if shown.is_err() {
                        break;
                    }
                }
                Command::Quit => {
                    tray.shutdown().await;
                    cx.update(|cx| cx.quit());
                    return;
                }
            }
        }
        tray.shutdown().await;
    })
    .detach();
}
