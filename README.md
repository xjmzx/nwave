# nwave

Audio sample editor for the n-suite: open a library, audition one sample,
edit it, save a version, publish it. Successor in intent to nsmpl; the design
is in `xjmzx/nsmpl`, `docs/sample-editor-design-2026-10-06.md`; the current
direction, state and macOS test steps are in `docs/direction.md`.

**Status: player and bounce.** Browse folders, load a sample, play, mark and loop a
region, zoom, compare two files (A/B). Bounce what is heard, A and B
as mixed, to a 24-bit WAV. A Nostr key
can be stored in the system keychain. No edits and no publishing yet.

Playback is in Rust (`src-tauri/src/player.rs`): the file is decoded whole
into memory and the output indexes it directly, so loops are exact to the
sample. The webview draws the waveform and never touches audio.

```bash
make deps    # once
make dev     # run with hot reload
make check   # typecheck + cargo check
```

Playback test (plays quietly through the default output):

```bash
cd src-tauri && NWAVE_TEST_FILES="/path/a.flac:/path/b.m4a" \
  cargo test --release --test player_smoke -- --nocapture
```

The icon is nsmpl's, as a placeholder.
