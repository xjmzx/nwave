import { useEffect, useRef, useState } from "react";
import { audioPeaks, type Detail, type Loaded, type Slot } from "../lib/tauri";
import { rulerLabel, rulerStep, slide, zoom, type Span } from "../lib/view";

interface Props {
  /** The sample being heard. */
  sample: Loaded | null;
  slot: Slot;
  /** Vertical magnification, from `levelScale`. Drawing only. */
  scale: number;
  /** Length of the time scale: the longer of A and B, so that switching does
      not move anything on screen. */
  total: number;
  /** The part on screen; null is all of it. */
  view: Span | null;
  position: number;
  playing: boolean;
  region: Span | null;
  onView: (view: Span | null) => void;
  onSeek: (secs: number) => void;
  /** A new region drawn. */
  onRegion: (region: Span) => void;
  /** The region resized or moved, while it happens. */
  onAdjust: (region: Span) => void;
}

/** A drag shorter than this many pixels is a click (seek), not a region. */
const DRAG_PX = 4;
/** How near a region's edge the cursor takes hold of it. */
const EDGE_PX = 6;
/** Height of the time ruler along the top. */
const RULER = 24;
/** Shortest region an edge can be dragged to, in seconds. */
const MIN_REGION = 0.002;
/** Closest zoom: this many samples across the window. */
const MIN_SAMPLES = 100;
/** Shortest window, in seconds, that follows the playhead. */
const MIN_FOLLOW = 0.5;
/** Pairs fetched per window when zoomed: the overview's density, or one a
    pixel on a window wider than that. */
const DETAIL = 2000;

function token(name: string, alpha = 1): string {
  const v = getComputedStyle(document.documentElement).getPropertyValue(name).trim();
  return `rgb(${v} / ${alpha})`;
}

/** Most a quiet file is magnified, so near-silence still looks like it. */
const MAX_SCALE = 32;

/** How far to magnify the drawing so the loudest of these fills the height.
    Taken over A and B together: scaled one by one, a level difference between
    them would not show. Never below 1. */
export function levelScale(all: (number[] | null | undefined)[]): number {
  let top = 0;
  for (const peaks of all) for (const v of peaks ?? []) top = Math.max(top, Math.abs(v));
  return top > 0 ? Math.min(MAX_SCALE, Math.max(1, 1 / top)) : 1;
}

type Drag =
  | { kind: "new"; x0: number; t0: number; moved: boolean }
  | { kind: "edge"; fixed: number }
  | { kind: "move"; x0: number; from: Span }
  | { kind: "pan"; x0: number; from: Span; moved: boolean };

/** One sample against a time ruler. Click to move the playhead, drag to mark a
    region, drag its edges to adjust it or its bar in the ruler to move it;
    scroll to zoom. Drawn from peaks the backend computed — no audio passes
    through the webview. */
export function Waveform(p: Props) {
  const { sample, slot, scale, total, view, position, playing, region } = p;
  const wrap = useRef<HTMLDivElement>(null);
  const canvas = useRef<HTMLCanvasElement>(null);
  const [size, setSize] = useState({ w: 0, h: 0 });
  /** A region being dragged out, in seconds, before it is committed. */
  const [draft, setDraft] = useState<Span | null>(null);
  const drag = useRef<Drag | null>(null);
  const [detail, setDetail] = useState<(Detail & { of: Loaded }) | null>(null);

  const [v0, v1] = view ?? [0, total];
  const span = v1 - v0;
  const duration = sample?.duration ?? 0;
  const shown = draft ?? region;

  useEffect(() => {
    const el = wrap.current;
    if (!el) return;
    const ro = new ResizeObserver(() => setSize({ w: el.clientWidth, h: el.clientHeight }));
    ro.observe(el);
    return () => ro.disconnect();
  }, []);

  // Zoomed in, the overview is too coarse: fetch this stretch at full density,
  // with a window's width either side so a small move has it already. Until it
  // arrives the overview is drawn, blocky but in the right place.
  useEffect(() => {
    if (!sample || !view) {
      setDetail(null);
      return;
    }
    let live = true;
    const len = v1 - v0;
    const timer = setTimeout(() => {
      audioPeaks(slot, v0 - len, v1 + len, 3 * Math.max(DETAIL, Math.ceil(size.w) + 2))
        .then((d) => live && setDetail({ ...d, of: sample }))
        .catch(() => {});
    }, 40);
    return () => {
      live = false;
      clearTimeout(timer);
    };
  }, [sample, slot, view, v0, v1, size.w]);

  // Follow the playhead: when it runs out of a zoomed view, turn the page.
  // Only if it was in view just before, so looking elsewhere is left alone, and
  // not from so close that the pages would flicker past.
  const wasIn = useRef(false);
  useEffect(() => {
    const inside = position >= v0 && position <= v1;
    if (view && span >= MIN_FOLLOW && playing && wasIn.current && !inside && !drag.current) {
      p.onView(slide([position, position + span], 0, total));
      return;
    }
    wasIn.current = inside;
  }, [position]); // eslint-disable-line react-hooks/exhaustive-deps

  useEffect(() => {
    const cv = canvas.current;
    if (!cv || size.w === 0) return;
    const dpr = window.devicePixelRatio || 1;
    cv.width = Math.round(size.w * dpr);
    cv.height = Math.round(size.h * dpr);
    const g = cv.getContext("2d");
    if (!g) return;
    g.scale(dpr, dpr);
    g.clearRect(0, 0, size.w, size.h);
    if (!sample || span <= 0) return;

    const mid = RULER + (size.h - RULER) / 2;
    const half = ((size.h - RULER) / 2) * 0.95;
    const x = (t: number) => ((t - v0) / span) * size.w;
    const fg = token("--c-fg");
    const muted = token("--c-muted");

    if (shown) {
      g.fillStyle = token("--c-fg", 0.1);
      g.fillRect(x(shown[0]), RULER, x(shown[1]) - x(shown[0]), size.h - RULER);
    }

    g.fillStyle = token("--c-muted", 0.35);
    g.fillRect(0, mid, Math.min(size.w, x(duration)), 1);

    const base = { start: 0, end: duration, exact: false, peaks: sample.peaks };
    const fine = detail && detail.of === sample && view ? detail : null;
    const pxPerSample = size.w / (span * sample.sample_rate);
    const played = x(position);

    if (fine?.exact && pxPerSample >= 1 && fine.start <= v0 && fine.end >= Math.min(v1, duration)) {
      // Closer than one sample a pixel: join the samples themselves, and mark
      // each one when there is room to.
      const n = fine.peaks.length / 2;
      const at = (i: number) => x(fine.start + i / sample.sample_rate);
      const a = Math.max(0, Math.floor((v0 - fine.start) * sample.sample_rate) - 1);
      const b = Math.min(n - 1, Math.ceil((v1 - fine.start) * sample.sample_rate) + 1);
      const trace = (colour: string, from: number, to: number) => {
        if (to <= from) return;
        g.save();
        g.beginPath();
        g.rect(from, 0, to - from, size.h);
        g.clip();
        g.strokeStyle = g.fillStyle = colour;
        g.lineWidth = 1.5;
        g.beginPath();
        for (let i = a; i <= b; i++) g.lineTo(at(i), mid - fine.peaks[i * 2] * scale * half);
        g.stroke();
        if (pxPerSample >= 6) {
          for (let i = a; i <= b; i++) {
            g.fillRect(at(i) - 2, mid - fine.peaks[i * 2] * scale * half - 2, 4, 4);
          }
        }
        g.restore();
      };
      trace(fg, 0, Math.min(size.w, played));
      trace(muted, Math.max(0, played), size.w);
    } else {
      let before: [number, number] | null = null;
      for (let px = 0; px < size.w; px++) {
        const t0 = v0 + (px / size.w) * span;
        const t1 = v0 + ((px + 1) / size.w) * span;
        if (t0 >= duration) break;
        const src = fine && t0 >= fine.start && t0 < fine.end ? fine : base;
        const n = src.peaks.length / 2;
        const per = n / (src.end - src.start);
        // Each pixel column covers a run of peak pairs; take their extremes.
        const a = Math.max(0, Math.floor((t0 - src.start) * per + 1e-6));
        const b = Math.max(a + 1, Math.floor((t1 - src.start) * per + 1e-6));
        let lo = 1;
        let hi = -1;
        for (let i = a; i < b && i < n; i++) {
          lo = Math.min(lo, src.peaks[i * 2]);
          hi = Math.max(hi, src.peaks[i * 2 + 1]);
        }
        if (hi < lo) continue;
        let [l, h] = [lo, hi];
        // With only a few samples to a column, neighbours stop overlapping:
        // reach back so that the trace stays joined.
        if (before && pxPerSample > 0.1) {
          l = Math.min(l, before[1]);
          h = Math.max(h, before[0]);
        }
        before = [lo, hi];
        const top = mid - h * scale * half;
        const bottom = mid - l * scale * half;
        g.fillStyle = px < played ? fg : muted;
        g.fillRect(px, top, 1, Math.max(1, bottom - top));
      }
    }

    // The ruler.
    const { major, minor } = rulerStep([v0, v1], size.w);
    g.fillStyle = token("--c-muted", 0.35);
    g.fillRect(0, RULER - 1, size.w, 1);
    g.font = `10px ${getComputedStyle(cv).fontFamily}`;
    g.textBaseline = "top";
    const parts = Math.round(major / minor);
    for (let i = Math.ceil(v0 / minor - 1e-6); i * minor <= v1; i++) {
      const big = i % parts === 0;
      const at = Math.round(x(i * minor));
      g.fillStyle = big ? muted : token("--c-muted", 0.5);
      g.fillRect(at, big ? RULER - 9 : RULER - 5, 1, big ? 8 : 4);
      if (big) g.fillText(rulerLabel(i * minor, major), at + 4, 3);
    }

    if (shown) {
      g.fillStyle = token("--c-fg", 0.7);
      g.fillRect(x(shown[0]), RULER, 1, size.h);
      g.fillRect(x(shown[1]) - 1, RULER, 1, size.h);
      // Its bar in the ruler: take hold here to move the whole region.
      g.fillRect(x(shown[0]), RULER - 4, Math.max(2, x(shown[1]) - x(shown[0])), 4);
    }
    if (played >= 0 && played <= size.w) {
      g.fillStyle = token("--c-accent");
      g.fillRect(Math.min(size.w - 1, played), 0, 1, size.h);
    }
  }, [sample, detail, scale, view, v0, v1, span, duration, position, shown, size]);

  // Scroll zooms at the cursor; sideways, or with Shift, moves along. Not a
  // React handler: those are passive and cannot stop the page scrolling.
  const wheel = useRef<(e: WheelEvent) => void>(() => {});
  wheel.current = (e) => {
    if (!sample || size.w === 0) return;
    e.preventDefault();
    const unit = e.deltaMode === 1 ? 33 : e.deltaMode === 2 ? size.h : 1;
    const sideways = Math.abs(e.deltaX) > Math.abs(e.deltaY);
    if (e.shiftKey || sideways) {
      if (!view) return;
      const d = (sideways ? e.deltaX : e.deltaY) * unit;
      p.onView(slide(view, (d / size.w) * span, total));
    } else if (e.deltaY !== 0) {
      const factor = Math.exp(Math.max(-150, Math.min(150, e.deltaY * unit)) * 0.0025);
      p.onView(zoom([v0, v1], factor, at(e.clientX).t, total, MIN_SAMPLES / sample.sample_rate));
    }
  };
  useEffect(() => {
    const el = wrap.current;
    if (!el) return;
    const on = (e: WheelEvent) => wheel.current(e);
    el.addEventListener("wheel", on, { passive: false });
    return () => el.removeEventListener("wheel", on);
  }, []);

  function at(clientX: number): { x: number; t: number } {
    const r = wrap.current!.getBoundingClientRect();
    const x = Math.min(r.width, Math.max(0, clientX - r.left));
    return { x, t: v0 + (x / r.width) * span };
  }

  /** What the cursor is over: an edge (giving the opposite one), the region's
      bar, the rest of the ruler, or the waveform. */
  function over(e: React.PointerEvent): { edge: number } | "bar" | "ruler" | "wave" {
    const { x, t } = at(e.clientX);
    const inRuler = e.clientY - wrap.current!.getBoundingClientRect().top < RULER;
    if (region) {
      const px = (s: number) => ((s - v0) / span) * size.w;
      const [da, db] = [Math.abs(x - px(region[0])), Math.abs(x - px(region[1]))];
      // Of two edges close together, the nearer.
      if (Math.min(da, db) <= EDGE_PX && !(inRuler && t > region[0] && t < region[1])) {
        return { edge: da < db || (da === db && x < px(region[0])) ? region[1] : region[0] };
      }
      if (inRuler && t >= region[0] && t <= region[1]) return "bar";
    }
    return inRuler ? "ruler" : "wave";
  }

  function cursor(e: React.PointerEvent): string {
    const o = over(e);
    if (typeof o === "object") return "ew-resize";
    if (o === "bar") return "grab";
    return o === "ruler" && view ? "grab" : o === "ruler" ? "default" : "crosshair";
  }

  function move(e: React.PointerEvent) {
    const d = drag.current;
    if (!d) {
      if (sample) wrap.current!.style.cursor = cursor(e);
      return;
    }
    const { t } = at(e.clientX);
    const by = ((e.clientX - ("x0" in d ? d.x0 : 0)) / size.w) * span;
    if (d.kind === "new") {
      if (!d.moved && Math.abs(e.clientX - d.x0) < DRAG_PX) return;
      d.moved = true;
      const end = Math.min(t, duration);
      setDraft([Math.min(d.t0, end), Math.max(d.t0, end)]);
    } else if (d.kind === "edge") {
      const end = Math.min(t, duration);
      const far = end < d.fixed ? Math.min(end, d.fixed - MIN_REGION) : Math.max(end, d.fixed + MIN_REGION);
      p.onAdjust(far < d.fixed ? [Math.max(0, far), d.fixed] : [d.fixed, far]);
    } else if (d.kind === "move") {
      p.onAdjust(slide(d.from, by, Math.max(duration, d.from[1])));
    } else {
      if (!d.moved && Math.abs(e.clientX - d.x0) < DRAG_PX) return;
      d.moved = true;
      if (view) p.onView(slide(d.from, -by, total));
    }
  }

  return (
    <div
      ref={wrap}
      className="relative h-full w-full touch-none select-none overflow-hidden rounded-lg bg-panel"
      onPointerDown={(e) => {
        if (!sample || e.button !== 0) return;
        e.currentTarget.setPointerCapture(e.pointerId);
        const o = over(e);
        const x0 = e.clientX;
        if (typeof o === "object") drag.current = { kind: "edge", fixed: o.edge };
        else if (o === "bar") drag.current = { kind: "move", x0, from: region! };
        else if (o === "ruler") drag.current = { kind: "pan", x0, from: [v0, v1], moved: false };
        else drag.current = { kind: "new", x0, t0: Math.min(at(x0).t, duration), moved: false };
        if (o === "bar" || (o === "ruler" && view)) e.currentTarget.style.cursor = "grabbing";
      }}
      onPointerMove={move}
      onPointerUp={(e) => {
        const d = drag.current;
        drag.current = null;
        if (!d) return;
        if (d.kind === "new" && d.moved && draft && draft[1] > draft[0]) p.onRegion(draft);
        else if ((d.kind === "new" || d.kind === "pan") && !d.moved) p.onSeek(Math.min(at(e.clientX).t, duration));
        setDraft(null);
        e.currentTarget.style.cursor = cursor(e);
      }}
      onPointerCancel={() => {
        drag.current = null;
        setDraft(null);
      }}
    >
      <canvas ref={canvas} className="absolute inset-0 h-full w-full" />
      {sample && (view || scale >= 1.1) && (
        <span
          style={{ top: RULER + 6 }}
          className="pointer-events-none absolute right-2 text-xs tabular-nums text-muted"
        >
          {[
            view && `zoom ×${(total / span).toFixed(total / span < 10 ? 1 : 0)}`,
            scale >= 1.1 && `level ×${scale.toFixed(1)}`,
          ]
            .filter(Boolean)
            .join(" · ")}
        </span>
      )}
      {!sample && (
        <div className="absolute inset-0 flex items-center justify-center text-sm text-muted">
          Choose a file on the left.
        </div>
      )}
    </div>
  );
}
