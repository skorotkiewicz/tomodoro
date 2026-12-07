# Tomodoro

Tomodoro is a native Rust desktop Pomodoro timer built with [GPUI Kit](https://gpui-kit.com/). It adapts the circular timer, phase colors, and task-based statistics from [the original Tomodoro web app](https://github.com/lazy-guy/tomodoro) in `resources/`. It does not need a browser, a network connection, or the reference files to run.

## Run

With a current stable Rust toolchain and GPUI Kit’s native build dependencies installed:

```sh
cargo run --locked
```

The default cycle is **25 minutes of focus**, **5 minutes for a short break**, and **15 minutes for a long break** after every fourth focus round. In **Settings…**, change the durations, the number of rounds, the light or dark theme, and whether focus intervals or breaks start automatically.

- **Start**, **Pause**, and **Resume** control the countdown. **Reset** restarts the current interval from its full duration, and **Skip** advances the cycle without logging a session.
- Pick a task before starting a focus session to attribute your time to it. Only focus sessions that run to completion appear in **Statistics**.
- Use **Ctrl+Enter** to start, pause, or resume, **Ctrl+R** to reset, **Ctrl+Shift+Right** to skip, and **Ctrl+,** for settings. On macOS, use **Command** instead of **Ctrl**. Press **Tab** to move between controls and **Escape** to dismiss a dialog.

Preferences, tasks, and completed sessions are stored locally. On Linux, the file is `$XDG_DATA_HOME/tomodoro/workspace.tsv` (default: `~/.local/share/tomodoro/workspace.tsv`). On macOS it is under `~/Library/Application Support/tomodoro/`; on Windows, under `%LOCALAPPDATA%\tomodoro\`. The active countdown starts fresh on launch. Browser picture-in-picture, white noise, and web backup import are not included.

## Checks

```sh
cargo fmt --check
cargo clippy --locked --all-targets --all-features -- -D warnings
cargo test --locked
```
