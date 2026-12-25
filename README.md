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
- **Finds AI models.** A model loaded by llama.cpp or Ollama gets its own line,
  with the memory its file takes on the GPU, which macOS counts under no name.
- **Splits unified memory honestly.** Apps, system, compressed, cache and free
  always add up to the memory in your Mac. Cache is shown apart, since macOS
  gives it back on demand.
- **Shows CPU, GPU and disk use per app.**
- **Tells who caused a spike.** The Performance page puts CPU, GPU, memory, disk
  and network on one two-minute timeline. Click any moment to list the apps
  behind it, even those that have ended since.
- **Keeps a history.** What the Mac received and wrote to its SSD since it
  started, and over all its startups, with the part due to swap. The share of each app is counted while
  iProcess is open. Nothing leaves your Mac.
- **Closes things safely.** Click ✕ to quit, right-click to force. A process is
  identified by PID *and* start time, so a reused PID is never hit by mistake.

Appearance, first page, refresh rate, staying on top and confirmations are in
Settings.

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
  their disk use is not available.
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
| `src/history.rs` | Downloads and SSD writes, one startup after the other |
| `src/storage.rs` | Where the history and the settings are kept |
| `src/model.rs` | Grouping, history, sorting |
| `src/ui/` | The window, built with [egui](https://github.com/emilk/egui) |

Run `cargo test` before opening a pull request.

## License

[MIT](LICENSE)
