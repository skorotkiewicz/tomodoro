//! Tomodoro, an offline Pomodoro timer built with GPUI Kit.
#![warn(missing_docs)]

mod audio_output;
mod completion_notice;
#[cfg(any(target_os = "macos", target_os = "windows"))]
mod native_tray;
mod palette;
mod preferences_dialog;
mod task_dialog;
mod timer;
mod timer_chime;
mod timer_session;
mod timer_view;
#[cfg(any(target_os = "linux", target_os = "macos", target_os = "windows"))]
mod tray;
mod white_noise;
mod workspace;

use gpui_kit::{
    AnyWindowHandle, App, AppContext as _, Bounds, Entity, QuitMode, TitlebarOptions, WindowBounds,
    WindowOptions, px, size,
};

use crate::{
    timer_session::TimerSession,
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
        .with_quit_mode(if cfg!(target_os = "linux") {
            QuitMode::Explicit
        } else {
            QuitMode::LastWindowClosed
        })
        .run(move |cx| {
            cx.set_app_identity(APP_ID, "Tomodoro");
            gpui_kit::init(cx);
            timer_view::bind_keys(cx);
            palette::apply(workspace.preferences().light_theme(), cx);

            let session = cx.new(|_| TimerSession::new(workspace, path, notice));
            completion_notice::register(&session, cx);
            match open_main_window(&session, cx) {
                Ok(_window) => {
                    #[cfg(target_os = "linux")]
                    tray::register(_window, session, cx);
                    #[cfg(any(target_os = "macos", target_os = "windows"))]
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

fn open_main_window(
    session: &Entity<TimerSession>,
    cx: &mut App,
) -> gpui_kit::Result<AnyWindowHandle> {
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
    let (window, _) = gpui_kit::open_window(options, cx, |window, cx| {
        // Unlike the tray toggle, the window's Close button still quits.
        #[cfg(target_os = "linux")]
        window.on_window_should_close(cx, |_, cx| {
            cx.quit();
            true
        });
        cx.new(|cx| TimerView::new(session.clone(), window, cx))
    })?;
    Ok(window)
}
