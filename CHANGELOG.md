# Changelog

## 0.6.0 (26 December 2026)
Ready for TAU 0.9; works with TAU 0.8 as before.

- **Rebuild the library is now called Update Library.** It does the same: shows what it will do, asks, and writes only what is needed.
- **A rebuild keeps your favorites, statistics and the playlists made on the Pocket (TAU 0.9).** TAU keeps them by track number, and a rebuild changes the numbers. Rebuild now moves them to the new library for every TAU core on the card, together with what TAU recorded while it waited. Values of tracks that are gone stay in the file for when they come back (up to 300 tracks). The files and the old library are copied to the plugin's folder on the computer first; if that copy fails, nothing is written.
- **Lyrics (TAU 0.9).** Rebuild collects the words that are already with your music (an `.lrc` or `.txt` file next to a track, or the track's own tag) into the one file TAU's LYRICS meter reads. Nothing is downloaded. Words TAU's font cannot show are left out and counted. If no lyrics are found, a lyrics file that is already there stays.
- **Playlist names keep up to 63 characters** (was 31).
- **`tau-core` moved to Tau Omega 0.6.9** (commit `1cb895f`, was 0.6.8), the first published version with the 63-character names; the plugin's own copy of that rule is gone.
- **You see it work:** reading the music and making covers draw a sound wave that grows with the work, and each step gets a tick. An update reads the music once instead of three times (twice when it makes covers).
- **Tau Omega** is described by what it does now (0.6.9: sync, convert, favorites and playlists, tags, lyrics, themes, meters, EQ, cores), once per window; and there is always another line when there is nothing to do.
- **Fits Pocket Sync's window** (always 600 x 900, big buttons, no fixed-width font): facts are `Name: value` instead of columns, and the section rules are shorter.
- **Check** lists every TAU core on the card, test builds included (it named only the released one) and what each keeps (favorites, tracks played, playlists). Files of cores that were removed are not mentioned.
- **Check** no longer asks for a rebuild because of albums that have no picture a cover could be made from.
- **Check** looks at `tau-user.bin`: a size the Pocket refuses, a damaged file, favorites that wait for a sync.
- **Check** knows TAU 0.9's menu language files (and names missing ones) and the lyrics file.

## 0.5.0
- **`tau-core` moved to Tau Omega 0.6.8** (commit `ad6028b`, was 0.6.7). Rebuild now also writes the `TSEK` seek table (exact seeks in variable-bitrate MP3 files with TAU 0.8.0) and validates MP3 cue landings; workspace tests pass (60). No other change; not released yet.
- **Cue sheets and chapters (TAU 0.8, library index version 2).** The library builder is now Tau Omega 0.6.7's `tau-core` (pinned to its commit), so **Rebuild lists cue sheets as separate tracks and ID3 chapters as marks**, the same as Tau Omega and `tau_library.py` (checked on the 16 `CUE ...` test albums: same tracks, titles, times and chapters). A version 2 index is written only when every Tau core on the card reads it (a core's own `tau-compat.json` marker, else its version: a plain release of 0.7.5 or older reads version 1 only; a DEV or preview build with no marker counts as reading version 2). Otherwise the rebuilt index is a plain one and the plan says which core is the reason (`Index plain: alfatreze.TAU 0.7.5 read the older index only`).
- **Never a silent downgrade.** If the card already has a version 2 library and a core that reads version 1 only, Rebuild still refuses, names the core and writes nothing (not the covers either). Tau Omega's "write the cue index anyway" test option is the way around it.
- **Check** shows a version 2 library (`Library there (v2, 24 chapters)`) and the cue sheets it finds, and offers Rebuild when the sheets are not in the library.
- Needs the `tau-core` from Tau Omega's v0.6.8 (commit pinned in `Cargo.toml`); it moves to a `tau-core-wasm-N` tag when Tau Omega makes one. Works with TAU 0.8.0 (released 2026-12-20).

## 0.4.0
- **Check now looks at TAU's meter-settings file** (TAU 0.7.5 and later keeps every meter's own settings in `Saves/tau/alfatreze.TAU/tau-meter-settings.bin`, and the Pocket makes and writes it by itself). A missing file is normal and says nothing. A good one adds a line, `Settings  meter settings file ok`. **A file of any other size than 8,192 bytes is flagged** (`! settings file is 8191 bytes, not 8192: TAU will not start`, with the file to delete): the Pocket refuses such a file with "Error in framework file id [11] size bad" and returns to the core list, and until it is deleted TAU cannot start. A file from a newer TAU is noted as ignored. TAU Diagnostics' own file is checked the same way and named only when something is wrong. Still read only: the plugin never writes, moves or deletes it.
- No change to the library, names or covers, and none is needed for TAU 0.7.5 (the library format is the same).

## 0.3.0
- **One Rebuild does it all, and only what is needed:** the library, the name sidecar and the album covers in one step with one plan. Nothing is written when everything is already up to date. **Make album covers only** is gone.
- **Names the Pocket can't open** (letters outside code page 437) are no longer just skipped: you are asked whether to rename them (the original names are kept in the name sidecar, playlists are fixed, a backup goes to the plugin's host folder, never on the card) or skip those files.
- **Shorter text** everywhere: the Check, the plan and the result are a few short lines under visible section rules (the host drops blank lines, so the spacing is drawn).

## 0.2.0
- **Easier to read:** the Check text, the plans and the results are now laid out in sections (CARD, NEEDS DOING, OPTIONAL; LIBRARY, ALBUM COVERS; DONE) with short lines, `!` for a problem, and the menu item that fixes each problem named under it.
- The Tau Omega item is now **↗ Get Tau Omega**.
- **Rebuild the library now also makes the album covers**: one plan, one confirmation; the covers are made first, then the library is written once. **Make album covers only** stays for when only the covers are missing.
- The **Exit** item is gone (the host's window stays open until you close it).

## 0.1.0 (first release)
- A plugin icon (`assets/plugin-icon.png`, a square crop of the TAU platform artwork), shown by the hosts from `logo_url`.
- **Check the card** (read only): is TAU installed, how many tracks, albums and playlists it can see, whether the library index, the name sidecar and the album cover files are there, which files TAU cannot play, macOS stubs.
- **Rebuild the library**: reads the tags of the MP3 and FLAC files under `Assets/tau/common` and writes `tau-library.tdb` and, when names need it, the name sidecar. Shows a plan first and asks. The old library stays until the new one is checked. Files the Pocket cannot open are left out and listed. The index is made by Tau Omega's `tau-core`.
- **Make album covers**: writes `<album>/tau-art/cover_128.pal256.timg` for albums that have none, from the folder picture or the art inside a track. Shows a plan first and asks. Never replaces an existing cover file; rebuilds the library afterwards.
- A one-line pointer to **Tau Omega** (converting, tag editing, meter presets, installs).
- Your music files are never renamed, moved or deleted.

Not tried yet in the real Pocket Sync or pupdate; not measured on very large libraries (the work runs one file at a time inside WebAssembly).
