import { invoke } from "@tauri-apps/api/core";

export interface Entry {
  name: string;
  path: string;
  is_dir: boolean;
  size: number;
}

export interface Loaded {
  duration: number;
  sample_rate: number;
  channels: number;
  /** Flat (min, max) pairs across the file, mono. */
  peaks: number[];
}

/** Peaks for part of a sample, on whole frames. */
export interface Detail {
  start: number;
  end: number;
  /** One pair per frame: the samples themselves. */
  exact: boolean;
  peaks: number[];
}

export type Slot = 0 | 1;

export interface Status {
  position: number;
  duration: number;
  playing: boolean;
  /** The slot whose position and length these are; A when both are heard. */
  slot: Slot;
  /** 0 is A alone, 1 is B alone, between them both. */
  mix: number;
  loaded: [boolean, boolean];
  looping: [number, number] | null;
  volume: number;
}

export interface Bounced {
  path: string;
  duration: number;
  /** The loudest sample; over 1 was cut off at 1. */
  peak: number;
}

export const listDir = (dir: string) => invoke<Entry[]>("list_dir", { dir });
export const audioLoad = (slot: Slot, path: string) =>
  invoke<Loaded>("audio_load", { slot, path });
export const audioUnload = (slot: Slot) => invoke<void>("audio_unload", { slot });
export const audioPeaks = (slot: Slot, start: number, end: number, n: number) =>
  invoke<Detail>("audio_peaks", { slot, start, end, n });
/** Write what is heard to a WAV; `sources` are files it must not replace. */
export const audioBounce = (path: string, sources: string[]) =>
  invoke<Bounced>("audio_bounce", { path, sources });
export const audioPlay = () => invoke<void>("audio_play");
export const audioCue = () => invoke<void>("audio_cue");
export const audioSetMix = (mix: number) => invoke<void>("audio_set_mix", { mix });
export const audioPause = () => invoke<void>("audio_pause");
export const audioSeek = (secs: number) => invoke<void>("audio_seek", { secs });
export const audioSetLoop = (region: [number, number] | null) =>
  invoke<void>("audio_set_loop", {
    start: region ? region[0] : null,
    end: region ? region[1] : null,
  });
export const audioSetVolume = (volume: number) =>
  invoke<void>("audio_set_volume", { volume });
export const audioSelect = (slot: Slot) => invoke<void>("audio_select", { slot });
export const audioStatus = () => invoke<Status>("audio_status");

export interface KeyInfo {
  /** The public half; the secret never comes back out of Rust. */
  npub: string | null;
  /** A dev build, with a key of its own. */
  dev: boolean;
}

export const keyShow = () => invoke<KeyInfo>("key_show");
export const keyStore = (secret: string) => invoke<KeyInfo>("key_store", { secret });
export const keyClear = () => invoke<KeyInfo>("key_clear");
