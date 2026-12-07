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

A short chime plays on the default audio output when an interval ends, even in the tray. To mute it without turning off visual alerts, clear **Play a sound when the timer ends** in **Settings…** and save. This setting is independent of focus audio and the system notification sound.

On macOS, desktop notifications require an app bundle. To build and launch one locally:

```sh
cargo build --release --locked
mkdir -p target/Tomodoro.app/Contents/MacOS
cp assets/macos/Info.plist target/Tomodoro.app/Contents/Info.plist
cp target/release/tomodoro target/Tomodoro.app/Contents/MacOS/tomodoro
open target/Tomodoro.app
```

Allow notifications for Tomodoro when macOS asks. A plain `cargo run` on macOS only supports the in-app toast.

## Focus audio

On the **Timer** tab, turn on **Focus audio** below the task picker and set the **Volume**. The **Sound** menu lets you keep the built-in **Focus noise** (soft pink noise) or loop a local MP3, WAV, FLAC, Ogg Vorbis, or AAC/M4A file. Audio plays through the default output only during focus. A custom track resumes from the same spot after a pause and starts over after a reset or break. Tomodoro saves your sound selection and up to five recent file paths, without copying the audio files.

## System tray (Linux)

On Linux, `ksni` registers a StatusNotifierItem with your desktop tray. On Waybar, enable the `tray` module. Click the icon or choose **Show / Hide Tomodoro** from its menu to toggle the window. The countdown keeps running while the window is hidden, as does focus audio during focus if enabled. **Quit Tomodoro** or closing the window exits the app.

On macOS and Windows, minimize Tomodoro to keep the timer running, then reopen the window from the Dock or taskbar.

## Releases

The [Build workflow](.github/workflows/build.yml) runs only when a `v*` tag (such as `v0.1.0`) is pushed to GitHub. Once all five builds pass, it publishes a GitHub Release with generated notes and the Linux x86-64 and ARM64 archives, Apple Silicon and Intel macOS bundles, and a Windows x86-64 archive. Each download includes the MIT license. The builds are also available as workflow artifacts and are not signed for distribution.

### Arch Linux (AUR)

[`arch/PKGBUILD`](arch/PKGBUILD) packages the prebuilt Linux release as `tomodoro-bin`. The AUR job runs after GitHub publishes a `vMAJOR.MINOR.PATCH` release. It updates the version, checksums for both architectures, and `.SRCINFO` from the exact binaries built by that workflow.

To enable automatic publishing, register an AUR SSH key with an owner or co-maintainer of `tomodoro-bin` and set `AUR_SSH_PRIVATE_KEY`, `AUR_USERNAME`, and `AUR_EMAIL` in the repository’s Actions secrets. If they’re missing, the GitHub Release still publishes and the AUR push is skipped. Use a key dedicated to the workflow; do not share a personal private key.

To test the recipe locally on Arch, copy `arch/` to a temporary directory with `cp -RL` (to include the linked `LICENSE`), enter it, and run `makepkg -s`.

## Checks

```sh
cargo fmt --check
cargo clippy --locked --all-targets --all-features -- -D warnings
cargo test --locked
```
