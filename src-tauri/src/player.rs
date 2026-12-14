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

    /// One sample. Mono is the same in every channel; a channel the file does
    /// not have is silent.
    fn sample(&self, frame: u64, chan: u16) -> f32 {
        let chan = match self.channels {
            1 => 0,
            n if chan < n => chan,
            _ => return 0.0,
        };
        self.samples[frame as usize * self.channels as usize + chan as usize]
    }

    /// Between two frames, for a sample at another rate than the leader's.
    fn sample_at(&self, x: f64, chan: u16) -> f32 {
        let i = x as u64;
        let a = self.sample(i, chan);
        let part = (x - i as f64) as f32;
        if part == 0.0 {
            return a;
        }
        a + (self.sample((i + 1).min(self.frames() - 1), chan) - a) * part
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
    /// How much of each slot is heard, f32 bits: 0 is A alone, 1 is B alone,
    /// between them both.
    mix: AtomicU32,
}

impl Global {
    /// Playing at full level.
    fn full(mix: f32) -> Arc<Self> {
        Arc::new(Global {
            playing: AtomicBool::new(true),
            volume: AtomicU32::new(1.0f32.to_bits()),
            mix: AtomicU32::new(mix.to_bits()),
        })
    }
}

/// How quickly a change of mix is followed, in seconds. Long enough not to
/// click, short enough that a switch still feels immediate.
const MIX_EASE: f32 = 0.005;

/// State of one voice: one slot leading, with the other read in step with it.
/// Positions and loop bounds are in the leader's frames. Switching A/B or loading a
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

/// One frame about to be played.
#[derive(Clone, Copy)]
struct Frame {
    lead: u64,
    /// Where the other sample is at this moment, in its own frames.
    other: Option<f64>,
    gain: [f32; 2],
}

/// What the output thread pulls samples from. Never ends while its voice is
/// alive: paused is silence, so the device stays open and resume is instant.
///
/// Both samples are read from the one position, so they cannot drift apart.
#[derive(Clone)]
struct BufSource {
    lead: Buffer,
    other: Option<Buffer>,
    /// The leader is B, so a mix of 1 is all leader.
    lead_is_b: bool,
    channels: u16,
    voice: Arc<Voice>,
    global: Arc<Global>,
    /// The mix as heard, following the one asked for.
    mix: f32,
    /// Channel within the current frame.
    chan: u16,
    /// Frame being emitted; `None` is silence.
    cur: Option<Frame>,
}

impl Voice {
    fn new(pos: u64, lead: &Buffer, region: Option<(f64, f64)>) -> Arc<Self> {
        let voice = Arc::new(Voice {
            alive: AtomicBool::new(true),
            pos: AtomicU64::new(pos),
            loop_on: AtomicBool::new(false),
            loop_start: AtomicU64::new(0),
            loop_end: AtomicU64::new(0),
        });
        apply_loop(&voice, lead, region);
        voice
    }
}

impl Iterator for BufSource {
    type Item = f32;

    fn next(&mut self) -> Option<f32> {
        if !self.voice.alive.load(Relaxed) {
            return None;
        }
        if self.chan == 0 {
            self.follow_mix();
            self.cur = self.next_frame().map(|f| self.frame(f));
        }
        let s = match self.cur {
            Some(f) => {
                let mut s = 0.0;
                if f.gain[0] > 0.0 {
                    s += self.lead.sample(f.lead, self.chan) * f.gain[0];
                }
                if let (Some(b), Some(x)) = (&self.other, f.other) {
                    s += b.sample_at(x, self.chan) * f.gain[1];
                }
                s * f32::from_bits(self.global.volume.load(Relaxed))
            }
            None => 0.0,
        };
        self.chan = (self.chan + 1) % self.channels;
        Some(s)
    }
}

impl BufSource {
    fn new(
        lead: Buffer,
        other: Option<Buffer>,
        lead_is_b: bool,
        voice: Arc<Voice>,
        global: Arc<Global>,
        mix: f32,
    ) -> Self {
        BufSource {
            channels: lead.channels.max(other.as_ref().map_or(0, |b| b.channels)),
            lead,
            other,
            lead_is_b,
            voice,
            global,
            mix,
            chan: 0,
            cur: None,
        }
    }

    fn follow_mix(&mut self) {
        let want = f32::from_bits(self.global.mix.load(Relaxed));
        let gap = want - self.mix;
        if gap == 0.0 {
            return;
        }
        if gap.abs() < 0.0005 || !self.global.playing.load(Relaxed) {
            self.mix = want;
        } else {
            self.mix += gap / (self.lead.rate as f32 * MIX_EASE).max(1.0);
        }
    }

    /// The two levels add up to one, so samples that do not clip alone do not
    /// clip together.
    fn frame(&self, lead: u64) -> Frame {
        let m = if self.lead_is_b {
            1.0 - self.mix
        } else {
            self.mix
        };
        let gain = [1.0 - m, m];
        let other = if m > 0.0 { self.other_at(lead) } else { None };
        Frame { lead, other, gain }
    }

    /// Where the other sample is when the leader is at `lead`: the same point
    /// in time. Past its end it repeats along with the loop, so two bars fill
    /// four; with no loop it has simply finished.
    fn other_at(&self, lead: u64) -> Option<f64> {
        let b = self.other.as_ref()?;
        let ratio = b.rate as f64 / self.lead.rate as f64;
        let looping = self
            .voice
            .loop_on
            .load(Relaxed)
            .then(|| self.voice.loop_start.load(Relaxed) as f64 * ratio);
        repeat(lead as f64 * ratio, b.frames() as f64, looping)
    }

    fn next_frame(&mut self) -> Option<u64> {
        if !self.global.playing.load(Relaxed) {
            return None;
        }
        let frames = self.lead.frames();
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

/// `x` within something `len` long. Past the end it goes round between the
/// loop's start and the end; `None` if there is no loop, or nothing in it.
fn repeat(x: f64, len: f64, loop_start: Option<f64>) -> Option<f64> {
    if x < len {
        return Some(x);
    }
    let start = loop_start.filter(|s| *s < len)?;
    Some(start + (x - start) % (len - start))
}

impl Source for BufSource {
    fn current_frame_len(&self) -> Option<usize> {
        None
    }
    fn channels(&self) -> u16 {
        self.channels
    }
    fn sample_rate(&self) -> u32 {
        self.lead.rate
    }
    fn total_duration(&self) -> Option<Duration> {
        None
    }
}

struct Inner {
    slots: [Option<Buffer>; 2],
    /// The slot that leads: its position, loop and length count. The one
    /// heard, or A when both are.
    active: usize,
    voice: Option<Arc<Voice>>,
    /// The loop region in seconds, kept so it survives an A/B switch between
    /// buffers of different sample rates.
    loop_secs: Option<(f64, f64)>,
    /// The silent slot changed since the voice started, which has the old one.
    stale: bool,
}

#[derive(Clone, Debug, serde::Serialize)]
pub struct Status {
    /// Seconds into the active buffer.
    pub position: f64,
    pub duration: f64,
    pub playing: bool,
    /// The slot that leads: 0 = A, 1 = B. A, when both are heard.
    pub slot: usize,
    /// 0 is A alone, 1 is B alone, between them both.
    pub mix: f32,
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
                mix: AtomicU32::new(0.0f32.to_bits()),
            }),
            inner: Mutex::new(Inner {
                slots: [None, None],
                active: 0,
                voice: None,
                loop_secs: None,
                stale: false,
            }),
        }
    }

    /// Put a decoded file in a slot, leaving the other slot alone. With the
    /// other one empty this is "open a new sample": it stops playback, drops
    /// the loop and starts from the beginning. With both in use the loop and
    /// transport stay, and a sample replaced while it is being heard gives way
    /// to the new one at the same point.
    pub fn load(&self, slot: usize, buf: Buffer) -> Result<(), String> {
        let mut g = self.inner.lock().map_err(|e| e.to_string())?;
        if slot > 1 {
            return Err("no such slot".into());
        }
        if g.slots[1 - slot].is_none() {
            self.global.playing.store(false, Relaxed);
            Self::retire(&mut g);
            g.slots[slot] = Some(buf);
            g.active = slot;
            g.loop_secs = None;
            self.set_mix_level(slot as f32);
            return self.start_voice(&mut g, 0.0, slot as f32);
        }
        if !self.heard(slot) {
            g.slots[slot] = Some(buf);
            g.stale = true;
            return Ok(());
        }
        let mut t = Self::retire(&mut g);
        g.slots[slot] = Some(buf);
        if g.active == slot {
            t = Self::landing(&g, t);
        }
        self.start_voice(&mut g, t, self.mix())
    }

    /// Empty a slot. If it was being heard, the other one takes over.
    pub fn unload(&self, slot: usize) -> Result<(), String> {
        let mut g = self.inner.lock().map_err(|e| e.to_string())?;
        if slot > 1 {
            return Err("no such slot".into());
        }
        if g.slots[1 - slot].is_none() {
            self.global.playing.store(false, Relaxed);
            Self::retire(&mut g);
            g.slots[slot] = None;
            g.loop_secs = None;
            return Ok(());
        }
        if !self.heard(slot) {
            g.slots[slot] = None;
            g.stale = true;
            return Ok(());
        }
        let mut t = Self::retire(&mut g);
        g.slots[slot] = None;
        if g.active == slot {
            g.active = 1 - slot;
            t = Self::landing(&g, t);
        }
        let only = (1 - slot) as f32;
        self.set_mix_level(only);
        self.start_voice(&mut g, t, only)
    }

    /// Where to carry on in the leading buffer after `t` in another: the same
    /// point, or if it is too short for that, where it has got to by repeating
    /// within the loop, or else the beginning.
    fn landing(g: &Inner, t: f64) -> f64 {
        let dur = g.slots[g.active].as_ref().map_or(0.0, Buffer::duration);
        repeat(t, dur, g.loop_secs.map(|(start, _)| start)).unwrap_or(0.0)
    }

    fn mix(&self) -> f32 {
        f32::from_bits(self.global.mix.load(Relaxed))
    }

    fn set_mix_level(&self, m: f32) {
        self.global.mix.store(m.to_bits(), Relaxed);
    }

    /// Whether any of `slot` is in the mix.
    fn heard(&self, slot: usize) -> bool {
        self.mix() != (1 - slot) as f32
    }

    /// Hear one slot alone, at the same point in time, keeping the transport
    /// state — the A/B comparison.
    pub fn select(&self, slot: usize) -> Result<(), String> {
        let mut g = self.inner.lock().map_err(|e| e.to_string())?;
        if slot > 1 || g.slots[slot].is_none() {
            return Err("nothing loaded there".into());
        }
        self.lead(&mut g, slot, slot as f32)
    }

    /// Fade between A (0) and B (1). Anywhere between, both are heard in step
    /// and B follows A.
    pub fn set_mix(&self, mix: f32) -> Result<(), String> {
        if !mix.is_finite() {
            return Err("not a mix".into());
        }
        if mix <= 0.0 {
            return self.select(0);
        }
        if mix >= 1.0 {
            return self.select(1);
        }
        let mut g = self.inner.lock().map_err(|e| e.to_string())?;
        if g.slots.iter().any(Option::is_none) {
            return Err("load both A and B first".into());
        }
        self.lead(&mut g, 0, mix)
    }

    /// Go to the beginning, playing on if it was playing and waiting there if
    /// not. With both loaded, both are heard from there.
    pub fn cue(&self) -> Result<(), String> {
        let mut g = self.inner.lock().map_err(|e| e.to_string())?;
        if g.slots.iter().any(Option::is_none) {
            if let Some(v) = &g.voice {
                v.pos.store(0, Relaxed);
            }
            return Ok(());
        }
        let mut mix = self.mix();
        if mix <= 0.0 || mix >= 1.0 {
            mix = 0.5;
        }
        Self::retire(&mut g);
        g.active = 0;
        self.set_mix_level(mix);
        self.start_voice(&mut g, 0.0, mix)
    }

    /// Set the mix with `slot` leading, changing voice only if it has to.
    fn lead(&self, g: &mut Inner, slot: usize, mix: f32) -> Result<(), String> {
        let both = mix > 0.0 && mix < 1.0;
        if slot == g.active && !(both && g.stale) {
            self.set_mix_level(mix);
            return Ok(());
        }
        let from = self.mix();
        if slot == g.active {
            self.set_mix_level(mix);
            let t = Self::retire(g);
            return self.start_voice(g, t, from);
        }
        // A shorter sample may have nothing at this point. Refuse and play on:
        // switching would run straight off its end and stop. Sitting at the
        // end of the current one is fine, both are simply finished.
        let t = Self::position(g);
        let dur = |i: usize| g.slots[i].as_ref().map_or(0.0, Buffer::duration);
        let start = g.loop_secs.map(|(start, _)| start);
        if repeat(t, dur(slot), start).is_none() && t < dur(g.active) {
            return Err(format!(
                "{} is shorter and has nothing at this point",
                ["A", "B"][slot]
            ));
        }
        self.set_mix_level(mix);
        let mut t = Self::retire(g);
        g.active = slot;
        if g.loop_secs.is_some() {
            t = Self::landing(g, t);
        }
        self.start_voice(g, t, from)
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

    /// What is heard now, ready to write to a file: one pass of the loop, or
    /// the whole of the leading sample if nothing is looping. The level is
    /// left out. Playback is not disturbed, and nothing done to it afterwards
    /// changes the bounce.
    pub fn bounce(&self) -> Result<Bounce, String> {
        let g = self.inner.lock().map_err(|e| e.to_string())?;
        let lead = g.slots[g.active].clone().ok_or("nothing loaded")?;
        let mix = self.mix();
        // One sample alone is only itself: its own channels, at any rate.
        let other = (mix > 0.0 && mix < 1.0)
            .then(|| g.slots[1 - g.active].clone())
            .flatten();
        if let Some(b) = &other {
            if b.rate != lead.rate {
                return Err(format!(
                    "A is {} Hz and B is {} Hz: they need the same sample rate to be bounced together",
                    lead.rate, b.rate
                ));
            }
        }
        let (from, to) = g.loop_secs.map_or((0, lead.frames()), |(start, end)| {
            (to_frames(start, &lead), to_frames(end, &lead))
        });
        if from >= to {
            return Err("the loop is past the end of this sample".into());
        }
        let voice = Voice::new(from, &lead, g.loop_secs);
        Ok(Bounce {
            src: BufSource::new(lead, other, g.active == 1, voice, Global::full(mix), mix),
            frames: to - from,
        })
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
            mix: self.mix(),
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

    /// Stop the current voice, and say where it had got to. Stopped first and
    /// read second, so that the next one starts where this one left off.
    fn retire(g: &mut Inner) -> f64 {
        if let Some(v) = &g.voice {
            v.alive.store(false, Relaxed);
        }
        let t = Self::position(g);
        g.voice = None;
        t
    }

    /// Start a voice on the leading slot at `secs`, easing from the mix `from`
    /// to the one now set.
    fn start_voice(&self, g: &mut Inner, secs: f64, from: f32) -> Result<(), String> {
        Self::retire(g);
        g.stale = false;
        let Some(lead) = g.slots[g.active].clone() else {
            return Ok(());
        };
        let other = g.slots[1 - g.active].clone();
        let voice = Voice::new(to_frames(secs, &lead), &lead, g.loop_secs);
        g.voice = Some(voice.clone());
        self.tx
            .lock()
            .map_err(|e| e.to_string())?
            .send(BufSource::new(
                lead,
                other,
                g.active == 1,
                voice,
                self.global.clone(),
                from,
            ))
            .map_err(|_| "audio output thread has stopped".to_string())
    }
}

/// A bounce ready to be written. It is the source the output would be given,
/// read into a file instead, so the two cannot sound different.
pub struct Bounce {
    src: BufSource,
    frames: u64,
}

#[derive(Debug, serde::Serialize)]
pub struct Bounced {
    pub duration: f64,
    /// The loudest sample; over 1 was cut off at 1.
    pub peak: f32,
}

impl Bounce {
    /// Write a 24-bit WAV. It is built beside `path` and then moved there, so
    /// a failure part-way leaves whatever was there before.
    pub fn write(self, path: &Path) -> Result<Bounced, String> {
        let mut part = path.as_os_str().to_owned();
        part.push(".part");
        let part = Path::new(&part);
        let done = self.write_to(part).and_then(|b| {
            std::fs::rename(part, path)
                .map(|()| b)
                .map_err(|e| e.to_string())
        });
        if done.is_err() {
            let _ = std::fs::remove_file(part);
        }
        done.map_err(|e| format!("cannot write the bounce: {e}"))
    }

    fn write_to(self, path: &Path) -> Result<Bounced, String> {
        const FULL: f32 = 8_388_608.0; // 2^23
        let Bounce { src, frames } = self;
        let (channels, rate) = (src.channels, src.lead.rate);
        let spec = hound::WavSpec {
            channels,
            sample_rate: rate,
            bits_per_sample: 24,
            sample_format: hound::SampleFormat::Int,
        };
        let mut out = hound::WavWriter::create(path, spec).map_err(|e| e.to_string())?;
        let mut peak = 0.0f32;
        for s in src.take(frames as usize * channels as usize) {
            peak = peak.max(s.abs());
            let v = (s * FULL).round().clamp(-FULL, FULL - 1.0) as i32;
            out.write_sample(v).map_err(|e| e.to_string())?;
        }
        out.finalize().map_err(|e| e.to_string())?;
        Ok(Bounced {
            duration: frames as f64 / rate as f64,
            peak,
        })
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

    /// A source playing from `pos`, with A leading.
    fn source(
        a: Buffer,
        b: Option<Buffer>,
        mix: f32,
        pos: u64,
        l: Option<(f64, f64)>,
    ) -> BufSource {
        let voice = Voice::new(pos, &a, l);
        BufSource::new(a, b, false, voice, Global::full(mix), mix)
    }

    fn flat(value: f32, frames: usize, channels: u16, rate: u32) -> Buffer {
        Buffer {
            samples: Arc::new(vec![value; frames * channels as usize]),
            channels,
            rate,
        }
    }

    fn near(got: &[f32], want: &[f32]) {
        assert_eq!(got.len(), want.len());
        for (g, w) in got.iter().zip(want) {
            assert!((g - w).abs() < 1e-5, "{got:?} is not {want:?}");
        }
    }

    #[test]
    fn a_loop_past_the_end_is_the_whole_sample() {
        let mut src = source(ramp(1), None, 0.0, 998, Some((0.0, 1e6)));
        // Last frame, then straight to the first: nothing lost or added.
        let got: Vec<f32> = src.by_ref().take(4).collect();
        assert_eq!(got, [0.0998, 0.0999, 0.0, 0.0001]);
        assert!(src.global.playing.load(Relaxed));
    }

    #[test]
    fn both_are_read_in_step() {
        let take = |s: BufSource, n: usize| s.take(n).collect::<Vec<f32>>();
        // The same sample twice is that sample, at any mix, round the loop too.
        let twice = source(ramp(1), Some(ramp(1)), 0.3, 998, Some((0.0, 1e6)));
        near(&take(twice, 4), &[0.0998, 0.0999, 0.0, 0.0001]);

        // At either end only one is heard, exactly.
        let a = || flat(0.5, 1000, 1, 1000);
        let end = |m| take(source(a(), Some(ramp(1)), m, 10, None), 2);
        assert_eq!(end(0.0), [0.5, 0.5]);
        assert_eq!(end(1.0), [0.001, 0.0011]);

        // A B half as long fills the loop by repeating, and does not if there
        // is no loop.
        let half = |l| {
            take(
                source(flat(0.0, 2000, 1, 1000), Some(ramp(1)), 0.5, 999, l),
                3,
            )
        };
        near(&half(Some((0.0, 1e6))), &[0.04995, 0.0, 0.00005]);
        near(&half(None), &[0.04995, 0.0, 0.0]);

        // Another rate: the same point in time, not the same frame number.
        let mut fast = ramp(2);
        fast.rate = 2000;
        let s = source(flat(0.0, 1000, 1, 1000), Some(fast), 0.5, 100, None);
        near(&take(s, 2), &[0.01, 0.0101]);

        // Mono beside stereo is heard on both sides.
        let s = source(
            flat(0.2, 100, 2, 1000),
            Some(flat(0.4, 100, 1, 1000)),
            0.5,
            0,
            None,
        );
        assert_eq!(s.channels, 2);
        near(&take(s, 2), &[0.3, 0.3]);
    }

    #[test]
    fn the_mix_eases_and_never_clips() {
        let s = source(
            flat(1.0, 48000, 1, 48000),
            Some(flat(-1.0, 48000, 1, 48000)),
            0.0,
            0,
            None,
        );
        s.global.mix.store(1.0f32.to_bits(), Relaxed);
        let got: Vec<f32> = s.take(4800).collect();
        assert!(got.windows(2).all(|w| (w[1] - w[0]).abs() < 0.01), "a jump");
        assert_eq!(*got.last().unwrap(), -1.0);
        let s = source(
            flat(1.0, 100, 1, 1000),
            Some(flat(1.0, 100, 1, 1000)),
            0.5,
            0,
            None,
        );
        assert!(s.take(50).all(|v| v <= 1.0));
    }

    #[test]
    fn cue_plays_both() {
        let p = Player::new();
        p.set_volume(0.0);
        let st = || p.status().unwrap();
        assert!(p.set_mix(0.5).is_err());

        // One sample: back to the beginning, and still paused.
        p.load(0, ramp(10)).unwrap();
        p.seek(3.0).unwrap();
        p.cue().unwrap();
        assert_eq!((st().position, st().playing, st().mix), (0.0, false, 0.0));

        // Two: both in the mix, A leading, whichever was heard before. Still
        // paused, until play; and playing on if it was playing.
        p.load(1, ramp(4)).unwrap();
        p.select(1).unwrap();
        assert_eq!((st().slot, st().mix), (1, 1.0));
        p.cue().unwrap();
        assert_eq!((st().slot, st().mix, st().playing), (0, 0.5, false));
        assert_eq!(st().duration, 10.0);
        p.play().unwrap();
        p.cue().unwrap();
        assert!(st().playing);
        p.pause();

        // A mix already chosen is kept; the ends are one sample alone.
        p.set_mix(0.2).unwrap();
        p.cue().unwrap();
        p.pause();
        assert_eq!(st().mix, 0.2);
        p.set_loop(Some((0.0, 1e6))).unwrap();
        p.seek(9.0).unwrap();
        p.set_mix(1.0).unwrap();
        // Nine seconds in, the four-second B is a second into its third time.
        assert_eq!((st().slot, st().position), (1, 1.0));
        p.set_mix(0.5).unwrap();
        assert_eq!((st().slot, st().mix), (0, 0.5));

        // Emptying one leaves the other alone in the mix.
        p.unload(0).unwrap();
        assert_eq!((st().slot, st().mix), (1, 1.0));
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

    /// Bounce `p` to a scratch file and read it back.
    fn bounced(p: &Player, name: &str) -> (Bounced, Buffer) {
        let path = std::env::temp_dir().join(format!("nwave-{}-{name}.wav", std::process::id()));
        let done = p.bounce().unwrap().write(&path).unwrap();
        let back = decode(&path).unwrap();
        std::fs::remove_file(&path).unwrap();
        (done, back)
    }

    #[test]
    fn a_bounce_is_what_is_heard() {
        let p = Player::new();
        assert!(p.bounce().is_err(), "nothing loaded");

        // One sample, not looping: all of it, whatever the level is.
        p.load(0, ramp(4)).unwrap();
        p.set_volume(0.1);
        let (done, back) = bounced(&p, "whole");
        assert_eq!((back.channels, back.rate, back.frames()), (1, 1000, 4000));
        assert_eq!(done.duration, 4.0);
        near(&back.samples, &ramp(4).samples);

        // Both, round one pass of the loop: sample for sample what the output
        // is given, the shorter B repeating. The place and transport stay.
        p.load(1, ramp(1)).unwrap();
        p.set_mix(0.25).unwrap();
        p.set_loop(Some((0.5, 3.0))).unwrap();
        p.seek(2.0).unwrap();
        let (done, back) = bounced(&p, "loop");
        let heard: Vec<f32> = source(ramp(4), Some(ramp(1)), 0.25, 500, Some((0.5, 3.0)))
            .take(2500)
            .collect();
        near(&back.samples, &heard);
        assert!((done.peak - heard.iter().fold(0.0, |m: f32, s| m.max(*s))).abs() < 1e-6);
        let st = p.status().unwrap();
        assert_eq!((st.position, st.playing), (2.0, false));

        // Past the end of the sample there is nothing to write.
        p.set_loop(Some((5.0, 6.0))).unwrap();
        assert!(p.bounce().is_err());
    }

    #[test]
    fn a_bounce_needs_one_rate() {
        let p = Player::new();
        p.load(0, flat(0.5, 1000, 1, 1000)).unwrap();
        p.load(1, flat(0.5, 2000, 2, 2000)).unwrap();
        p.set_mix(0.5).unwrap();
        assert!(p.bounce().err().unwrap().contains("same sample rate"));
        // Alone, each bounces as itself.
        p.select(1).unwrap();
        let (_, back) = bounced(&p, "alone");
        assert_eq!((back.channels, back.rate, back.frames()), (2, 2000, 2000));
    }

    #[test]
    fn a_bounce_is_cut_off_not_wrapped_round() {
        let p = Player::new();
        p.load(0, flat(1.5, 100, 1, 1000)).unwrap();
        let (done, back) = bounced(&p, "hot");
        assert_eq!(done.peak, 1.5);
        assert!(back.samples.iter().all(|s| *s > 0.99));
    }
}
