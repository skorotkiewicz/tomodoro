use std::{error::Error, future, sync::Arc};

use async_channel::Sender;
use gpui_kit::App;
use tray_icon::{
    Icon, TrayIconBuilder, TrayIconEvent,
    menu::{Menu, MenuEvent, MenuItem},
};
#[cfg(target_os = "windows")]
use tray_icon::{MouseButton, MouseButtonState};

use crate::{APP_ID, tray::Command};

#[cfg(target_os = "macos")]
const ICON: &[u8] = include_bytes!("../assets/tray-template.png");
#[cfg(target_os = "windows")]
const ICON: &[u8] = include_bytes!("../assets/tray-windows.png");

/// Installs the tray on GPUI's foreground event loop and removes it on quit.
pub(crate) fn register(commands: Sender<Command>, cx: &App) -> Result<(), Box<dyn Error>> {
    let show = MenuItem::new(Command::Show.label(), true, None);
    let quit = MenuItem::new(Command::Quit.label(), true, None);
    let menu = Menu::with_items(&[&show, &quit])?;
    let show_id = show.into_id();
    let quit_id = quit.into_id();

    let image = image::load_from_memory_with_format(ICON, image::ImageFormat::Png)?.into_rgba8();
    let (width, height) = image.dimensions();
    let icon = Icon::from_rgba(image.into_raw(), width, height)?;
    let builder = TrayIconBuilder::new()
        .with_id(APP_ID)
        .with_tooltip("Tomodoro")
        .with_menu(Box::new(menu));
    #[cfg(target_os = "macos")]
    let builder = builder.with_icon_templated(icon).with_autosave_name(APP_ID);
    #[cfg(target_os = "windows")]
    let builder = builder.with_icon(icon).with_menu_on_left_click(false);

    #[cfg(target_os = "windows")]
    {
        let commands = commands.clone();
        TrayIconEvent::set_event_handler(Some(move |event| {
            if let TrayIconEvent::Click {
                button: MouseButton::Left,
                button_state: MouseButtonState::Up,
                ..
            } = event
            {
                let _ = commands.try_send(Command::Show);
            }
        }));
    }
    // AppKit opens the menu. Discard pointer events rather than letting them queue.
    #[cfg(target_os = "macos")]
    TrayIconEvent::set_event_handler(Some(|_| {}));

    let mut tray = Some(builder.build()?);
    let _ = MenuEvent::set_event_handler(Some(Arc::new(move |event: MenuEvent| {
        let command = if event.id == show_id {
            Command::Show
        } else if event.id == quit_id {
            Command::Quit
        } else {
            return;
        };
        let _ = commands.try_send(command);
    })));
    cx.on_app_quit(move |_| {
        drop(tray.take());
        let _ = MenuEvent::set_event_handler(None);
        future::ready(())
    })
    .detach();
    Ok(())
}
