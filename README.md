# 20-20-20

A macOS menu bar app for the 20-20-20 rule: every 20 minutes, look at
something 20 feet (6 m) away for 20 seconds.

Reminders fire on clock-aligned slots (8:00, 8:20, 8:40, …). Before each one
the camera turns on for about a second and Apple's Vision framework looks for a
face. If nobody is at the laptop, you're assumed to be on a break and the
reminder is skipped.

**Privacy:** camera frames are analysed in memory and never saved or sent
anywhere. The app makes no network connections.

## Requirements

- macOS 13 (Ventura) or newer
- Rust 1.85+ (`rustup` recommended)

## Install

```sh
git clone <this repo> && cd 20-20-20
./scripts/bundle.sh --install
```

This builds `20-20-20.app`, copies it to `/Applications` and starts it. On
first launch, allow camera and notification access. An eye icon appears in
the menu bar:

| Menu item | What it does |
|---|---|
| Next break at … / Last: … | When the next reminder is due and what happened at the last one |
| Take a Break Now | Starts a 20-second break immediately |
| Pause / Resume Reminders | Reminders are skipped while paused (the icon shows a crossed-out eye) |
| Open at Login | Starts the app automatically when you log in |
| Quit 20-20-20 | |

Logs go to `~/Library/Logs/20-20-20.log`.

To uninstall: untick *Open at Login*, quit the app, and delete
`/Applications/20-20-20.app`.

## Terminal mode

The same binary runs in the foreground when started from a terminal:

```sh
cargo run --release                 # reminder loop
cargo run --release -- once         # one reminder cycle now
cargo run --release -- camera-test  # just check face detection
```

Options (terminal mode only): `--interval <min>` (default 20),
`--look-seconds <s>` (20), `--camera-timeout <s>` (5), `--no-camera`.

## How it decides

- **Away detection:** no face within the camera timeout means you're away.
  Faces narrower than 8% of the frame (people in the background) are ignored.
  Several frames are analysed because the first ones after the camera starts
  are often dark.
- **Camera errors** (e.g. lid closed with an external display): the reminder
  is still sent.
- **Sleep:** if the Mac wakes more than 60 s after a slot, that slot is skipped.

## Notes

- The app is ad-hoc signed (no Apple Developer ID). macOS ties camera
  permission to the signature, so it may ask for camera access again after you
  rebuild.
- Regenerate the icon with `swift scripts/make-icon.swift`.

## Project layout

| Path | Contents |
|---|---|
| `src/main.rs` | CLI, chooses menu bar vs. terminal mode |
| `src/app.rs` | Menu bar UI (AppKit) |
| `src/scheduler.rs` | Clock-aligned reminder loop |
| `src/presence.rs` | Camera capture (AVFoundation) + face detection (Vision) |
| `src/notify.rs` | Notifications (UserNotifications in the app, notify-rust in a terminal) |
| `packaging/` | `Info.plist` and app icon |
| `scripts/bundle.sh` | Builds, signs and optionally installs the `.app` |
