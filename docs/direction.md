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

- **2026-12-13: a minimal player for now.** Edits, keys and publishing are
  parked, not dropped. Work goes into handling loops and moving between A and B
  (section 4a). What follows still holds for when they are picked up again.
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

## 4a. Loops, zoom and the A/B lines (2026-12-13)

One waveform is on screen: the sample being heard. Under it, one thin line per
loaded sample on the same time scale, always whole length, with the loop as its
thick part. The bright line is playing.

| To | Do |
|---|---|
| Choose A or B | "Load into" above the file list; then click a file, or Open file. The other letter on a row, under the pointer, loads it there instead |
| Empty A or B | the × at the end of its line, when both are loaded |
| Loop the whole sample | the loop button or L, with nothing marked |
| Loop a part | drag across the waveform; L turns it off and on |
| Back to the whole | the × beside the region's times |
| Resize it | drag either edge; playback carries on |
| Move it | drag its bar, in the ruler or on a line; or the left / right arrows, one small ruler mark at a time |
| Go to the beginning | the cue button or Home; keeps playing if it was, and leaves the loop on |
| Switch A/B | click the other line, the A/B buttons, or Tab |
| Zoom | scroll, around the cursor; Z or the magnifier fits the loop, and again shows everything |
| Move along when zoomed | Shift+scroll, scroll sideways, drag the ruler, or click the playing line |

- **A and B share one loop**, at the same times in both. Looping the whole
  sample, each runs to its own end.
- **A and B load separately**, from any folder, in either order. Loading one
  never changes the other, nor which is heard.
- With both loaded, a new sample is a comparison: the loop, the place and the
  transport carry on. If it is too short for that place it starts at the loop's
  start, or failing that the beginning.
- With only one loaded, replacing it is a new start: the beginning, no region.
  The loop, if on, is the whole of it. It plays on if something was playing;
  from paused or stopped it loads and waits.
- The time scale is the longer of the two, so switching moves nothing on screen.
- **A ruler gives the granularity.** Its steps go from minutes down to a tenth
  of a millisecond, whichever fit.
- **Zoom redraws from the samples** (`audio_peaks`), at the same density as the
  overview. Closer than one sample a pixel it draws the samples themselves,
  joined, down to 100 across the window. The overview stands in, blocky, for
  the moment until the detail arrives.
- The playhead is smoothed between the player's reports (`src/lib/clock.ts`),
  which matters once zoomed in. When it leaves a zoomed view the page turns,
  unless the view is under half a second.
- Switching to a sample too short to have anything at this point is refused,
  with a message, and playback carries on. It used to run off the end and stop.

## 4b. Ideas, not decided (2026-12-13)

From the owner after using 4a on macOS. Notes only, apart from item 1. In the
order suggested.

**1. A and B from different folders.** Built the same day; see 4a.

**2. A loop each for A and B.** They share one loop at the same times, which
suits two versions of the same recording. Two different samples rarely have
their bars in the same place, so comparing loops from each needs a region per
slot. What a switch should do with the position then is open: start at the
other loop's beginning, or land at the same point within the bar.

**3. Snapping.** The ruler's ticks are round numbers of seconds, and beats
rarely fall on them: a bar is 2 s at 120 BPM but 1.89 s at 127. Snapping to
those ticks gives tidy times, and would usually pull an edge off the beat.
Snapping is most useful against ticks that are beats, which needs item 4. If it
comes: one switch, off by default, and it follows the ticks on screen, so
zooming in makes it finer.

**4. BPM.** In the order of how far each can be trusted:

- **From the loop.** Say how many bars the region is: BPM = bars x 4 x 60 /
  length in seconds, taking 4 beats to the bar. nsmpl ended up here. Exact if
  the loop and the count are right, and needs no analysis. It also gives the
  beat ticks for item 3: the loop's start is beat one.
- **From the file.** MP3 (`TBPM`), FLAC and Ogg (`BPM`) and M4A (`tmpo`) have a
  tag for it, and symphonia, already used here, reads all of them. WAV has no
  standard one; some sample packs and DAWs write an `acid` chunk, which
  symphonia does not read. The tag is whatever its writer put there.
- **By analysis.** nsmpl used `aubio tempo`, then switched it off: it reports
  half or double the tempo. A guess to be confirmed, and one more program to
  install on each system.
- **From DAW projects.** Each DAW has its own format, some of them closed.
  Not suggested: export the audio and use one of the above.

A worked example, Federico Leocata's "Ephemere" (macOS, 2026-12-13). The owner
marked a loop by hand from 0 to 9.595 s. Measured, the pattern repeats every
9.600 s: 4 bars at 100 BPM. The loop was 5 ms short. Counted as 4 bars it reads
100.05 BPM, so rounding finds the tempo and the beat ticks would put the edge
right. Snapping to the time ticks would have worked too, but only because 100
BPM is a round number and the track starts on the beat. `aubio tempo` on its
first 70 s said 104.35, and the file has no BPM tag.

The suite already shares tempos in `~/.local/share/ndisc-suite/bpm.json`
(contract: `nplay/schema/bpm-store-v1.md`). nwave could read it. Its rule, that
an analysis never replaces what a person set, applies if nwave writes to it.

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

**Heard again on Linux, 2026-12-13:** looping and A/B switching, no issues.
A Bluetooth speaker was a little laggier than the HDMI output, as expected. The
position counts samples handed to the output and does not allow for the delay
after that, so on Bluetooth the playhead can run ahead of the sound.

**Not yet reported on Linux:** whether the playhead looks smooth (the position
moves in steps of roughly 43 ms, the output buffer size; smoothed since 4a).
macOS results are in section 8.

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

Steps 3 to 7 are parked (section 2). The loop, zoom and A/B work of section 4a
came in between.

1. ~~Player-only build, tested on Linux.~~ Done.
2. ~~Test the same build on macOS.~~ Done on built-in speakers, 2026-12-13;
   audio switching and sleep to be tested a little later (section 8).
3. First edits: trim to the region, gain, fades — rendered by ffmpeg into slot
   B, compared against A.
4. Saving a version (where versions live is undecided).
5. More edits, one at a time: speed, filters, hiss removal.
6. Keys and publishing.
7. The full browser from nsmpl.

## 8. Testing on macOS

The point of the test is to find out whether the Rust player behaves there as
it does on Linux. On built-in speakers it does.

### Results, 2026-12-13

MacBook Pro (M1 Pro), macOS 27.2.1, Rust 1.92, built-in speakers at 44.1 kHz.
It builds and runs with no source changes.

**Measured** (`tests/player_smoke.rs`, release build):

| Check | Result |
|---|---|
| Decodes and plays | FLAC 44.1, 48, 96 and 192 kHz, MP3, AAC `.m4a`, WAV, AIFF |
| Position advances in real time | within about 1% over one second; no drift over 45 s |
| Loop stays in bounds | yes, over many passes |
| A/B switch | same point in time, under 0.1 ms, also between 44.1 and 96 kHz |
| Stops at the end by itself | yes |
| Decode time | 0.2 s for a 5-minute FLAC; 1.2 s for 13 minutes at 96 kHz |
| Position step | about 12 ms |

The test needs files of about 1.5 s or more: a shorter one ends during the
position check and fails it without anything being wrong.

**Heard and seen by the owner:** everything tried passes, with no issues.

- No noticeable latency, no clicks, a smooth playhead, and tight scrubbing on a
  4:48 FLAC. MP3 and WAV files from a Proton Drive folder open and play.
- A one-bar loop (2.9 s of an MP3) ran for a few minutes without a fault.
- A/B switches cleanly back and forth with the same loop running, between
  several MP3 and WAV files.
- After system sleep the sound came back within 1–3 s. The power log shows one
  sleep, of about two minutes. Part of the delay may be the Mac itself waking:
  the log puts 4 s between the display coming on and the full wake.

**To test a little later** (the owner's call), together, since both come down to
how the output device is opened and released:

- Audio switching: Bluetooth, AirPlay, headphones, and changing the output
  device during playback.
- Sleep: nwave keeping the Mac awake while it is open (below), and sleep and
  wake again on those other outputs.

**Found on the way**

- The folder picker greys out every file on macOS, which reads as "these files
  are not supported". There is now an **Open file…** button beside it.
- nwave holds the output device open from launch, even when paused or empty
  (section 4), and macOS will not idle-sleep while it does. Releasing the
  output after some time paused would fix it, at the cost of a slower next
  play. Not decided.
- `make dev` decoded very slowly, because the decoder was not optimised in a dev
  build: 45 s for the 13-minute file above. Fixed the same day: dev builds are
  now optimised (`Cargo.toml`). On Linux a 20-minute FLAC went from 30 s to
  1.3 s. The first dev build after this change takes longer, once.
- A Homebrew `cargo` earlier on the PATH ignores `rust-toolchain.toml`. Put
  `~/.cargo/bin` first to get the pinned version.
- The waveform was drawn at true level, so a quiet file was close to a flat line
  and hard to mark a region on. Fixed the same day: the drawing is magnified to
  fill the height, up to 32 times, and says so ("level ×4.2"). The sound is
  untouched. A and B share one scale, so a level difference between them shows.

### How to run it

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
