//! Tomodoro, an offline Pomodoro timer built with GPUI Kit.
#![warn(missing_docs)]

#[cfg(any(target_os = "macos", target_os = "windows"))]
mod native_tray;
mod palette;
mod preferences_dialog;
mod task_dialog;
mod timer;
mod timer_view;
#[cfg(any(target_os = "linux", target_os = "macos", target_os = "windows"))]
mod tray;
mod white_noise;
mod workspace;

use gpui_kit::{
    AppContext as _, Bounds, QuitMode, TitlebarOptions, WindowBounds, WindowOptions, px, size,
};

use crate::{
    timer_view::TimerView,
    workspace::{Workspace, workspace_path},
};

const APP_ID: &str = "com.tomodoro.desktop";

fn main() {
    let path = workspace_path();
    let (workspace, path, notice) = match path {
        Some(path) => match Workspace::load(&path) {
            Ok(workspace) => (workspace, Some(path), None),
            Err(error) => {
                eprintln!("Couldn't read {}: {error}", path.display());
                (
                    Workspace::default(),
                    None,
                    Some("Couldn’t open saved data. Changes won’t be saved during this run."),
                )
            }
        },
        None => (
            Workspace::default(),
            None,
            Some("No data folder is available. Changes won’t be saved."),
        ),
    };

    gpui_kit::application()
        .with_assets(gpui_kit::assets::Assets)
        .with_quit_mode(QuitMode::LastWindowClosed)
        .run(move |cx| {
            gpui_kit::init(cx);
            timer_view::bind_keys(cx);
            palette::apply(workspace.preferences().light_theme(), cx);

            // Native window bounds use platform pixels, not the content's rem scale.
            let options = WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(Bounds::centered(
                    None,
                    size(px(720.), px(690.)),
                    cx,
                ))),
                window_min_size: Some(size(px(520.), px(570.))),
                titlebar: Some(TitlebarOptions {
                    title: Some("Tomodoro".into()),
                    ..Default::default()
                }),
                app_id: Some(APP_ID.to_owned()),
                ..Default::default()
            };
            match gpui_kit::open_window(options, cx, move |window, cx| {
                cx.new(|cx| TimerView::new(workspace, path, notice, window, cx))
            }) {
                Ok((_window, _)) => {
                    #[cfg(any(target_os = "linux", target_os = "macos", target_os = "windows"))]
                    tray::register(_window, cx);
                    cx.activate(true);
                }
                Err(error) => {
                    eprintln!("Couldn't open Tomodoro: {error}");
                    cx.quit();
                }
            }
        });
}
