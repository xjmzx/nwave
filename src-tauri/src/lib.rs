mod key;
pub mod player;

use player::{Bounced, Player, Status};
use serde::Serialize;
use std::path::{Path, PathBuf};
use tauri::State;

/// Extensions the browser lists. Opus is absent on purpose: the decoder set
/// (symphonia) has no Opus decoder.
const AUDIO_EXTS: &[&str] = &["flac", "mp3", "m4a", "aac", "wav", "ogg", "aiff", "aif"];

/// How many (min, max) pairs the waveform overview is drawn from.
const PEAKS: usize = 2000;

#[derive(Serialize)]
struct Entry {
    name: String,
    path: String,
    is_dir: bool,
    size: u64,
}

fn is_audio(p: &Path) -> bool {
    p.extension()
        .and_then(|e| e.to_str())
        .map(|e| AUDIO_EXTS.contains(&e.to_ascii_lowercase().as_str()))
        .unwrap_or(false)
}

/// One folder's sub-folders and audio files; folders first, then by name.
#[tauri::command]
fn list_dir(dir: String) -> Result<Vec<Entry>, String> {
    let mut out = Vec::new();
    for e in std::fs::read_dir(&dir).map_err(|e| format!("{dir}: {e}"))? {
        let Ok(e) = e else { continue };
        let name = e.file_name().to_string_lossy().into_owned();
        if name.starts_with('.') {
            continue;
        }
        let path = e.path();
        // Follows symlinks, so a linked library folder still lists.
        let Ok(meta) = std::fs::metadata(&path) else {
            continue;
        };
        let is_dir = meta.is_dir();
        if !is_dir && !is_audio(&path) {
            continue;
        }
        out.push(Entry {
            name,
            path: path.to_string_lossy().into_owned(),
            is_dir,
            size: if is_dir { 0 } else { meta.len() },
        });
    }
    out.sort_by(|a, b| {
        b.is_dir
            .cmp(&a.is_dir)
            .then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase()))
    });
    Ok(out)
}

#[derive(Serialize)]
struct Loaded {
    duration: f64,
    sample_rate: u32,
    channels: u16,
    /// Flat (min, max) pairs; see `Buffer::peaks`.
    peaks: Vec<f32>,
}

/// Decode `path` into slot 0 (A) or 1 (B). Decoding a long file takes a
/// moment, so it runs off the main thread.
#[tauri::command]
async fn audio_load(
    player: State<'_, Player>,
    slot: usize,
    path: String,
) -> Result<Loaded, String> {
    let buf = tauri::async_runtime::spawn_blocking(move || player::decode(Path::new(&path)))
        .await
        .map_err(|e| e.to_string())??;
    let loaded = Loaded {
        duration: buf.duration(),
        sample_rate: buf.rate(),
        channels: buf.channels(),
        peaks: buf.peaks(PEAKS),
    };
    player.load(slot, buf)?;
    Ok(loaded)
}

/// Empty slot 0 (A) or 1 (B).
#[tauri::command]
fn audio_unload(player: State<Player>, slot: usize) -> Result<(), String> {
    player.unload(slot)
}

#[derive(Serialize)]
struct Detail {
    /// Seconds actually covered, on whole frames.
    start: f64,
    end: f64,
    /// One pair per frame: the samples themselves.
    exact: bool,
    peaks: Vec<f32>,
}

/// Peaks for part of a slot, so a zoomed view shows detail the overview does
/// not hold. At most `n` pairs.
#[tauri::command]
async fn audio_peaks(
    player: State<'_, Player>,
    slot: usize,
    start: f64,
    end: f64,
    n: usize,
) -> Result<Detail, String> {
    let buf = player.buffer(slot)?;
    let n = n.min(20_000);
    tauri::async_runtime::spawn_blocking(move || {
        let rate = buf.rate() as f64;
        let from = ((start.max(0.0) * rate).floor() as u64).min(buf.frames());
        let to = ((end.max(0.0) * rate).ceil() as u64).clamp(from, buf.frames());
        Detail {
            start: from as f64 / rate,
            end: to as f64 / rate,
            exact: to - from <= n as u64,
            peaks: buf.peaks_between(from as usize, to as usize, n),
        }
    })
    .await
    .map_err(|e| e.to_string())
}

/// Back to the beginning, playing or not; with both loaded, hear both.
#[tauri::command]
fn audio_cue(player: State<Player>) -> Result<(), String> {
    player.cue()
}

/// Fade between A (0) and B (1).
#[tauri::command]
fn audio_set_mix(player: State<Player>, mix: f32) -> Result<(), String> {
    player.set_mix(mix)
}

#[derive(Serialize)]
struct Saved {
    /// Where it went, with the `.wav` added if it was missing.
    path: String,
    #[serde(flatten)]
    bounced: Bounced,
}

/// Write what is heard to a 24-bit WAV at `path`, which must not be one of
/// `sources`, the files it is made from.
#[tauri::command]
async fn audio_bounce(
    player: State<'_, Player>,
    path: String,
    sources: Vec<String>,
) -> Result<Saved, String> {
    let bounce = player.bounce()?;
    tauri::async_runtime::spawn_blocking(move || {
        let mut path = PathBuf::from(path);
        if !path
            .extension()
            .is_some_and(|e| e.eq_ignore_ascii_case("wav"))
        {
            path.as_mut_os_string().push(".wav");
            // The save dialog asked about the name without it.
            if path.exists() {
                return Err(format!("{} already exists", path.display()));
            }
        }
        // By what they are on disk, so a link to a source counts too.
        if let Ok(to) = path.canonicalize() {
            if sources
                .iter()
                .any(|s| Path::new(s).canonicalize().is_ok_and(|s| s == to))
            {
                return Err("That is one of the loaded samples: choose another name".into());
            }
        }
        let bounced = bounce.write(&path)?;
        Ok(Saved {
            path: path.to_string_lossy().into_owned(),
            bounced,
        })
    })
    .await
    .map_err(|e| e.to_string())?
}

#[tauri::command]
fn audio_play(player: State<Player>) -> Result<(), String> {
    player.play()
}

#[tauri::command]
fn audio_pause(player: State<Player>) {
    player.pause()
}

#[tauri::command]
fn audio_seek(player: State<Player>, secs: f64) -> Result<(), String> {
    player.seek(secs)
}

/// Both bounds loop that region; either missing clears the loop.
#[tauri::command]
fn audio_set_loop(
    player: State<Player>,
    start: Option<f64>,
    end: Option<f64>,
) -> Result<(), String> {
    player.set_loop(start.zip(end))
}

#[tauri::command]
fn audio_set_volume(player: State<Player>, volume: f32) {
    player.set_volume(volume)
}

#[tauri::command]
fn audio_select(player: State<Player>, slot: usize) -> Result<(), String> {
    player.select(slot)
}

#[tauri::command]
fn audio_status(player: State<Player>) -> Result<Status, String> {
    player.status()
}

#[derive(Serialize)]
struct KeyInfo {
    /// The public half; the secret never comes back out of Rust.
    npub: Option<String>,
    /// This is a dev build, with a key of its own.
    dev: bool,
}

/// Keychain calls can wait on the system asking to unlock it, so they run off
/// the main thread.
async fn keychain(
    f: impl FnOnce() -> Result<Option<nostr::PublicKey>, String> + Send + 'static,
) -> Result<KeyInfo, String> {
    use nostr::ToBech32;
    let held = tauri::async_runtime::spawn_blocking(f)
        .await
        .map_err(|e| e.to_string())??;
    Ok(KeyInfo {
        npub: held
            .map(|pk| pk.to_bech32())
            .transpose()
            .map_err(|e| e.to_string())?,
        dev: key::DEV,
    })
}

#[tauri::command]
async fn key_show() -> Result<KeyInfo, String> {
    keychain(|| Ok(key::load()?.map(|k| k.public_key()))).await
}

/// Store a pasted key. What comes back was read from the keychain.
#[tauri::command]
async fn key_store(secret: String) -> Result<KeyInfo, String> {
    keychain(move || key::store(&secret).map(Some)).await
}

#[tauri::command]
async fn key_clear() -> Result<KeyInfo, String> {
    keychain(|| key::clear().map(|()| None)).await
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .manage(Player::new())
        .invoke_handler(tauri::generate_handler![
            list_dir,
            audio_load,
            audio_unload,
            audio_peaks,
            audio_bounce,
            audio_play,
            audio_cue,
            audio_set_mix,
            audio_pause,
            audio_seek,
            audio_set_loop,
            audio_set_volume,
            audio_select,
            audio_status,
            key_show,
            key_store,
            key_clear
        ])
        .run(tauri::generate_context!())
        .expect("error while running tauri application");
}
