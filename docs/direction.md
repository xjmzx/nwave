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
- **2026-12-14: bounce, key, publish.** Three things come over from nsmpl as
  ideas, one at a time and each tested before the next (section 4c). Edits stay
  parked. nsmpl is left as it is for now; rebuilding it from nwave's code is a
  later question.
- **A new app, not a rework of nsmpl.** nsmpl stays installed and working; it
  is a parts bin (section 6). The reason to start from the ground up is to see
  what can be achieved, in the hope of something more solid to offer in nsmpl,
  however that comes about.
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

One waveform is on screen: the sample being heard, or both over each other when
A and B are mixed (section 4b). Under it, one thin line per loaded sample on the
same time scale, always whole length, with the loop as its thick part. The bright
line is playing.

| To | Do |
|---|---|
| Choose A or B | "Load into" above the file list; then click a file, or Open file. The other letter on a row, under the pointer, loads it there instead |
| Empty A or B | the × at the end of its line, when both are loaded |
| Loop the whole sample | the loop button or L, with nothing marked |
| Loop a part | drag across the waveform; L turns it off and on |
| Back to the whole | the × beside the region's times |
| Resize it | drag either edge; playback carries on |
| Move it | drag its bar, in the ruler or on a line; or the left / right arrows, one small ruler mark at a time |
| Cue | the cue button or Home: to the beginning, leaving the loop on. Plays on if it was playing; if not, waits there for play. With A and B loaded, both are heard |
| Stop | the stop button: to the start of a marked loop, or the beginning if there is none. Already stopped, to the beginning |
| Cross-fade | the slider between the A and B buttons; at either end only one is heard |
| Hear only A or B | click its line or its button, or Tab |
| Zoom | scroll, around the cursor; Z or the magnifier fits the loop, and again shows everything |
| Move along when zoomed | Shift+scroll, scroll sideways, drag the ruler, or click the playing line |

- **A and B share one loop**, at the same times in both. Looping the whole
  sample, each runs to its own end.
- **A and B load separately**, from any folder, in either order. Loading one
  never changes the other, nor which is heard.
- **Each remembers its folder**, across restarts too: choosing A or B in the
  browser goes to where that one was last browsed. The samples themselves are
  not loaded again.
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

## 4b. Two loops together (2026-12-13)

**Scope, from the owner.** nwave stays small. nsmpl showed how hard a full DJ
tool is, and this is not one. The case to build for is two samples that are
already loops at the same set tempo, say two 4/4 loops at 100 BPM: load them and
they are ready. Both follow one loop, the first one's, and cue brings in both. No
loop of its own for B, no tempo matching, no stretching.

**Built: cue brings in both, and a cross-fade.** Cue never starts playback by
itself (owner, 2026-12-13): only play does.

- One voice reads both samples from one position, so they cannot drift apart.
  Each end of the fade is that sample alone; a switch is a quick fade (about
  5 ms) between them.
- **B follows A.** While both are heard, A's length and loop count.
  A B longer than A is heard only as far as A goes.
- **A shorter B repeats** within the loop, so two bars fill four. With no loop
  it plays once and is silent until A ends.
- **Both waveforms show, over each other** (owner, 2026-12-22). Each is as bright
  as its share of the cross-fade, and where they overlap the two add up to the
  brightness of one alone: a bright core with a dimmer edge. A shorter B is drawn
  repeating, by the same rule the player uses (`src/lib/overlay.ts`). Seen by
  the owner on Linux and macOS the same day, no issues.
- **The two levels add up to one**, so samples that do not clip alone do not
  clip together. The cost is that different samples sound somewhat quieter
  together than either alone.
- Samples at different rates are lined up by time, reading B between its
  samples. Alone, each is untouched.

**Not built: a simple guide to the BPM** of what is loaded. Random recordings
show nothing, so nobody tries to map a tempo onto them. nwave does not check
that two samples belong together: that is what the guide is for.

**Where the BPM comes from.** Checked on the owner's sample folder on the Mac,
3,963 files:

- **The file name is the best source.** 1,388 have it there, as in
  `PercLoop_Grip1_105BPM.wav`.
- **The length confirms it.** That file is exactly 4 bars at 105. Of 300
  labelled files, 136 were a whole 1, 2, 4, 8 or 16 bars at their label. Those
  are ready to loop; the rest may be single hits or have a tail.
- **The length alone is not enough.** 22 of 144 unlabelled files of 1.3 s or
  more fitted some whole BPM, probably by chance. Without a label, show nothing.
- **Tags** (`TBPM` in MP3, `BPM` in FLAC and Ogg, `tmpo` in M4A) can be read by
  symphonia, but few of the owner's files have one.

So: read the name, then the tag; say "105 BPM, 4 bars" when the length agrees,
"105 BPM" when it does not, and nothing otherwise. No analysis: `aubio` gave
104.35 for a track that measures 100.

**Parked:** snapping to the ruler. Samples that are loops already need no
trimming to the beat.

## 4c. Bounce, key, publish (2026-12-14)

**Built: the bounce.** The button at the top of the right strip saves what is
heard to a WAV.

- It writes what the output would be given: the same source (`BufSource`) is
  read into a file, so the bounce cannot sound different from playback. No
  ffmpeg.
- **What it holds:** one pass of the loop, or the whole length if the loop is
  off, at the current cross-fade. A shorter B repeats, as it does when playing.
  The output level is left out. One sample alone bounces as itself.
- **24-bit WAV**, at the samples' own rate, where the save dialog says. It
  opens at the last place used. A loaded sample is never overwritten.
- The result is shown at the top right, with its peak. Over 0 dB it is cut off,
  and says so; only a sample that is over by itself can do that.
- **A and B must be at the same rate** to be bounced together. When they are
  not, a warning shows from the moment both are loaded. They still play
  together. A proper conversion can come later if it is missed.

**Heard by the owner on Linux, 2026-12-14, and on macOS, 2026-12-21:** the
bounce sounds good. The macOS checks are in section 8.

**Built: the key.** The button at the foot of the right strip. `src-tauri/src/key.rs`,
after nshot's: an nsec is pasted once, kept in the system keychain, and read
back from there to confirm it was stored. Only the public key ever comes back to
the interface.

- **Dev builds have their own entry**, `uk.fizx.nwave-dev` beside
  `uk.fizx.nwave`, and the panel says "dev build". `make dev` is a dev build; a
  binary from `make build` is not, even when run from the checkout.
- **No "generate key" at all** (owner). nsmpl has one, and it can replace a
  stored key without asking. Here a key is only ever pasted in.
- **A stored key is never replaced.** It has to be removed first, which asks.
- A keychain that cannot be read says so, and takes no key until it can be.
- The real keychain is tested on request, under a name of its own:
  `cargo test --lib key -- --ignored`. Passes on Linux and macOS. On
  macOS, a dev build has to be allowed to read the key again after a rebuild
  (section 8).

**Next: publishing** the bounce. nshot's `src/blossom.rs` for the upload, then a
kind 1063 event, as the rest of the suite uses, with the `t` and `alt` tags of
`clip.v1`. It may not be tested straight away. Open: `clip.v1` describes one
source, and a bounce of A and B has two.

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
- ~~The icon is nsmpl's, as a placeholder.~~ It has its own since 2026-12-21.

## 6. Parts from nsmpl

| Part | In nsmpl | Plan |
|---|---|---|
| File browser, coverage bar, folder/file views | `src/components/FileBrowser.tsx`, listing commands in `src-tauri/src/lib.rs` | Lift. A layout fix for long lists exists uncommitted on the Mac; it is held for this. |
| Library roots, clip ↔ source lookup, published list | `lib.rs`: `resolve_source`, roots manifest, `clips_root`, `released_rels` | Lift. This is the link to ntree and ndisc. |
| Key storage | `lib.rs` identity section, `IdentityPanel.tsx` | Superseded: nshot's `key.rs` instead (section 4c). |
| Publisher (kind 1063, reactions, relay results) | `src/lib/nostr.ts`, `NostrPanel.tsx` | Lift after edits. |
| External tools (ffmpeg, ffprobe) | `src-tauri/src/tools.rs` — vendored, identical in nplay, nsmpl, ntree | Copy in unchanged when edits start. It already solves a Finder-launched Mac app not seeing Homebrew's ffmpeg. |
| Edits: trim, cut, gain, padding | separate commands in `lib.rs`, each writing a file beside the source | Reshape into one edit list rendered in one ffmpeg pass, written away from the source. |
| Fades | inside `render_mix` / `EnvelopeStrip.tsx` | Reuse the filter logic; the interface is tied to the decks. |
| BPM store | `lib.rs`: `known_bpm`, `store_bars_bpm` | Keep if BPM display stays. |
| `Player.tsx`, WaveSurfer, `read_audio_file` | | Dropped — this is what `player.rs` replaces. |
| Second deck, master strip, `render_mix` | | Dropped. The bounce was built anew (section 4c). |
| Upload to nostr.build (NIP-96) | `uploadToNip96` | Dropped; nshot's `blossom.rs` instead (section 4c). |

## 7. Order of work

**Now: bounce and key (built), then publishing** — section 4c, which
brings step 6 forward. Steps 3 to 5 and 7 stay parked (section 2).

1. ~~Player-only build, tested on Linux.~~ Done.
2. ~~Test the same build on macOS.~~ Done on built-in speakers, 2026-12-13;
   audio switching on 2026-12-21; sleep might be run again (section 8).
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
how the output device is opened and released. Switching has since passed; see
the 2026-12-21 results below:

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

### Results, 2026-12-21: bounce, key and folders

The same Mac, macOS 27.3, a dev build of `main` at `d5de36b`. All pass.

| Check | Result |
|---|---|
| Bounce of A and B | two 105 BPM loops, cross-faded 73% to B: the file is that mix of the two originals to within one 24-bit step, and exactly 4 bars long. Sounds right, and loops cleanly |
| Bounce of a marked section | 2.36 s of one FLAC: sample for sample the same as that part of the track |
| Different sample rates | 44.1 kHz with 48 kHz: the warning shows, both play, and bounce is greyed out |
| A and B folders | both come back after quitting and starting again |
| Keychain self-test | passes, and leaves nothing behind |

**Audio switching: passes in every direction** (the owner, by ear, the same
day), between a Bluetooth speaker, headphones and the built-in speakers, while
playing. The sound follows the Mac's output, and when headphones are
disconnected it goes back to the output used before. There is a short delay
before sound starts on Bluetooth, as in other audio software, and no lag on
headphones or speakers. nwave logged no errors. AirPlay has not been tried.

**Sleep: might be worth running again.** It passed on 2026-12-13 on the
built-in speakers, and the code that opens the output has not changed since. It
was not repeated on this date, and has not been tried on a Bluetooth speaker or
headphones, which may disconnect while the Mac sleeps. Use Apple menu > Sleep,
wait a full minute, wake the Mac, and note where the sound comes back.

**Key button: passes** (the owner, in the app, the same day, with throwaway
keys in a dev build):

- A key is stored, read back, and still there after quitting and starting again.
- `hello` is refused as not being an nsec or 64 hex digits.
- Removing a key and storing another works; the keychain then holds one entry.
- With access denied, the panel says it cannot read the keychain, not that
  there is no key. Try again brings the key back once access is allowed.

**Key button on Linux, the same day:** a key pasted into a dev build is in the
login keychain, matches its npub, and is still there after quitting and starting
again.

**macOS asks before a rebuilt nwave may read the key.** It asked after each of
the four rebuilds with a key stored. A dev build is signed ad hoc, so its
signature changes with every build, even from the same source. Allow covers
one read, and showed two windows for one Try again. Always Allow holds when the
same build is started again. Whether it holds across a rebuild was not checked
on its own, but the changing signature suggests not. A build signed with a
certificate has not been tested.

**Found on the way:** the "Saved …" message stays after other samples are
loaded, and then reads as if it were about those. Fixed the same day: loading or
emptying A or B clears it.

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
