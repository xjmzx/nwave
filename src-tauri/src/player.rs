//! Playback of whole decoded samples, held in memory.
//!
//! nplay streams a file from disk through a rodio `Sink`; that suits albums
//! but cannot loop a region exactly, because a seek lands on a decoder packet.
//! A sample editor needs the opposite trade: files are short, so the whole
//! file is decoded once into a `Vec<f32>` and the output callback indexes it
//! directly. A loop is then a comparison on a frame counter — exact to the
//! sample — and the position reported to the interface is that same counter.
//!
//! Two slots, A and B, so an original and an edited render can be switched
//! mid-playback at the same point in time.
//!
//! No Tauri in this file: it is tested on its own (tests/player_smoke.rs).

use rodio::{OutputStream, Source};
use std::fs::File;
use std::path::Path;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering::Relaxed};
use std::sync::{mpsc, Arc, Mutex};
use std::time::Duration;

/// Refuse to decode more than this many samples (all channels counted): about
/// 1 GB of f32, some 47 minutes of 44.1 kHz stereo. Longer sources need a
/// different approach (design note §12) and are not what this tool is for.
const MAX_SAMPLES: usize = 250_000_000;

/// One decoded file. Samples are interleaved, as the decoder produced them.
#[derive(Clone)]
pub struct Buffer {
    samples: Arc<Vec<f32>>,
    channels: u16,
    rate: u32,
}

impl Buffer {
    pub fn frames(&self) -> u64 {
        (self.samples.len() / self.channels as usize) as u64
    }
    pub fn duration(&self) -> f64 {
        self.frames() as f64 / self.rate as f64
    }
    pub fn channels(&self) -> u16 {
        self.channels
    }
    pub fn rate(&self) -> u32 {
        self.rate
    }

    /// `n` (min, max) pairs across the whole file, channels mixed to mono —
    /// what a waveform overview draws. Returned flat: min0, max0, min1, …
    pub fn peaks(&self, n: usize) -> Vec<f32> {
        self.peaks_between(0, self.frames() as usize, n)
    }

    /// As `peaks`, over frames `from..to` only. Asking for as many pairs as
    /// there are frames, or more, gives one pair per frame.
    pub fn peaks_between(&self, from: usize, to: usize, n: usize) -> Vec<f32> {
        let to = to.min(self.frames() as usize);
        let from = from.min(to);
        let frames = to - from;
        if frames == 0 {
            return Vec::new();
        }
        let ch = self.channels as usize;
        let n = n.clamp(1, frames);
        let mut out = Vec::with_capacity(n * 2);
        for i in 0..n {
            let a = from + i * frames / n;
            let b = from + (i + 1) * frames / n;
            let (mut lo, mut hi) = (f32::MAX, f32::MIN);
            for f in a..b {
                let mut s = 0.0;
                for c in 0..ch {
                    s += self.samples[f * ch + c];
                }
                s /= ch as f32;
                lo = lo.min(s);
                hi = hi.max(s);
            }
            out.push(lo);
            out.push(hi);
        }
        out
    }
}

/// Decode a whole file into memory.
pub fn decode(path: &Path) -> Result<Buffer, String> {
    use symphonia::core::audio::SampleBuffer;
    use symphonia::core::codecs::{DecoderOptions, CODEC_TYPE_NULL};
    use symphonia::core::errors::Error as SymErr;
    use symphonia::core::formats::FormatOptions;
    use symphonia::core::io::MediaSourceStream;
    use symphonia::core::meta::MetadataOptions;
    use symphonia::core::probe::Hint;

    // A `File` tells the demuxer its length and that it can seek; MP4 needs
    // both to find its index.
    let file = File::open(path).map_err(|e| format!("cannot open: {e}"))?;
    let mss = MediaSourceStream::new(Box::new(file), Default::default());
    let mut hint = Hint::new();
    if let Some(ext) = path.extension().and_then(|e| e.to_str()) {
        hint.with_extension(ext);
    }
    let mut format = symphonia::default::get_probe()
        .format(
            &hint,
            mss,
            &FormatOptions::default(),
            &MetadataOptions::default(),
        )
        .map_err(|e| format!("cannot decode: {e}"))?
        .format;
    let track = format
        .tracks()
        .iter()
        .find(|t| t.codec_params.codec != CODEC_TYPE_NULL)
        .ok_or("cannot decode: no audio stream")?;
    let track_id = track.id;
    let mut decoder = symphonia::default::get_codecs()
        .make(&track.codec_params, &DecoderOptions::default())
        .map_err(|e| format!("cannot decode: {e}"))?;

    let mut samples: Vec<f32> = Vec::new();
    let mut spec: Option<(u16, u32)> = None;
    let mut scratch: Option<SampleBuffer<f32>> = None;
    loop {
        let packet = match format.next_packet() {
            Ok(p) => p,
            // End of file arrives as an I/O error; anything else that stops
            // the demuxer also ends the audio we can have.
            Err(_) => break,
        };
        if packet.track_id() != track_id {
            continue;
        }
        let decoded = match decoder.decode(&packet) {
            Ok(d) => d,
            // One damaged packet: skip it, keep the rest.
            Err(SymErr::DecodeError(_)) => continue,
            Err(_) => break,
        };
        let s = *decoded.spec();
        let this = (s.channels.count() as u16, s.rate);
        match spec {
            None => spec = Some(this),
            // A stream that changes format mid-file cannot be one buffer.
            Some(first) if first != this => break,
            _ => {}
        }
        let buf = match &mut scratch {
            Some(b) if b.capacity() >= decoded.capacity() * this.0 as usize => b,
            _ => scratch.insert(SampleBuffer::<f32>::new(decoded.capacity() as u64, s)),
        };
        buf.copy_interleaved_ref(decoded);
        if samples.len() + buf.samples().len() > MAX_SAMPLES {
            return Err("too long to load as a sample (over about 45 minutes)".into());
        }
        samples.extend_from_slice(buf.samples());
    }
    let (channels, rate) = spec.ok_or("no audio in this file")?;
    if channels == 0 || rate == 0 || samples.is_empty() {
        return Err("no audio in this file".into());
    }
    // A decoder that stops mid-frame would shift every later channel.
    samples.truncate(samples.len() - samples.len() % channels as usize);
    Ok(Buffer {
        samples: Arc::new(samples),
        channels,
        rate,
    })
}

/// State shared by every voice: transport and level.
struct Global {
    playing: AtomicBool,
    /// f32 bits.
    volume: AtomicU32,
}

/// State of one voice — one buffer being played. Switching A/B or loading a
/// file retires the old voice (`alive = false`) and starts a new one, so a
/// retired voice can never write to the position the interface is reading.
struct Voice {
    alive: AtomicBool,
    /// Next frame to play.
    pos: AtomicU64,
    loop_on: AtomicBool,
    loop_start: AtomicU64,
    loop_end: AtomicU64,
}

/// What the output thread pulls samples from. Never ends while its voice is
/// alive: paused is silence, so the device stays open and resume is instant.
#[derive(Clone)]
struct BufSource {
    buf: Buffer,
    voice: Arc<Voice>,
    global: Arc<Global>,
    /// Channel within the current frame.
    chan: u16,
    /// Frame being emitted; `None` is silence.
    cur: Option<u64>,
}

impl Iterator for BufSource {
    type Item = f32;

    fn next(&mut self) -> Option<f32> {
        if !self.voice.alive.load(Relaxed) {
            return None;
        }
        if self.chan == 0 {
            self.cur = self.next_frame();
        }
        let s = match self.cur {
            Some(f) => {
                let v = f32::from_bits(self.global.volume.load(Relaxed));
                self.buf.samples[f as usize * self.buf.channels as usize + self.chan as usize] * v
            }
            None => 0.0,
        };
        self.chan = (self.chan + 1) % self.buf.channels;
        Some(s)
    }
}

impl BufSource {
    fn next_frame(&mut self) -> Option<u64> {
        if !self.global.playing.load(Relaxed) {
            return None;
        }
        let frames = self.buf.frames();
        let seen = self.voice.pos.load(Relaxed);
        let mut p = seen;
        if self.voice.loop_on.load(Relaxed) {
            let start = self.voice.loop_start.load(Relaxed);
            let end = self.voice.loop_end.load(Relaxed).min(frames);
            if start < end && p >= end {
                p = start;
            }
        }
        if p >= frames {
            // Ran off the end with no loop: stop, and leave the position at
            // the end so the interface shows where it finished.
            self.global.playing.store(false, Relaxed);
            return None;
        }
        // Only advance if nobody seeked since `seen` was read; a seek wins.
        let _ = self
            .voice
            .pos
            .compare_exchange(seen, p + 1, Relaxed, Relaxed);
        Some(p)
    }
}

impl Source for BufSource {
    fn current_frame_len(&self) -> Option<usize> {
        None
    }
    fn channels(&self) -> u16 {
        self.buf.channels
    }
    fn sample_rate(&self) -> u32 {
        self.buf.rate
    }
    fn total_duration(&self) -> Option<Duration> {
        None
    }
}

struct Inner {
    slots: [Option<Buffer>; 2],
    active: usize,
    voice: Option<Arc<Voice>>,
    /// The loop region in seconds, kept so it survives an A/B switch between
    /// buffers of different sample rates.
    loop_secs: Option<(f64, f64)>,
}

#[derive(Clone, Debug, serde::Serialize)]
pub struct Status {
    /// Seconds into the active buffer.
    pub position: f64,
    pub duration: f64,
    pub playing: bool,
    /// 0 = A, 1 = B.
    pub slot: usize,
    pub loaded: [bool; 2],
    pub looping: Option<(f64, f64)>,
    pub volume: f32,
}

pub struct Player {
    tx: Mutex<mpsc::Sender<BufSource>>,
    global: Arc<Global>,
    inner: Mutex<Inner>,
}

impl Default for Player {
    fn default() -> Self {
        Self::new()
    }
}

impl Player {
    pub fn new() -> Self {
        let (tx, rx) = mpsc::channel::<BufSource>();
        spawn_output(rx);
        Player {
            tx: Mutex::new(tx),
            global: Arc::new(Global {
                playing: AtomicBool::new(false),
                volume: AtomicU32::new(1.0f32.to_bits()),
            }),
            inner: Mutex::new(Inner {
                slots: [None, None],
                active: 0,
                voice: None,
                loop_secs: None,
            }),
        }
    }

    /// Put a decoded file in a slot, leaving the other slot alone. With the
    /// other one empty this is "open a new sample": it stops playback, drops
    /// the loop and starts from the beginning. With both in use it is a
    /// comparison: loop and transport stay, and a sample replaced while it is
    /// being heard gives way to the new one at the same point.
    pub fn load(&self, slot: usize, buf: Buffer) -> Result<(), String> {
        let mut g = self.inner.lock().map_err(|e| e.to_string())?;
        if slot > 1 {
            return Err("no such slot".into());
        }
        if g.slots[1 - slot].is_none() {
            self.global.playing.store(false, Relaxed);
            g.slots[slot] = Some(buf);
            g.active = slot;
            g.loop_secs = None;
            return self.start_voice(&mut g, 0.0);
        }
        let t = Self::position(&g);
        g.slots[slot] = Some(buf);
        if g.active != slot {
            return Ok(());
        }
        let t = Self::landing(&g, t);
        self.start_voice(&mut g, t)
    }

    /// Empty a slot. If it was being heard, the other one takes over.
    pub fn unload(&self, slot: usize) -> Result<(), String> {
        let mut g = self.inner.lock().map_err(|e| e.to_string())?;
        if slot > 1 {
            return Err("no such slot".into());
        }
        let t = Self::position(&g);
        g.slots[slot] = None;
        if g.active != slot {
            return Ok(());
        }
        if g.slots[1 - slot].is_none() {
            self.global.playing.store(false, Relaxed);
            g.loop_secs = None;
            return self.start_voice(&mut g, 0.0);
        }
        g.active = 1 - slot;
        let t = Self::landing(&g, t);
        self.start_voice(&mut g, t)
    }

    /// Where to carry on in the active buffer after `t` in another: the same
    /// point, or if it is too short for that, the loop's start or the beginning.
    fn landing(g: &Inner, t: f64) -> f64 {
        let dur = g.slots[g.active].as_ref().map_or(0.0, Buffer::duration);
        if t < dur {
            return t;
        }
        g.loop_secs
            .map(|(start, _)| start)
            .filter(|s| *s < dur)
            .unwrap_or(0.0)
    }

    /// Switch to the other slot at the same point in time, keeping the
    /// transport state — the A/B comparison.
    pub fn select(&self, slot: usize) -> Result<(), String> {
        let mut g = self.inner.lock().map_err(|e| e.to_string())?;
        if slot > 1 || g.slots[slot].is_none() {
            return Err("nothing loaded there".into());
        }
        if slot == g.active && g.voice.is_some() {
            return Ok(());
        }
        let t = Self::position(&g);
        // A shorter sample may have nothing at this point. Refuse and play on:
        // switching would run straight off its end and stop. Sitting at the
        // end of the current one is fine, both are simply finished.
        let dur = |i: usize| g.slots[i].as_ref().map_or(0.0, Buffer::duration);
        let lands = match g.loop_secs {
            Some((start, _)) if t >= dur(slot) => start,
            _ => t,
        };
        if lands >= dur(slot) && t < dur(g.active) {
            return Err(format!(
                "{} is shorter and has nothing at this point",
                ["A", "B"][slot]
            ));
        }
        g.active = slot;
        self.start_voice(&mut g, t)
    }

    /// The buffer in `slot`; cheap, the samples are shared.
    pub fn buffer(&self, slot: usize) -> Result<Buffer, String> {
        let g = self.inner.lock().map_err(|e| e.to_string())?;
        g.slots
            .get(slot)
            .cloned()
            .flatten()
            .ok_or_else(|| "nothing loaded there".into())
    }

    pub fn play(&self) -> Result<(), String> {
        let g = self.inner.lock().map_err(|e| e.to_string())?;
        let (Some(v), Some(b)) = (&g.voice, &g.slots[g.active]) else {
            return Err("nothing loaded".into());
        };
        if v.pos.load(Relaxed) >= b.frames() {
            let start = if v.loop_on.load(Relaxed) {
                v.loop_start.load(Relaxed)
            } else {
                0
            };
            v.pos.store(start, Relaxed);
        }
        self.global.playing.store(true, Relaxed);
        Ok(())
    }

    pub fn pause(&self) {
        self.global.playing.store(false, Relaxed);
    }

    pub fn seek(&self, secs: f64) -> Result<(), String> {
        let g = self.inner.lock().map_err(|e| e.to_string())?;
        if let (Some(v), Some(b)) = (&g.voice, &g.slots[g.active]) {
            v.pos.store(to_frames(secs, b), Relaxed);
        }
        Ok(())
    }

    /// `Some((start, end))` in seconds loops that region; `None` plays on.
    pub fn set_loop(&self, region: Option<(f64, f64)>) -> Result<(), String> {
        let mut g = self.inner.lock().map_err(|e| e.to_string())?;
        g.loop_secs = region.filter(|(a, b)| b > a);
        if let (Some(v), Some(b)) = (&g.voice, &g.slots[g.active]) {
            apply_loop(v, b, g.loop_secs);
        }
        Ok(())
    }

    pub fn set_volume(&self, v: f32) {
        self.global
            .volume
            .store(v.clamp(0.0, 1.0).to_bits(), Relaxed);
    }

    pub fn status(&self) -> Result<Status, String> {
        let g = self.inner.lock().map_err(|e| e.to_string())?;
        Ok(Status {
            position: Self::position(&g),
            duration: g.slots[g.active].as_ref().map_or(0.0, |b| b.duration()),
            playing: self.global.playing.load(Relaxed),
            slot: g.active,
            loaded: [g.slots[0].is_some(), g.slots[1].is_some()],
            looping: g.loop_secs,
            volume: f32::from_bits(self.global.volume.load(Relaxed)),
        })
    }

    fn position(g: &Inner) -> f64 {
        match (&g.voice, &g.slots[g.active]) {
            (Some(v), Some(b)) => v.pos.load(Relaxed).min(b.frames()) as f64 / b.rate as f64,
            _ => 0.0,
        }
    }

    /// Retire the current voice and start one on the active slot at `secs`.
    fn start_voice(&self, g: &mut Inner, secs: f64) -> Result<(), String> {
        if let Some(old) = g.voice.take() {
            old.alive.store(false, Relaxed);
        }
        let Some(buf) = g.slots[g.active].clone() else {
            return Ok(());
        };
        let voice = Arc::new(Voice {
            alive: AtomicBool::new(true),
            pos: AtomicU64::new(to_frames(secs, &buf)),
            loop_on: AtomicBool::new(false),
            loop_start: AtomicU64::new(0),
            loop_end: AtomicU64::new(0),
        });
        apply_loop(&voice, &buf, g.loop_secs);
        g.voice = Some(voice.clone());
        self.tx
            .lock()
            .map_err(|e| e.to_string())?
            .send(BufSource {
                buf,
                voice,
                global: self.global.clone(),
                chan: 0,
                cur: None,
            })
            .map_err(|_| "audio output thread has stopped".to_string())
    }
}

fn to_frames(secs: f64, b: &Buffer) -> u64 {
    ((secs.max(0.0) * b.rate as f64).round() as u64).min(b.frames())
}

fn apply_loop(v: &Voice, b: &Buffer, region: Option<(f64, f64)>) {
    match region {
        Some((start, end)) => {
            // Bounds first, flag last: the output thread must never see the
            // flag with stale bounds.
            v.loop_start.store(to_frames(start, b), Relaxed);
            v.loop_end.store(to_frames(end, b), Relaxed);
            v.loop_on.store(true, Relaxed);
        }
        None => v.loop_on.store(false, Relaxed),
    }
}

/// The cpal stream is `!Send`, so one thread owns it for the life of the app
/// (as in nplay) and is handed each new voice to mix in.
fn spawn_output(rx: mpsc::Receiver<BufSource>) {
    std::thread::spawn(move || {
        let mut out = OutputStream::try_default().ok();
        for src in rx {
            // Two tries: if the device went away (unplugged, Bluetooth
            // dropped) the old stream errors, and reopening the default
            // device picks up whatever is current.
            for attempt in 0..2 {
                if out.is_none() {
                    out = OutputStream::try_default().ok();
                }
                match &out {
                    Some((_, handle)) => match handle.play_raw(src.clone()) {
                        Ok(()) => break,
                        Err(e) => {
                            eprintln!("audio: play failed (attempt {attempt}): {e}");
                            out = None;
                        }
                    },
                    None => eprintln!("audio: no output device"),
                }
            }
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `secs` seconds of mono at 1 kHz, each sample its own index / 10,000.
    fn ramp(secs: usize) -> Buffer {
        Buffer {
            samples: Arc::new((0..secs * 1000).map(|i| i as f32 / 10_000.0).collect()),
            channels: 1,
            rate: 1000,
        }
    }

    #[test]
    fn peaks_of_a_range() {
        let b = ramp(1);
        // Four frames in two pairs: each pair is the extremes of two.
        assert_eq!(b.peaks_between(100, 104, 2), [0.01, 0.0101, 0.0102, 0.0103]);
        // More pairs than frames: one per frame, low and high the same.
        assert_eq!(b.peaks_between(10, 12, 50), [0.001, 0.001, 0.0011, 0.0011]);
        // Past the end is cut short, and an empty range is empty.
        assert_eq!(b.peaks_between(999, 5000, 9).len(), 2);
        assert!(b.peaks_between(5000, 6000, 9).is_empty());
        assert_eq!(b.peaks(10), b.peaks_between(0, 1000, 10));
    }

    #[test]
    fn a_loop_past_the_end_is_the_whole_sample() {
        let buf = ramp(1);
        let voice = Arc::new(Voice {
            alive: AtomicBool::new(true),
            pos: AtomicU64::new(998),
            loop_on: AtomicBool::new(false),
            loop_start: AtomicU64::new(0),
            loop_end: AtomicU64::new(0),
        });
        apply_loop(&voice, &buf, Some((0.0, 1e6)));
        let mut src = BufSource {
            buf,
            voice,
            global: Arc::new(Global {
                playing: AtomicBool::new(true),
                volume: AtomicU32::new(1.0f32.to_bits()),
            }),
            chan: 0,
            cur: None,
        };
        // Last frame, then straight to the first: nothing lost or added.
        let got: Vec<f32> = src.by_ref().take(4).collect();
        assert_eq!(got, [0.0998, 0.0999, 0.0, 0.0001]);
        assert!(src.global.playing.load(Relaxed));
    }

    #[test]
    fn switching_to_a_shorter_sample() {
        let p = Player::new();
        p.load(0, ramp(10)).unwrap();
        p.load(1, ramp(5)).unwrap();
        let at = |secs: f64, region: Option<(f64, f64)>| {
            p.select(0).unwrap();
            p.set_loop(region).unwrap();
            p.seek(secs).unwrap();
            let ok = p.select(1).is_ok();
            assert_eq!(p.status().unwrap().slot, ok as usize);
            p.seek(0.0).unwrap();
            ok
        };
        assert!(at(2.0, None));
        assert!(!at(7.0, None), "nothing there");
        assert!(at(7.0, Some((4.0, 8.0))), "wraps to the loop's start");
        assert!(!at(7.0, Some((6.0, 8.0))), "loop wholly past the end");
        assert!(at(10.0, None), "both finished");
    }

    #[test]
    fn slots_load_separately() {
        let p = Player::new();
        let st = || p.status().unwrap();

        // Either can be first, and the first is the one heard.
        p.load(1, ramp(10)).unwrap();
        assert_eq!((st().slot, st().loaded), (1, [false, true]));

        // Loading the one not heard changes nothing else.
        p.set_loop(Some((4.0, 6.0))).unwrap();
        p.seek(5.0).unwrap();
        p.load(0, ramp(8)).unwrap();
        let s = st();
        assert_eq!((s.slot, s.loaded, s.position), (1, [true, true], 5.0));
        assert_eq!(s.looping, Some((4.0, 6.0)));

        // Nor does replacing A empty B, or lose the place when A is heard.
        p.select(0).unwrap();
        p.load(0, ramp(9)).unwrap();
        let s = st();
        assert_eq!((s.slot, s.loaded, s.position), (0, [true, true], 5.0));
        assert_eq!((s.looping, s.duration), (Some((4.0, 6.0)), 9.0));

        // Too short for this point: the loop's start, or else the beginning.
        p.load(0, ramp(5)).unwrap();
        assert_eq!(st().position, 4.0);
        p.load(0, ramp(3)).unwrap();
        assert_eq!(st().position, 0.0);

        // Emptying the one heard hands over to the other.
        p.unload(0).unwrap();
        assert_eq!((st().slot, st().loaded), (1, [false, true]));
        assert_eq!(st().looping, Some((4.0, 6.0)));

        // On its own again, a new sample starts afresh.
        p.seek(5.0).unwrap();
        p.load(1, ramp(10)).unwrap();
        assert_eq!((st().position, st().looping), (0.0, None));
        p.unload(1).unwrap();
        assert_eq!((st().loaded, st().duration), ([false, false], 0.0));
        assert!(p.play().is_err());
    }
}
