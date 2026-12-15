<div align="center">

<img src="app/static/icon.svg" alt="X-Live Editor" width="112" height="112">

# X-Live Editor

**Open, audition and export Behringer X-Live / W-Live SD-card multitrack recordings — without the console.**<br>
Real waveforms, a monitor mixer, per-track export, and two cards linked into one 64-channel session.

<p>
  <img alt="Platform: Windows, macOS, Linux" src="https://img.shields.io/badge/platform-Windows%20%C2%B7%20macOS%20%C2%B7%20Linux-1b1f23?style=flat-square">
  <img alt="Core: Rust" src="https://img.shields.io/badge/core-Rust-1b1f23?style=flat-square">
  <img alt="App: Tauri 2 + Svelte 5" src="https://img.shields.io/badge/app-Tauri%202%20%C2%B7%20Svelte%205-1b1f23?style=flat-square">
  <img alt="Recorder: WING W-Live" src="https://img.shields.io/badge/recorder-WING%20W--Live-3fbf6f?style=flat-square">
  <a href="https://github.com/flaviusemil/xlive-editor/releases/tag/v1.0.0"><img alt="Windows v1.0.0" src="https://img.shields.io/badge/Windows-v1.0.0-3fbf6f?style=flat-square"></a>
</p>

<img src="docs/screenshot.png" alt="X-Live Editor playing a 32-channel session: the session list, per-channel waveforms with the playhead, and the marker panel" width="100%">

</div>

The SD recorder in a Behringer WING (and the X-Live card in an X32 / M32) writes
every channel of a show into one interleaved stream, split into 4 GB chunks,
with no names and no index a DAW understands. **X-Live Editor reads that card
directly**: pick a session, see every channel's waveform, listen through a
mixer, and export exactly the tracks and the range you need.

It never changes a recording. Playback and the mixer are monitor-only, and
anything it writes goes into a new folder.

## Download for Windows

[Install X-Live Editor](https://github.com/flaviusemil/xlive-editor/releases/download/v1.0.0/X-Live-Editor-1.0.0-x64-setup.exe) or [run the standalone EXE](https://github.com/flaviusemil/xlive-editor/releases/download/v1.0.0/X-Live-Editor-1.0.0-x64.exe) on Windows x64. Both files are unsigned. The standalone app requires the Microsoft Edge WebView2 Runtime.

See the [release notes](https://github.com/flaviusemil/xlive-editor/releases/tag/v1.0.0) for checksums and known limitations.

## What it does

| | |
|---|---|
| **Find recordings** | Detects mounted cards and drives that hold an `X_LIVE` folder, keeps a recent list, or browse to any copy of one. |
| **See the show** | Real per-channel waveforms decoded from the card, with zoom from 1× to 80×, true-level or fit-to-channel scaling, and a linear or dB view. |
| **Listen** | Plays all channels through a stereo monitor mix: gain, pan, mute and solo per channel, a master fader, and live meters. Works at whatever sample rate the audio interface is set to. |
| **Loop and mark** | Drag a selection to loop it, drop markers, jump between them. |
| **Export** | One mono file per track, stereo pairs, or a single multichannel file; 16, 24 or 32-bit; the whole session or just the selection; optional `markers.csv` cue sheet. |
| **Link two cards** | A WING records 64 channels across two cards. Link the matching session on the second card and work on all 64 as one. |
| **Organise** | Name sessions and tracks, duplicate a session, reveal its folder. Names are kept by the app: the card format has no place for them. |

## Supported recorders

| Recorder | Format | Status |
|---|---|---|
| Behringer WING, built-in SD recorder | W-Live | **Validated against a real card** (32 channels, 48 kHz) |
| Behringer X32 + X-Live card | X-Live | Same on-disk format; not yet checked against a real card |
| Midas M32 + M-Live card | M-Live | Same on-disk format; not yet checked against a real card |

## How it is built

All knowledge of the card format lives in one Rust library. The command-line
tool and the desktop app are thin shells over it, so anything the app can do is
testable without a window.

```mermaid
flowchart LR
    card[("SD card<br/>X_LIVE/")]
    subgraph CORE["xlive-core — Rust library"]
      parse["sessions · SE_LOG · WAV chunks"]
      work["peaks · playback · export"]
    end
    cli["xlive-cli<br/>command line"]
    subgraph APP["Desktop app — Tauri 2"]
      cmds["Rust commands"]
      ui["Svelte 5 interface"]
    end

    card --> parse --> work
    work --> cli
    work --> cmds --> ui
```

| | |
|---|---|
| [`crates/xlive-core/`](crates/xlive-core/) | the library: parse sessions, read the PCM stream, compute waveform peaks, play, export, write test sessions |
| [`crates/xlive-cli/`](crates/xlive-cli/) | `xlive`: list, inspect, peak-check and play sessions from a terminal |
| [`app/src-tauri/`](app/src-tauri/) | the desktop shell: Tauri commands that call the library |
| [`app/src/`](app/src/) | the interface: SvelteKit in single-page mode, one central state store |

## The card format, briefly

Validated against a real WING card. The details, and the two places the
commonly quoted description is wrong, are in the module docs of `xlive-core`.

- A card holds `X_LIVE/`, with one folder per session. The folder name is the
  start time, packed as a 32-bit FAT timestamp in hex (`5C7D85F1` is
  2026-03-29 16:47:34).
- `SE_LOG.BIN` is 2048 bytes of little-endian numbers: channel count, sample
  rate, take count, total length, and the size of every take. It holds no names.
- Audio is plain 32-bit PCM with every channel interleaved, in `.WAV` chunks of
  just under 4 GiB. The `data` chunk starts at `0x8000`, behind a `JUNK` pad —
  a parser that assumes a 44-byte header reads garbage.
- Samples are 24-bit, left-justified in 32.

## Building

**You need:** Rust (stable), Node.js (developed on 24), and the platform's Tauri
prerequisites. On Windows that means the MSVC toolchain with Visual Studio
Build Tools.

```bash
# the library and the command-line tool
cargo build

# the desktop app, with live reload
cd app
npm install
npm run tauri dev

# a self-contained app and installers
npm run tauri build
```

> [!IMPORTANT]
> Build the app with `npm run tauri build`, never plain `cargo build`. Only the
> Tauri command embeds the interface in the executable; a plain Cargo build
> produces an app that opens and then waits for a dev server on port 1420.

## The command-line tool

```bash
xlive list  D:\X_LIVE                 # every session on a card
xlive info  D:\X_LIVE\5C7D4906        # channels, rate, takes, length
xlive peaks D:\X_LIVE\5C7D4906        # per-channel level overview
xlive play  D:\X_LIVE\5C7D4906 --seconds 15 --from 0.5
```

## Tests

```bash
cargo test --workspace --features xlive-core/audio
```

The suite needs no card and no sound device: it synthesises its own sessions.
One extra test plays a second of a real recording on the default output and
checks the playhead keeps real time. It only runs when asked:

```bash
XLIVE_TEST_SESSION=D:\X_LIVE\5C7D4906 cargo test -p xlive-core --features audio -- --ignored
```

## Good to know

- **Developed and tested on Windows.** The macOS and Linux window chrome is in
  place, but those builds have not been run yet.
- **Recorder detection is conservative.** The three recorders share a format, so
  a session's origin shows as *unknown* until there is a reliable way to tell.
- **Markers stay in the app.** The marker area of `SE_LOG.BIN` has not been
  validated against a card that has markers, so the app does not write there.
- **Linking pairs by folder name and sample rate.** Two cards recorded in one
  linked take carry the same session name; you confirm the pairing in the dialog.
- **The mixer is for listening.** Exports are the untouched recorded audio at the
  bit depth you choose, never the monitor mix.

---

<div align="center">
<sub>Built by <a href="https://github.com/flaviusemil">Flavius Condurache</a> · <a href="LICENSE">MIT License</a></sub>
</div>
