# iProcess

<img src="assets/icon.png" width="128" alt="iProcess icon">

A task manager for Apple silicon Macs, written in Rust. It answers the question
Activity Monitor makes hard: **which app is using my unified memory, and how do
I get it back?**

The interface is in English, or in French when macOS is.

## What it does

- **Counts whole apps.** A browser is one line, with all its helpers and tabs
  added up. Open the line to see each process.
- **Shows real memory.** RAM, compressed, swapped and GPU memory together: the
  *physical footprint*, the figure macOS itself uses to judge a process.
- **Splits unified memory honestly.** Apps, system, compressed, cache and free
  always add up to the memory in your Mac. Cache is shown apart, since macOS
  gives it back on demand.
- **Spots leaks.** Each line shows what it gained or lost over five minutes.
- **Shows CPU, GPU, disk and power per app**, with five minutes of history.
- **Closes things safely.** Quit first, force only if needed. A process is
  identified by PID *and* start time, so a reused PID is never hit by mistake.

It needs no password, installs no helper and sends nothing over the network.

## Build

You need macOS 14 or later and [Rust](https://rustup.rs).

```sh
./scripts/bundle.sh            # builds target/iProcess.app
./scripts/bundle.sh --install  # also copies it to /Applications
```

`iprocess --print` lists apps in the terminal and exits.

## Keyboard

| Key | Action |
| --- | --- |
| ↑ ↓ | Move through the list |
| → ← | Open or close an app's processes |
| ⌘ F | Search by name or PID |
| ⌘ ⌫ | Quit the selected item |
| Esc | Clear the selection |

## Limits

- **System processes cannot be closed**, because that takes administrator
  rights. Their memory is read through Apple's own `top`, every 10 seconds, and
  their disk use and power are not available.
- **The sum of all apps can exceed the RAM in use**: a footprint includes memory
  that is compressed or swapped to disk.
- **Network use is for the whole Mac**, not per app. macOS has no public way to
  read it per process.
- **iProcess's own memory goes up and down.** It rests at about 85 MB. On an M5 Max,
  Apple's graphics driver adds about 250 MB for a second after each redraw, then
  releases it. An empty window does the same. This is why the list refreshes
  every two seconds, and not faster.
- App grouping, GPU time per process and memory pressure come from interfaces
  that Apple does not document. An update of macOS could change them.

## Code

| Path | Role |
| --- | --- |
| `src/sys/` | Everything that talks to macOS |
| `src/model.rs` | Grouping, history, sorting |
| `src/ui/` | The window, built with [egui](https://github.com/emilk/egui) |

Run `cargo test` before opening a pull request.

## License

[MIT](LICENSE)
