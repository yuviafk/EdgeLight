<img src="docs/logo.png" width="96" alt="Edge light logo">

# Edge light

A small black notch at the top of a Windows screen that opens when the mouse
waits there, or a line on the right edge that pulls open into a panel. Made in Rust, drawn by Windows itself, with no browser inside.

![The open notch with music and with a Discord call, and the small one during a call: normal, then muted and deafened, with sample data](docs/looks.png)

- **The notch** gets out of the way of every program: only a thin line stays, and clicks go through it
- **Music** with its cover or on a record player, with lyrics and a line that follows the sound
- **Notifications** with who wrote and from which app, and a box to write a reply
- **Discord calls** with the channel, how long it has been going, who is there, who joins and who leaves,
  who talks (a green ring), who mutes or deafens, and mute, deafen and leave, read from Discord's own window
- **One search box** for apps, files, open windows, tasks, messages and copied text (Ctrl+Alt+F)
- **Who is in the call and the line that is sung** always in sight in the small notch: over other programs, over games, or neither.
  A small sign on a face shows who is muted or deafened, and your microphone and headphones are one click away
- **Mute keys** for Discord in every program (Ctrl+Alt+M): a tap toggles, holding mutes while held
- **What you missed** in one card when you come back
- **Customize:** sort or hide the icons, move the notch or panel, choose the keys
- **Focus sessions** that hold messages back until they are over
- **Clock, timer, stopwatch, weather, calendar with reminders, tasks**
- **Clipboard** for copied text and pictures, and a shelf for files (only where they are is kept)
- **Volume** of every app that plays sound
- **Controls** for brightness, Wi-Fi, Bluetooth and more, and running apps
- **Five shapes** (Notch, Glass, Flow, Record and Float) **and five materials:** Obsidian, Crystal, Champagne, Aurora and Liquid glass. The
  glass shows what is behind it, also while that moves, and the music from the cover.

For Windows 10 (2004) and 11. It is an early version, mostly tested in a simulator.

## Good to know

- Windows lets only installed apps read notifications. As this one is not
  signed, it needs **Developer Mode**, which also lets other unsigned apps install.
- During a call, apps made with Chromium (Discord, but also browsers) are told not to rest while other
  windows cover them. Otherwise Discord says nothing new until it is opened.
- Search lists the names of files in your own folders and on other built-in drives while you use it.
  The list stays in memory, is gone two minutes later, and is not sent anywhere.
- If it is ever stuck: **Ctrl+Alt+R** restarts it. Refresh and Restart are also in the menu of its icon by the
  clock and at the end of Customize, and starting EdgeLight once more puts it right too.
- **Ctrl+Alt+E** opens and closes it. Then Tab, the arrows, Enter and Esc work.
- A reply you send here opens the chat, puts the words in and sends them, but only when the box says by
  name whose it is and nothing else was written in it. Otherwise it is typed or copied, and you press Enter.
  This is new and still being tried out on a real computer. In a
  server's channel it is sent only where the message you answer is seen, or in the chat of the call you are in.
- Discord tells nothing while it is closed or made small. During a call EdgeLight keeps its window
  open unseen, and closes it again after the call.
- Who talks is seen from the ring that Discord draws: a small picture of that part of its window is
  looked at while you can see the people of the call here. It is not kept or sent.
  Your own ring follows how loud your microphone is. Only the level is read, never the sound.
- Photos of people in a call are cut out of Discord's window when they can be seen there, and kept
  only on your computer, in `data/people`.
- Sender photos are read from Windows' own notification list on your computer.
- These go over the internet: the song and artist to [LRCLIB](https://lrclib.net)
  for lyrics, your town to [Open-Meteo](https://open-meteo.com) for weather, and
  a request to a website for its logo when your browser has none stored.

## Where things are

| File | What it does |
|---|---|
| `src/main.rs` | The window, the mouse, the timers, the icon near the clock |
| `src/app.rs`, `src/app/` | What the panel shows and how it moves |
| `src/app/notch.rs` | The notch: its shape, how it moves, and its pages |
| `src/app/music.rs` | The record player, the song's line and its words |
| `src/app/style.rs` | The materials, and the page where they are chosen |
| `src/app/plan.rs` | The order of the icons, the place, the keys, and the page for them |
| `src/seek.rs`, `src/app/seek.rs` | Search |
| `src/app/strip.rs` | What stays over games, and the card with what was missed |
| `src/behind.rs` | Looking at what is behind the open panel. Nothing of it is kept or sent |
| `src/gfx.rs` | Drawing (Direct2D), and how the glass is made |
| `src/worker.rs` | Notifications, the song, volume |
| `src/app/call.rs`, `src/discord.rs` | Calls in Discord, read from its own window |
| `src/hand.rs` | Finding and pressing buttons in other programs, as screen readers do |
| `src/files.rs` | The shelf: dropping files in and dragging them out |
| `src/scenes.rs` | The small landscapes behind the materials and the weather |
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
