# nwave

A small audio player for working with samples and loops. Play a file, loop all
of it or a part, compare two, and save what you hear.

- **Browse** folders, or open a file directly: FLAC, MP3, AAC/M4A, WAV, AIFF, Ogg.
- **Loop** the whole sample or a marked region, exact to the sample. Zoom in to
  place it.
- **Compare or mix** two samples, A and B, with a cross-fade. They share one loop
  and stay in step.
- **Bounce** what is heard to a 24-bit WAV.
- **Store a Nostr key** in the system keychain, ready for publishing, which is
  not built yet.

Files are never changed. Opus is not supported, nor files longer than about 45
minutes.

## Install

Linux (`.deb`) and Apple silicon Macs (`.dmg`), from the
[releases](https://github.com/xjmzx/nwave/releases). The macOS app is not
signed with a certificate: the first launch is blocked until you allow it in
System Settings, Privacy & Security. macOS may also ask before nwave reads a
stored key, and again after an update.

## Build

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

Design, state and test results: [docs/direction.md](docs/direction.md).
