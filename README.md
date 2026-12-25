# TAU Library: a Pocket Sync / pupdate plugin for TAU

<img src="assets/plugin-icon.png" alt="TAU Library plugin icon" width="120" align="right">

A small plugin for [Pocket Sync](https://github.com/neil-morrison44/pocket-sync) and pupdate that looks after the music side of a card used with **TAU**, the music player core for the Analogue Pocket ([Tau-Alpha](https://github.com/alfatreze/Tau-Alpha)).

> **Status: first release, early.** **Check the card** only reads. **Rebuild the library** writes the library, the name sidecar, the album covers and the lyrics in one step, only what is needed, after you confirm. **Favorites and playlists** edits what TAU 0.9 keeps. See [`docs/PLAN.md`](docs/PLAN.md) for what comes next. Tested on disposable cards under the plugin host; not tried yet in the real Pocket Sync or pupdate.

## What "Check the card" tells you
* whether TAU is installed (and which version) and whether `Assets/tau/common` exists;
* how many tracks, albums and playlists TAU can see (MP3 and FLAC are what TAU plays);
* whether the library index (`tau-library.tdb`) is there; without it TAU shows an empty library;
* whether the name sidecar (`tau-names`) is there;
* TAU's meter-settings file (`Saves/tau/alfatreze.TAU/tau-meter-settings.bin`, TAU 0.7.5 and later): fine, or flagged when its size is wrong (the Pocket refuses it and TAU will not start until it is deleted);
* TAU's favorites and statistics (`Saves/.../tau-user.bin`, TAU 0.9): shown, or flagged when the size is wrong, the file is damaged, or they wait for a sync;
* TAU 0.9's menu languages (missing files are named) and the lyrics file;
* which albums have no cover sidecar (`tau-art/cover_128.pal256.timg`; without one TAU decodes the embedded JPEG, which takes seconds per track);
* files TAU cannot play (m4a, ogg, opus, wav, ...): listed and left alone;
* cue sheets (`.cue`) and a version 2 library (cue tracks and chapters, TAU 0.8): shown. **Rebuild lists them** (as Tau Omega does) when every Tau core on the card reads index version 2; with a core that reads version 1 only (stable 0.7.5 or older) the rebuilt index is plain, and a rebuild never replaces an existing version 2 library by a plain one (it refuses and names the core);
* macOS stubs (`._*`, `.DS_Store`).

## What "Rebuild the library" does
It makes the missing album covers (see below) and then writes the library, in one step with one plan.

It reads the tags of the MP3 and FLAC files under `Assets/tau/common` and writes `tau-library.tdb` (the index TAU lists) and, when names need it, the name sidecar (`tau-names.json` and `tau-names.bin`, the original text behind the Pocket-safe names). It shows the plan first (tracks, albums, playlists, files it must leave out) and asks. The old library stays until the new one has been written, read back and checked. **Your music files are never renamed, moved or deleted**; a file the Pocket cannot open (a character outside code page 437, or a path over 200 bytes) is left out and listed. The index and the sidecar are made by [Tau Omega](https://github.com/alfatreze/Tau-Omega)'s `tau-core`, so the plugin and Tau Omega write the same format.

**Favorites and statistics** (TAU 0.9) are moved to the new library in the same step, for every TAU core on the card. They and the old library are copied to the plugin's folder on the computer first.

**Lyrics** (TAU 0.9): the words that are already with your music, an `.lrc` or `.txt` file with the track's name next to it, or the lyrics in the track's own tag, are collected into `tau-lyrics.bin` for TAU's LYRICS meter. Nothing is downloaded. Words in letters TAU cannot show (Japanese, Cyrillic, ...) are left out and counted.

## Favorites and playlists (TAU 0.9)
What you marked and made on the Pocket, on the computer: **Favorites and playlists** in the menu.
* **Playlists:** make, rename, copy, reorder and delete them; add music from your albums, artists or favorites, or search by title, artist, album or folder. Pick a track to add it (✓), pick it again to take it out, or add all at once; move and remove tracks. Copy a playlist of the library (from an `.m3u` file) to edit it on the Pocket, or save one of yours as an `.m3u` file on the card.
* **Favorites:** pick tracks the same way and mark or unmark them, or make a playlist of them.
* **Play counts:** time listened and the tracks you play most (read only).
* **Undo:** every change is saved at once, after a copy to the plugin's folder on the computer. Go back to any of the last 20 changes, or to the last one of each day for a month.

TAU's limits apply: 32 playlists, 300 tracks each (about 1,500 in all), names of up to 31 characters from the western alphabets. Tracks that are not on the card now stay in their playlist as "(file missing)". Start TAU 0.9 once on the Pocket and quit it first: it makes the file.

## Names the Pocket can't open
The Pocket cannot open names with letters outside code page 437 (some accents, other alphabets, emoji). A rebuild asks whether to rename those files to a plain form (`Łódź.mp3` -> `Lódz.mp3`) or skip them. Renaming keeps the original in the name sidecar, fixes playlists that point at the file, and backs up what changes to the plugin's host folder (never on the card). The rules are Tau Omega's.

## Use it
In Pocket Sync open **Plugins**, add the repository `alfatreze/tau-alpha-pocket-sync`, connect your card and run **TAU Library**. The first release is 0.1.0 (see [`CHANGELOG.md`](CHANGELOG.md)); it has not been tried in every version of Pocket Sync, and the same plugin format is meant to work in pupdate (not tested yet). Eject the card from your computer before you take it out of the reader.

## Want more? Tau Omega
This plugin stays small on purpose (a plugin cannot run external tools). **[Tau Omega](https://github.com/alfatreze/Tau-Omega)** does the rest: converts any format to MP3 or FLAC for TAU, edits tags and covers, keeps ReplayGain right, builds playlists, installs and updates TAU and your meter presets, and checks the whole card. Free, for Mac, Windows and Linux. The plugin has a menu item that opens its download page.

## Build and test
```sh
rustup target add wasm32-wasip1
cargo test -p tps-core                                   # the card logic and the golden comparison with tau_library.py, natively
cargo build -p tps-plugin --target wasm32-wasip1 --release
cargo test -p tps-host-test                              # runs the real plugin.wasm under Extism with a disposable card
```
The release needs two files, `plugin.wasm` (the build above) and `plugin.json` (`crates/tps-plugin/plugin.json`); a tag `vX.Y.Z` builds and attaches them (`.github/workflows/release.yml`).

## How it is organised
* `crates/tps-core`: scan, classify and report on a card directory. Plain Rust, no host or WASM dependency, unit tested.
* `crates/tps-plugin`: the WebAssembly plugin: the plugin message protocol and the menus, nothing else. The two host calls are the only `unsafe` code.
* `crates/tps-host-test`: loads the compiled plugin in Extism with the two mounts the real hosts give it (the card as `pocket/`, a private folder as `host/`) and drives it like a host does.

The plugin shares no code with Tau-Alpha by path. It depends on Tau Omega's `tau-core` as an ordinary library pinned to a tag (see `Cargo.toml`).

## Licence
MIT, see [`LICENSE`](LICENSE) and [`NOTICE.md`](NOTICE.md).
