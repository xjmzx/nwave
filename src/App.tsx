import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import { getVersion } from "@tauri-apps/api/app";
import { save } from "@tauri-apps/plugin-dialog";
import { Download, Pause, Play, Repeat, SkipBack, Square, Volume2, ZoomIn, ZoomOut } from "lucide-react";
import { Browser } from "./components/Browser";
import { KeyButton } from "./components/KeyButton";
import { Lanes } from "./components/Lanes";
import { levelScale, Waveform } from "./components/Waveform";
import {
  audioBounce,
  audioCue,
  audioLoad,
  audioPause,
  audioPlay,
  audioSeek,
  audioSelect,
  audioSetLoop,
  audioSetMix,
  audioSetVolume,
  audioStatus,
  audioUnload,
  type Bounced,
  type Loaded,
  type Slot,
  type Status,
} from "./lib/tauri";
import { makeClock } from "./lib/clock";
import { fmtLevel, fmtRate, fmtTime } from "./lib/format";
import { rulerStep, slide, WHOLE, type Span } from "./lib/view";
import { cn } from "./lib/cn";

interface Sample extends Loaded {
  path: string;
}

const IDLE: Status = {
  position: 0,
  duration: 0,
  playing: false,
  slot: 0,
  mix: 0,
  loaded: [false, false],
  looping: null,
  volume: 1,
};

const name = (p: string) => p.split("/").pop() ?? p;
const stem = (p: string) => name(p).replace(/\.[^.]+$/, "");
const folder = (p: string) => p.replace(/\/[^/]+$/, "");

/** Where the last bounce was saved. */
const BOUNCE_KEY = "nwave.bounce";

export default function App() {
  const [version, setVersion] = useState("");
  const [samples, setSamples] = useState<[Sample | null, Sample | null]>([null, null]);
  const [status, setStatus] = useState<Status>(IDLE);
  /** The marked region. It outlives the loop being switched off. With none, the
      loop is the whole sample. */
  const [region, setRegion] = useState<Span | null>(null);
  /** The part of the time scale on screen; null is all of it. */
  const [view, setView] = useState<Span | null>(null);
  const [busy, setBusy] = useState<string | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [bouncing, setBouncing] = useState(false);
  const [bounced, setBounced] = useState<Bounced | null>(null);

  useEffect(() => {
    getVersion().then(setVersion).catch(() => {});
  }, []);

  // The player's own counter is the only clock: poll it every frame, and
  // smooth it for drawing.
  useEffect(() => {
    let raf = 0;
    let live = true;
    const clock = makeClock();
    const tick = () => {
      audioStatus()
        .then((s) => live && setStatus({ ...s, position: clock(s, performance.now()) }))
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

  const waveBox = useRef<HTMLDivElement>(null);
  /** What the player is doing now, for `load` to carry over. */
  const now = useRef({ looping: false, playing: false, loaded: IDLE.loaded });

  // A double-click is two clicks: without this the second one reloads the
  // file the first just started, and playback jumps back to the beginning.
  const lastLoad = useRef({ key: "", at: 0 });

  const load = useCallback(async (slot: Slot, path: string) => {
    const key = `${slot}:${path}`;
    const at = performance.now();
    if (lastLoad.current.key === key && at - lastLoad.current.at < 700) return;
    lastLoad.current = { key, at };
    setBusy(name(path));
    setError(null);
    // Read first: loading into an empty player stops it and clears its loop.
    const before = now.current;
    const other = slot ? 0 : 1;
    try {
      const info = await audioLoad(slot, path);
      const sample = { ...info, path };
      setSamples((s) => (slot ? [s[0], sample] : [sample, s[1]]));
      // The last bounce was of what was loaded before.
      setBounced(null);
      // With the other slot in use this is a comparison: the loop, the place
      // and the transport all carry on. On its own it is a new start.
      if (!before.loaded[other]) {
        setRegion(null);
        setView(null);
        // Left on, the loop stays on: the whole of the new sample.
        if (before.looping) await audioSetLoop(WHOLE);
        // Play on if it was playing; from paused or stopped, load and wait.
        if (before.playing) await audioPlay();
      }
    } catch (e) {
      setError(`${name(path)}: ${e}`);
    } finally {
      setBusy(null);
    }
  }, []);

  const active = samples[status.slot];
  const scale = useMemo(() => levelScale(samples.map((s) => s?.peaks)), [samples]);
  const total = Math.max(samples[0]?.duration ?? 0, samples[1]?.duration ?? 0);
  const looping = status.looping !== null;
  const two = samples[0] !== null && samples[1] !== null;
  /** Both are heard, B following A. */
  const both = two && status.mix > 0 && status.mix < 1;
  /** Two rates can be compared, but not yet bounced together. */
  const unlike = two && samples[0]!.sample_rate !== samples[1]!.sample_rate;
  now.current = { looping, playing: status.playing, loaded: status.loaded };

  // A shorter sample can leave the view past the end of the time scale.
  useEffect(() => {
    setView((v) => (v && v[1] > total ? null : v));
  }, [total]);

  const toggle = useCallback(() => {
    (status.playing ? audioPause() : audioPlay()).catch(fail);
  }, [status.playing]);

  /** Bring the beginning into a zoomed view. */
  const showStart = () => setView((v) => v && slide(v, -v[0], total));

  /** Stop at the loop's start; already stopped, go to the very beginning. */
  const stop = () => {
    const to = status.playing && looping && region ? region[0] : 0;
    audioPause()
      .then(() => audioSeek(to))
      .then(() => to === 0 && showStart())
      .catch(fail);
  };

  /** Back to the very beginning, loop or not, playing on only if it was
      playing. With two samples loaded, both are heard from there. */
  const cue = () => {
    audioCue().then(showStart).catch(fail);
  };

  const mark = (r: Span | null) => {
    setRegion(r);
    // Marking a region starts looping it, from its start. Clearing it leaves
    // a running loop on, over the whole sample.
    audioSetLoop(r ?? (looping ? WHOLE : null))
      .then(() => (r ? audioSeek(r[0]) : undefined))
      .catch(fail);
  };

  // Resizing or moving the region keeps playing where it is, and leaves the
  // loop off if it was off.
  const adjust = (r: Span) => {
    setRegion(r);
    if (looping) audioSetLoop(r).catch(fail);
  };

  const select = (slot: Slot) => {
    audioSelect(slot)
      .then(() => setError(null))
      .catch(fail);
  };

  const unload = (slot: Slot) => {
    audioUnload(slot)
      .then(() => {
        setSamples((s) => (slot ? [s[0], null] : [null, s[1]]));
        setBounced(null);
        // Whichever was heard, it is the other one now.
        setStatus((s) => ({ ...s, slot: slot ? 0 : 1, mix: slot ? 0 : 1 }));
      })
      .catch(fail);
  };

  /** Fit the region to the window, with a little either side; again for the
      whole length. */
  const toggleZoom = () => {
    if (view) return setView(null);
    if (!region) return;
    const pad = (region[1] - region[0]) * 0.08;
    const next: Span = [Math.max(0, region[0] - pad), Math.min(total, region[1] + pad)];
    if (next[1] - next[0] < total) setView(next);
  };

  /** Save what is heard: one pass of the loop, or the whole sample. */
  const bounce = async () => {
    if (!active) return;
    const heard = both ? [samples[0]!, samples[1]!] : [active];
    const what = heard.map((s) => stem(s.path).slice(0, 60)).join(" + ");
    const file = `${what}${looping && region ? " loop" : ""} bounce.wav`;
    setBouncing(true);
    setError(null);
    setBounced(null);
    try {
      const last = localStorage.getItem(BOUNCE_KEY);
      const path = await save({
        title: "Save the bounce",
        defaultPath: last ? `${last}/${file}` : file,
        filters: [{ name: "WAV", extensions: ["wav"] }],
      });
      if (!path) return;
      const done = await audioBounce(path, samples.flatMap((s) => (s ? [s.path] : [])));
      localStorage.setItem(BOUNCE_KEY, folder(done.path));
      setBounced(done);
    } catch (e) {
      fail(e);
    } finally {
      setBouncing(false);
    }
  };

  const toggleLoop = () => {
    audioSetLoop(looping ? null : (region ?? WHOLE)).catch(fail);
  };

  // Space plays and pauses, Home cues, L loops, Tab switches A/B,
  // Z zooms to the loop, and the arrows move the loop by one small ruler mark.
  const keyRef = useRef<(e: KeyboardEvent) => boolean>(() => false);
  keyRef.current = (e) => {
    if (e.ctrlKey || e.metaKey || e.altKey) return false;
    if (e.code === "Space") {
      toggle();
    } else if (e.key === "Home" && active) {
      cue();
    } else if (e.key === "Tab" && !e.shiftKey && samples[status.slot ? 0 : 1]) {
      if (!e.repeat) select(status.slot ? 0 : 1);
    } else if (e.key.toLowerCase() === "l" && active) {
      if (!e.repeat) toggleLoop();
    } else if (e.key.toLowerCase() === "z" && !e.repeat) {
      toggleZoom();
    } else if ((e.key === "ArrowLeft" || e.key === "ArrowRight") && region && active) {
      const { minor } = rulerStep(view ?? [0, total], waveBox.current?.clientWidth ?? 1000);
      const by = e.key === "ArrowLeft" ? -minor : minor;
      adjust(slide(region, by, Math.max(active.duration, region[1])));
    } else {
      return false;
    }
    return true;
  };
  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      if (e.target instanceof HTMLInputElement) return;
      if (keyRef.current(e)) e.preventDefault();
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
        {error ? (
          <span className="ml-auto truncate text-xs text-alert">{error}</span>
        ) : (
          bounced && (
            <span className="ml-auto truncate text-xs text-muted" title={bounced.path}>
              Saved {name(bounced.path)} · {fmtTime(bounced.duration)} ·{" "}
              <span className={cn(bounced.peak > 1 && "text-warn")}>
                peak {fmtLevel(bounced.peak)}
                {bounced.peak > 1 && ", clipped"}
              </span>
            </span>
          )
        )}
      </header>

      <div className="grid min-h-0 flex-1 grid-cols-[minmax(14rem,20rem)_minmax(0,1fr)_2.5rem] gap-3">
        <Browser
          loaded={[samples[0]?.path ?? null, samples[1]?.path ?? null]}
          onOpen={load}
          written={bounced?.path ?? null}
        />

        <main className="flex min-h-0 min-w-0 flex-col gap-3">
          <div className="flex items-baseline gap-3 px-1">
            <span className="truncate text-sm">
              {busy ? `Loading ${busy}…` : both ? `${name(samples[0]!.path)} + ${name(samples[1]!.path)}` : active ? name(active.path) : "No sample loaded"}
            </span>
            {active && !busy && !both && (
              <span className="shrink-0 text-xs text-muted">
                {fmtRate(active.sample_rate)} ·{" "}
                {active.channels === 1 ? "mono" : active.channels === 2 ? "stereo" : `${active.channels} ch`}
              </span>
            )}
            {unlike && !busy && (
              <span
                className="ml-auto shrink-0 text-xs text-warn"
                title="They play together, but can only be bounced together at the same sample rate"
              >
                Different rates: A {fmtRate(samples[0]!.sample_rate)}, B {fmtRate(samples[1]!.sample_rate)}
              </span>
            )}
          </div>

          <div ref={waveBox} className="min-h-0 flex-1">
            <Waveform
              sample={active}
              slot={status.slot}
              other={both ? samples[1] : null}
              mix={status.mix}
              loopStart={status.looping ? status.looping[0] : null}
              scale={scale}
              total={total}
              view={view}
              position={status.position}
              playing={status.playing}
              region={region}
              onView={setView}
              onSeek={(t) => audioSeek(t).catch(fail)}
              onRegion={mark}
              onAdjust={adjust}
            />
          </div>

          <Lanes
            tracks={([0, 1] as const).flatMap((slot) => {
              const s = samples[slot];
              return s ? [{ slot, name: name(s.path), duration: s.duration }] : [];
            })}
            active={status.slot}
            both={both}
            total={total}
            view={view}
            position={status.position}
            region={region}
            looping={looping}
            onSelect={select}
            onUnload={unload}
            onAdjust={adjust}
            onView={setView}
          />

          <div className="flex flex-wrap items-center gap-2 rounded-lg bg-panel p-2">
            <button className={btn} onClick={cue} disabled={!active} title={two ? "Cue: back to the beginning, with both A and B heard (Home)" : "Back to the beginning (Home)"}>
              <SkipBack size={15} />
            </button>
            <button className={btn} onClick={toggle} disabled={!active} title="Play / pause (Space)">
              {status.playing ? <Pause size={16} /> : <Play size={16} />}
            </button>
            <button className={btn} onClick={stop} disabled={!active} title={status.playing && looping && region ? "Stop and return to the loop's start; again for the beginning" : "Stop and return to the beginning"}>
              <Square size={14} />
            </button>
            <button
              className={cn(btn, looping && "bg-fg text-bg hover:bg-fg")}
              onClick={toggleLoop}
              disabled={!active}
              title={`${looping ? "Stop looping" : "Loop"} ${region ? "the marked region" : "the whole sample"} (L)`}
            >
              <Repeat size={15} />
            </button>
            <button
              className={btn}
              onClick={toggleZoom}
              disabled={!view && !region}
              title={view ? "Show the whole length (Z)" : "Zoom to the loop (Z); scroll over the waveform to zoom anywhere"}
            >
              {view ? <ZoomOut size={15} /> : <ZoomIn size={15} />}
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

            <div className="ml-auto flex items-center gap-2">
              {([0, 1] as const).map((slot) => (
                <button
                  key={slot}
                  style={{ order: slot * 2 }}
                  aria-pressed={status.loaded[slot] && (both || status.slot === slot)}
                  onClick={() => select(slot)}
                  disabled={!status.loaded[slot]}
                  title={samples[slot] ? `Hear only ${"AB"[slot]}: ${name(samples[slot]!.path)}` : "Empty"}
                  className={cn(
                    "h-9 w-9 rounded-md bg-surface text-sm font-semibold hover:bg-surfaceHover disabled:opacity-30 disabled:hover:bg-surface",
                    status.loaded[slot] && (both || status.slot === slot) && "bg-fg text-bg hover:bg-fg",
                  )}
                >
                  {slot === 0 ? "A" : "B"}
                </button>
              ))}
              <input
                type="range"
                min={0}
                max={1}
                step={0.01}
                value={two ? status.mix : 0.5}
                disabled={!two}
                onChange={(e) => audioSetMix(Number(e.target.value)).then(() => setError(null)).catch(fail)}
                onPointerUp={(e) => e.currentTarget.blur()}
                aria-label="Fade between A and B"
                title="Fade between A and B"
                style={{ order: 1 }}
                className="w-24 accent-current text-muted disabled:opacity-30"
              />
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
                // Give the keyboard back, or the arrows keep moving this.
                onPointerUp={(e) => e.currentTarget.blur()}
                className="w-24 accent-current"
              />
            </label>
          </div>
        </main>

        {/* What is done with what is heard. Edits and publishing arrive here. */}
        <aside className="flex flex-col items-center gap-6 rounded-lg bg-panel py-2 text-xs text-muted/60">
          <button
            className={cn(btn, "h-8 w-8")}
            onClick={bounce}
            disabled={!active || bouncing || (both && unlike)}
            aria-label="Bounce"
            title={
              both && unlike
                ? "A and B need the same sample rate to be bounced together"
                : `Bounce to a WAV: ${both ? "A and B as mixed" : "AB"[status.slot] + " alone"}, ${looping ? "one pass of the loop" : "the whole length"}`
            }
          >
            <Download size={15} />
          </button>
          <span className="[writing-mode:vertical-rl]">edits</span>
          <span className="[writing-mode:vertical-rl]">publish</span>
          <KeyButton className={cn(btn, "h-8 w-8")} />
        </aside>
      </div>
    </div>
  );
}
