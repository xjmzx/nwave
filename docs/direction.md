# nwave — direction, state and how to test it

Written 2026-10-06 on the Linux machine, for whoever picks this up next —
including a Mac that has just cloned it. Nothing here is a hard rule unless it
says so. The owner's stance is: **flexible on all counts; iterate and test.**

## 1. What nwave is

A small sample editor for the n-suite. Open a library, audition one sample,
change it, keep the result as a new version, publish it. It takes over the
*role* nsmpl was growing into, without nsmpl's two decks.

The fuller reasoning is the design note in the nsmpl repo,
`docs/sample-editor-design-2026-10-06.md`. Read that for the edit list, the
"render, then listen" decision and the open questions. This file is the
shorter, current picture.

## 2. Decided by the owner

- **A new app, not a rework of nsmpl.** nsmpl stays installed and working; it
  is a parts bin (section 6).
- **The feature list is a direction, not a specification.** Trim, cut, fades,
  gain, speed with pitch following, simple filters, hiss removal — "the kinds
  of" things to try, one at a time.
- **Player first.** Nothing else is built until playback is stable. Edits come
  next, then keys and publishing.
- **Edits are rendered, then listened to.** After listening: save a version,
  or leave the sample unchanged. The source file is never modified.
- **Throwaway keys in development.** The real key — the same one used across
  ndisc, ntree and nsmpl — only at the final stage.
- **Uploads:** publishing to relays, to the suite's Blossom server, or both
  would be welcome. Not make or break.
- **Take it slowly.** Small steps, each tested by ear before the next.

## 3. The requirement that shapes everything: comparable performance everywhere

The owner wants a small desktop app **and**, in time, a version on a mobile or
handheld device — and wants playback to behave comparably across all of them,
macOS included. The same wish applies to nplay.

What follows from that:

- Audio must not depend on any one platform's webview. That is why playback is
  in Rust here (section 4). nsmpl's webview audio failed outright on Linux and
  was rough with two tracks on macOS as well.
- Every step is tested on Linux first, then on macOS, before it is built on.
- Layout is not fixed. Left / centre / right suits a desktop window; a narrow
  screen will need something else. Do not design the desktop layout in a way
  that assumes it is the only one.
- **Not yet known:** how this stack behaves on iOS or Android. Tauri has
  mobile targets and the audio layer underneath (cpal) supports both, but
  nothing has been built or measured there. Treat mobile as an open question,
  not a plan.

## 4. How playback works

`src-tauri/src/player.rs` — no Tauri in it, so it can be tested alone.

- The whole file is decoded once into memory as interleaved `f32` (symphonia).
- An endless source indexes that buffer and is handed to the output mixer
  (rodio over cpal — CoreAudio on a Mac, PipeWire/ALSA on Linux). Paused is
  silence, so the device stays open and resume is immediate.
- A loop is a comparison on the frame counter, so it is exact to the sample.
- Two slots, A and B. Switching retires one voice and starts the other at the
  same point in time; the transport keeps running.
- The position shown is that same frame counter, polled by the interface.

The webview draws the waveform from peaks computed in Rust. No audio passes
through it.

**The waveform is not sacred.** It works and it was cheap, but the owner does
not treat it as make or break. If another way of marking regions and seeing
edits turns out better — especially on a small screen — it can replace it.

## 5. State on 2026-10-06

Player only: folder browser, one waveform (click to seek, drag to mark a
region, which loops), play / pause / stop, loop toggle, A/B, output level.
Monochrome. No edits, no publishing, no keys. Version 0.0.1.

**Measured on Linux** (`tests/player_smoke.rs`, through the real output):

| Check | Result |
|---|---|
| Decodes and plays | FLAC 44.1 kHz, FLAC 96 kHz, MP3, AAC `.m4a`, WAV |
| Position advances in real time | within about 2% over one second |
| Loop stays in bounds | never left a 0.10–0.35 s region over many passes |
| A/B switch | same point in time, microseconds, keeps playing |
| Stops at the end by itself | yes |
| Decode time | under 0.5 s for a 6½-minute FLAC; 4.7 s for 12 minutes at 96 kHz |

**Heard by the owner on Linux:** FLAC and AAC play well; loops sound gapless;
no dropouts over Bluetooth or monitor speakers.

**Not yet reported:** whether the playhead looks smooth (the position moves in
steps of roughly 43 ms, the output buffer size, and is not smoothed), and the
A/B switch by ear.

**Known limits**

- No Opus: the decoder set has none, so `.opus` files are not listed.
- A file longer than about 45 minutes is refused (it would not fit sensibly in
  memory). Long sources need a different approach.
- A changed or unplugged output device is only picked up when the next file is
  loaded.
- Pause and loop wraps cut the signal hard; no short fade is applied.
- The browser is a stand-in for nsmpl's.
- The icon is nsmpl's, as a placeholder.

## 6. Parts from nsmpl

| Part | In nsmpl | Plan |
|---|---|---|
| File browser, coverage bar, folder/file views | `src/components/FileBrowser.tsx`, listing commands in `src-tauri/src/lib.rs` | Lift. A layout fix for long lists exists uncommitted on the Mac; it is held for this. |
| Library roots, clip ↔ source lookup, published list | `lib.rs`: `resolve_source`, roots manifest, `clips_root`, `released_rels` | Lift. This is the link to ntree and ndisc. |
| Key storage | `lib.rs` identity section, `IdentityPanel.tsx` | Lift as-is; dev builds already use a separate keyring. |
| Publisher (kind 1063, reactions, relay results) | `src/lib/nostr.ts`, `NostrPanel.tsx` | Lift after edits. |
| External tools (ffmpeg, ffprobe) | `src-tauri/src/tools.rs` — vendored, identical in nplay, nsmpl, ntree | Copy in unchanged when edits start. It already solves a Finder-launched Mac app not seeing Homebrew's ffmpeg. |
| Edits: trim, cut, gain, padding | separate commands in `lib.rs`, each writing a file beside the source | Reshape into one edit list rendered in one ffmpeg pass, written away from the source. |
| Fades | inside `render_mix` / `EnvelopeStrip.tsx` | Reuse the filter logic; the interface is tied to the decks. |
| BPM store | `lib.rs`: `known_bpm`, `store_bars_bpm` | Keep if BPM display stays. |
| `Player.tsx`, WaveSurfer, `read_audio_file` | | Dropped — this is what `player.rs` replaces. |
| Second deck, master strip, mix bounce, `render_mix` | | Dropped. |
| Upload to nostr.build (NIP-96) | `uploadToNip96` | Dropped; ndisc has a working Blossom uploader to copy if uploads are wanted. |

## 7. Order of work

1. ~~Player-only build, tested on Linux.~~ Done.
2. **Test the same build on macOS** (section 8).
3. First edits: trim to the region, gain, fades — rendered by ffmpeg into slot
   B, compared against A.
4. Saving a version (where versions live is undecided).
5. More edits, one at a time: speed, filters, hiss removal.
6. Keys and publishing.
7. The full browser from nsmpl.

## 8. Testing on macOS

Nothing here has been built on a Mac yet. The point of the test is to find out
whether the Rust player behaves there as it does on Linux.

```bash
make deps
make dev
```

There is no `install.sh` yet; a dev run is enough for this. No ffmpeg is
needed at this stage.

The measured checks, with real files of your choosing (it plays quietly
through the default output):

```bash
cd src-tauri && NWAVE_TEST_FILES="/path/one.flac:/path/two.m4a:/path/three.mp3" \
  cargo test --release --test player_smoke -- --nocapture
```

What to report back, saying which is measured and which is heard:

- Does it build, and with what changes if any?
- The test's output for each file.
- By ear: does a loop sound gapless? Any dropouts or clicks — on built-in
  speakers, headphones, Bluetooth, AirPlay?
- What happens when the output device changes mid-playback, and after sleep
  and wake?
- Does the playhead look smooth?
- Anything about the window, fonts or layout that reads wrong on macOS.

Please report before fixing. If something needs a change to build or run on
macOS, say what and why; small build fixes are fine to commit, design changes
are the owner's to decide.

## 9. Open questions

- Where saved versions live, and how an edited sample's published event points
  back at what it was made from (deferred to the suite's clip contract).
- Whether the waveform stays the main way of working (section 4).
- What the small-screen layout is, and whether mobile is the same codebase.
- Whether nplay should move to this in-memory approach for short files, or
  keep streaming; and how the two apps share player code if both go mobile.
- Smoothing the playhead between position updates.
