import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import { getVersion } from "@tauri-apps/api/app";
import { Pause, Play, Repeat, Square, Volume2 } from "lucide-react";
import { Browser } from "./components/Browser";
import { viewScale, Waveform } from "./components/Waveform";
import {
  audioLoad,
  audioPause,
  audioPlay,
  audioSeek,
  audioSelect,
  audioSetLoop,
  audioSetVolume,
  audioStatus,
  type Loaded,
  type Slot,
  type Status,
} from "./lib/tauri";
import { fmtTime } from "./lib/format";
import { cn } from "./lib/cn";

interface Sample extends Loaded {
  path: string;
}

const IDLE: Status = {
  position: 0,
  duration: 0,
  playing: false,
  slot: 0,
  loaded: [false, false],
  looping: null,
  volume: 1,
};

const name = (p: string) => p.split("/").pop() ?? p;

export default function App() {
  const [version, setVersion] = useState("");
  const [samples, setSamples] = useState<[Sample | null, Sample | null]>([null, null]);
  const [status, setStatus] = useState<Status>(IDLE);
  /** The marked region. It outlives the loop being switched off. */
  const [region, setRegion] = useState<[number, number] | null>(null);
  const [busy, setBusy] = useState<string | null>(null);
  const [error, setError] = useState<string | null>(null);

  useEffect(() => {
    getVersion().then(setVersion).catch(() => {});
  }, []);

  // The player's own counter is the only clock: poll it every frame.
  useEffect(() => {
    let raf = 0;
    let live = true;
    const tick = () => {
      audioStatus()
        .then((s) => live && setStatus(s))
        .catch(() => {})
        .finally(() => {
          if (live) raf = requestAnimationFrame(tick);
        });
    };
    raf = requestAnimationFrame(tick);
    return () => {
      live = false;
      cancelAnimationFrame(raf);
    };
  }, []);

  const fail = (e: unknown) => setError(String(e));

  // A double-click is two clicks: without this the second one reloads the
  // file the first just started, and playback jumps back to the beginning.
  const lastLoad = useRef({ key: "", at: 0 });

  const load = useCallback(async (slot: Slot, path: string) => {
    const key = `${slot}:${path}`;
    const now = performance.now();
    if (lastLoad.current.key === key && now - lastLoad.current.at < 700) return;
    lastLoad.current = { key, at: now };
    setBusy(name(path));
    setError(null);
    try {
      const info = await audioLoad(slot, path);
      const sample = { ...info, path };
      if (slot === 0) {
        setSamples([sample, null]);
        setRegion(null);
        await audioPlay();
      } else {
        setSamples((s) => [s[0], sample]);
      }
    } catch (e) {
      setError(`${name(path)}: ${e}`);
    } finally {
      setBusy(null);
    }
  }, []);

  const active = samples[status.slot];
  const scale = useMemo(() => viewScale(samples.map((s) => s?.peaks)), [samples]);
  const looping = status.looping !== null;

  const toggle = useCallback(() => {
    (status.playing ? audioPause() : audioPlay()).catch(fail);
  }, [status.playing]);

  const stop = () => {
    audioPause()
      .then(() => audioSeek(looping && region ? region[0] : 0))
      .catch(fail);
  };

  const mark = (r: [number, number] | null) => {
    setRegion(r);
    // Marking a region starts looping it, from its start.
    audioSetLoop(r)
      .then(() => (r ? audioSeek(r[0]) : undefined))
      .catch(fail);
  };

  const toggleLoop = () => {
    if (region) audioSetLoop(looping ? null : region).catch(fail);
  };

  // Space plays and pauses, as everywhere.
  const toggleRef = useRef(toggle);
  toggleRef.current = toggle;
  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      if (e.code !== "Space" || e.target instanceof HTMLInputElement) return;
      e.preventDefault();
      toggleRef.current();
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, []);

  const btn =
    "flex h-9 w-9 items-center justify-center rounded-md bg-surface text-fg hover:bg-surfaceHover disabled:opacity-30 disabled:hover:bg-surface";

  return (
    <div className="flex h-full flex-col gap-3 p-3">
      <header className="flex items-baseline gap-2 px-1">
        <h1 className="text-sm font-semibold tracking-wide">nwave</h1>
        {version && <span className="text-xs text-muted">{version}</span>}
        <span className="ml-auto truncate text-xs text-alert">{error}</span>
      </header>

      <div className="grid min-h-0 flex-1 grid-cols-[minmax(14rem,20rem)_minmax(0,1fr)_2.5rem] gap-3">
        <Browser
          loaded={[samples[0]?.path ?? null, samples[1]?.path ?? null]}
          onOpen={(p) => load(0, p)}
          onOpenB={(p) => load(1, p)}
        />

        <main className="flex min-h-0 min-w-0 flex-col gap-3">
          <div className="flex items-baseline gap-3 px-1">
            <span className="truncate text-sm">
              {busy ? `Loading ${busy}…` : active ? name(active.path) : "No sample loaded"}
            </span>
            {active && !busy && (
              <span className="shrink-0 text-xs text-muted">
                {(active.sample_rate / 1000).toFixed(1)} kHz ·{" "}
                {active.channels === 1 ? "mono" : active.channels === 2 ? "stereo" : `${active.channels} ch`}
              </span>
            )}
          </div>

          <div className="min-h-0 flex-1">
            <Waveform
              peaks={active?.peaks ?? null}
              scale={scale}
              duration={status.duration}
              position={status.position}
              region={region}
              onSeek={(t) => audioSeek(t).catch(fail)}
              onRegion={mark}
            />
          </div>

          <div className="flex flex-wrap items-center gap-2 rounded-lg bg-panel p-2">
            <button className={btn} onClick={toggle} disabled={!active} title="Play / pause (Space)">
              {status.playing ? <Pause size={16} /> : <Play size={16} />}
            </button>
            <button className={btn} onClick={stop} disabled={!active} title="Stop and return to the start">
              <Square size={14} />
            </button>
            <button
              className={cn(btn, looping && "bg-fg text-bg hover:bg-fg")}
              onClick={toggleLoop}
              disabled={!region}
              title={region ? "Loop the marked region" : "Drag across the waveform to mark a region"}
            >
              <Repeat size={15} />
            </button>

            <div className="ml-2 font-mono text-sm tabular-nums">
              {fmtTime(status.position)}
              <span className="text-muted"> / {fmtTime(status.duration)}</span>
            </div>

            {region && (
              <button
                onClick={() => mark(null)}
                title="Clear the region"
                className="rounded px-2 py-1 font-mono text-xs tabular-nums text-muted hover:bg-surfaceHover hover:text-fg"
              >
                {fmtTime(region[0])} – {fmtTime(region[1])} ×
              </button>
            )}

            <div className="ml-auto flex items-center gap-1">
              {([0, 1] as const).map((slot) => (
                <button
                  key={slot}
                  onClick={() => audioSelect(slot).catch(fail)}
                  disabled={!status.loaded[slot]}
                  title={samples[slot] ? name(samples[slot]!.path) : "Empty"}
                  className={cn(
                    "h-9 w-9 rounded-md bg-surface text-sm font-semibold hover:bg-surfaceHover disabled:opacity-30 disabled:hover:bg-surface",
                    status.slot === slot && status.loaded[slot] && "bg-fg text-bg hover:bg-fg",
                  )}
                >
                  {slot === 0 ? "A" : "B"}
                </button>
              ))}
            </div>

            <label className="flex items-center gap-2 pl-2 text-muted" title="Output level">
              <Volume2 size={15} />
              <input
                type="range"
                min={0}
                max={1}
                step={0.01}
                value={status.volume}
                onChange={(e) => audioSetVolume(Number(e.target.value)).catch(fail)}
                className="w-24 accent-current"
              />
            </label>
          </div>
        </main>

        {/* Reserved: edits and publishing arrive here. */}
        <aside className="flex flex-col items-center gap-6 rounded-lg bg-panel py-4 text-xs text-muted/60">
          <span className="[writing-mode:vertical-rl]">edits</span>
          <span className="[writing-mode:vertical-rl]">publish</span>
        </aside>
      </div>
    </div>
  );
}
