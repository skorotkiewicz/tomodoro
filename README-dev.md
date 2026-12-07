# Tomodoro

Tomodoro is a native Rust desktop Pomodoro timer built with [GPUI Kit](https://gpui-kit.com/). It adapts the circular timer, phase colors, and task-based statistics from [the original Tomodoro web app](https://github.com/lazy-guy/tomodoro). It runs locally without a browser or an internet connection.

## Run

With a current stable Rust toolchain and GPUI Kit’s native build dependencies installed (plus ALSA headers on Linux, such as `alsa-lib` on Arch or `libasound2-dev` on Debian/Ubuntu):

```sh
cargo run --locked
```

The default cycle is **25 minutes of focus**, **5 minutes for a short break**, and **15 minutes for a long break** after every fourth focus round. In **Settings…**, change the durations, the number of rounds, the light or dark theme, and whether focus intervals or breaks start automatically.

- **Start**, **Pause**, and **Resume** control the countdown. **Reset** restarts the current interval from its full duration, and **Skip** advances the cycle without logging a session.
- Pick a task before starting a focus session to attribute your time to it. Only focus sessions that run to completion appear in **Statistics**.
- Use **Ctrl+Enter** to start, pause, or resume, **Ctrl+R** to reset, **Ctrl+Shift+Right** to skip, and **Ctrl+,** for settings. On macOS, use **Command** instead of **Ctrl**. Press **Tab** to move between controls and **Escape** to dismiss a dialog.

Preferences, tasks, and completed sessions are stored locally. On Linux, the file is `$XDG_DATA_HOME/tomodoro/workspace.tsv` (default: `~/.local/share/tomodoro/workspace.tsv`). On macOS it is under `~/Library/Application Support/tomodoro/`; on Windows, under `%LOCALAPPDATA%\tomodoro\`. The active countdown starts fresh on launch. Browser picture-in-picture and web backup import are not included.

## Completion notifications

When a focus session or break finishes, Tomodoro shows a toast in its focused window. If the window is unfocused or hidden in the tray, Tomodoro posts a desktop notification instead, without bringing its window forward. Skipping an interval early does not send an alert. If desktop alerts are missing, check your notification settings and Do Not Disturb mode. On Linux, a notification daemon such as Mako or Dunst must be running.

A short chime plays on the default audio output when an interval ends, even in the tray. To mute it without turning off visual alerts, clear **Play a sound when the timer ends** in **Settings…** and save. This setting is independent of white noise and the system notification sound.

On macOS, desktop notifications require an app bundle. To build and launch one locally:

```sh
cargo build --release --locked
mkdir -p target/Tomodoro.app/Contents/MacOS
cp assets/macos/Info.plist target/Tomodoro.app/Contents/Info.plist
cp target/release/tomodoro target/Tomodoro.app/Contents/MacOS/tomodoro
open target/Tomodoro.app
```

Allow notifications for Tomodoro when macOS asks. A plain `cargo run` on macOS only supports the in-app toast.

## White noise

On the **Timer** tab, turn on **White noise** below the task picker, set the **Volume**, and press **Start**. Sound plays through the default output only during a running focus interval. It stops when you pause, reset, or leave focus. The switch and volume are saved with your other preferences.

## System tray

Start the app normally with `cargo run --locked`; no separate tray command is needed. **Quit Tomodoro** or closing the window with its Close button exits the app.

- **Linux:** `ksni` registers a StatusNotifierItem with your desktop tray. On Waybar, enable the `tray` module. Left-click the icon or choose **Show / Hide Tomodoro** from its menu to toggle the window. The countdown continues when the window is hidden, as does white noise during focus if enabled.
- **macOS:** `tray-icon` adds a menu bar item. Click it and choose **Show Tomodoro** or **Quit Tomodoro**.
- **Windows:** `tray-icon` adds a notification-area icon. Left-click to show Tomodoro or right-click for the menu. If it isn’t visible, check the taskbar’s hidden icons. The icon is from the [original Tomodoro app](assets/LICENSE-tomodoro.md).

## CI builds

The [Build workflow](.github/workflows/build.yml) builds release binaries on pull requests, pushes to `main`, and `v*` tags. It can also be started manually from the **Actions** tab. Download the Linux x86-64 or ARM64 binary, macOS Apple Silicon or Intel `.app` bundle, or Windows x86-64 `.exe` from the workflow run’s **Artifacts**. These builds are not signed for distribution or published as GitHub Releases.

## Checks

```sh
cargo fmt --check
cargo clippy --locked --all-targets --all-features -- -D warnings
cargo test --locked
```
