`library.tdb` was made by Tau Alpha's `tools/tau_library.py build <tree> --playlists` (the reference builder of the TAU library format, run 2026-11-11) from the tree that `tests/golden.rs` creates. The test builds the same tree with the plugin's rebuild and compares what the two indexes say (every title, name, path, count and order), not the raw bytes: the two builders share a string in the pool in slightly different cases (the pool of tau_library.py is keyed by text and encoding, Omega's by bytes), which the player does not see.

`track_key_vectors.json` is an unchanged copy of Tau Alpha's `docs/research/track_key/golden_vectors.json` (branch `rtl-0.9`, commit 79ccdbd8), the example vectors of `docs/specs/reference/TRACK_KEY.md`; `tests/track_key.rs` checks them.

`lyrics/` is an unchanged copy of Tau Alpha's `docs/research/lyrics` (branch `rtl-0.9`, made by `tools/make_lyrics_examples.py` from short silent files): the music folder and the `tau-lyrics.bin` that must come out byte for byte; `src/lyrics/tests.rs` checks it.

`user_state/edits/` is an unchanged copy of Tau Alpha's `docs/research/user_state/edits` (branch `rtl-0.9`, made by `tools/make_user_edit_examples.py`): thirteen edits in a row and the SHA-256 of the whole file after each; `src/user_state/edit/tests.rs` replays them.
