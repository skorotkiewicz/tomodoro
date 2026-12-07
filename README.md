# Tomodoro

A simple Pomodoro timer for Linux, macOS, and Windows. Pick a task, focus for 25 minutes, and take a break when the chime sounds. Your tasks, settings, and history stay on your device.

![Tomodoro counting down a focus session for “Draft outline”](assets/screenshots/focus-timer.png)

## Get Tomodoro

On Arch Linux, install [`tomodoro-bin`](https://aur.archlinux.org/packages/tomodoro-bin) with your AUR helper, for example:

```sh
yay -S tomodoro-bin
```

For other systems, download the file for your platform from [GitHub Releases](https://github.com/skorotkiewicz/tomodoro/releases):

- **Linux:** Extract the `.tar.gz` and run `tomodoro` (x86-64 or ARM64).
- **macOS:** Extract the `.zip` and open `Tomodoro.app` (Apple Silicon or Intel).
- **Windows:** Extract the x86-64 `.zip` and open `tomodoro.exe`. If the release provides a standalone `.exe`, open it directly.

## Get started

1. Pick or add a task if you want to track what you worked on.
2. Press **Start**. The default cycle is **25 minutes of focus**, **5 minutes for a short break**, and **15 minutes for a long break** after every fourth focus session.
3. Check **Statistics** to see completed focus sessions and time spent on each task.

Use **Settings…** to change timer lengths, auto-start, the theme, or the chime. Turn on **Focus audio** for background sound while you work. Open **Sound** to use the built-in **Focus noise**, choose a local audio file to loop, or pick a recent track.

Minimizing Tomodoro keeps the timer running. Reopen it from the Dock on macOS or the taskbar on Windows. On Linux, click the tray icon to hide or reopen the window. Closing the window quits the app.

For source builds and platform details, see [README-dev.md](README-dev.md). Inspired by the [original Tomodoro web app](https://github.com/lazy-guy/tomodoro).

## License

[MIT](LICENSE).
