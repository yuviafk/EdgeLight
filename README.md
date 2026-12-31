# Edge light

A small line on the right edge of a Windows screen that pulls open into a
panel. Made in Rust, drawn by Windows itself, with no browser inside.

![The four looks: Glass, Flow, Record and Float](docs/looks.png)

- **Music** on a record player, with lyrics and a line that follows the sound
- **Notifications** with who wrote and from which app, and a box to write a reply
- **Clock, timer, stopwatch, weather, calendar with reminders, tasks**
- **Clipboard** for copied text and pictures
- **Controls** for volume, brightness, Wi-Fi, Bluetooth and more, and running apps
- **Four looks**, each with its own handle. Its colours come from what is behind it.

For Windows 10 (2004) and 11. It is an early version, mostly tested in a simulator.

## Good to know

- Windows lets only installed apps read notifications. As this one is not
  signed, it needs **Developer Mode**, which also lets other unsigned apps install.
- Replies are never sent by themselves. The chat is opened, the words are typed
  or copied, and you press Enter.
- Sender photos are read from Windows' own notification list on your computer.
- These go over the internet: the song and artist to [LRCLIB](https://lrclib.net)
  for lyrics, your town to [Open-Meteo](https://open-meteo.com) for weather, and
  a request to a website for its logo when your browser has none stored.

## Where things are

| File | What it does |
|---|---|
| `src/main.rs` | The window, the mouse, the timers, the icon near the clock |
| `src/app.rs`, `src/app/` | What the panel shows and how it moves |
| `src/gfx.rs` | Drawing (Direct2D) |
| `src/worker.rs` | Notifications, the song, volume |
| `src/reply.rs` | Opening chats and putting replies into them |
| `src/photos.rs` | Sender photos, from Windows' own notification list (read only) |
| `src/ear.rs` | Lows, mids and highs of what is playing, for the song's line |
| `src/net.rs` | Lyrics, weather and website logos |
| `src/system.rs` | Wi-Fi, brightness, programs, clipboard, app icons |
| `src/bin/setup.rs`, `pkg/` | The setup file and what it installs |

## Build it on Windows

1. Install Rust from https://rustup.rs (with the Visual Studio C++ tools it asks for).
2. `cargo build --release --bin edgelight`
3. Copy `target\release\edgelight.exe` into `pkg\`
4. `cargo build --release --bin setup`

`target\release\setup.exe` is the setup file. Step 3 matters: the setup file
carries whatever is in `pkg\`.

This has only been built on Linux so far, with
`-Zbuild-std=std,panic_abort --target x86_64-pc-windows-gnu`, Rust 1.97 and mingw-w64.

## Test it

`cargo test --bin edgelight`

`asks_the_services` and `reads_the_list_of_windows` are skipped: they need a
stand-in for the lyrics service and a sample notification list.
`cargo run --features demo` shows the panel with made-up data.

## Keep `pkg/AppxManifest.xml` as it is

Windows registered the app with that exact file. After changing it, the app
has to be registered again ("Turn on notifications").

## Thanks

The panel's look and its way of taking colours follow
[PixelPerch](https://github.com/Rover1218/PixelPerch) (MIT). The icons are
[Tabler Icons](https://tabler.io/icons) (MIT). Their notices are in
[pkg/LICENSES.txt](pkg/LICENSES.txt).

## Licence

MIT, see [LICENSE](LICENSE).
