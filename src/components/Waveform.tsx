import { useEffect, useRef, useState } from "react";

interface Props {
  peaks: number[] | null;
  /** Vertical magnification, from `viewScale`. Drawing only. */
  scale: number;
  duration: number;
  position: number;
  region: [number, number] | null;
  onSeek: (secs: number) => void;
  onRegion: (region: [number, number] | null) => void;
}

/** A drag shorter than this many pixels is a click (seek), not a region. */
const DRAG_PX = 4;

function token(name: string, alpha = 1): string {
  const v = getComputedStyle(document.documentElement).getPropertyValue(name).trim();
  return `rgb(${v} / ${alpha})`;
}

/** Most a quiet file is magnified, so near-silence still looks like it. */
const MAX_SCALE = 32;

/** How far to magnify the drawing so the loudest of these fills the height.
    Taken over A and B together: scaled one by one, a level difference between
    them would not show. Never below 1. */
export function viewScale(all: (number[] | null | undefined)[]): number {
  let top = 0;
  for (const peaks of all) for (const v of peaks ?? []) top = Math.max(top, Math.abs(v));
  return top > 0 ? Math.min(MAX_SCALE, Math.max(1, 1 / top)) : 1;
}

/** The whole sample as an overview: click to move the playhead, drag to mark
    a region. Drawn from peaks the backend computed — no audio passes through
    the webview. */
export function Waveform({ peaks, scale, duration, position, region, onSeek, onRegion }: Props) {
  const wrap = useRef<HTMLDivElement>(null);
  const canvas = useRef<HTMLCanvasElement>(null);
  const [size, setSize] = useState({ w: 0, h: 0 });
  /** A region being dragged out, in seconds, before it is committed. */
  const [draft, setDraft] = useState<[number, number] | null>(null);
  const drag = useRef<{ x0: number; moved: boolean } | null>(null);

  useEffect(() => {
    const el = wrap.current;
    if (!el) return;
    const ro = new ResizeObserver(() => setSize({ w: el.clientWidth, h: el.clientHeight }));
    ro.observe(el);
    return () => ro.disconnect();
  }, []);

  const shown = draft ?? region;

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
    const mid = size.h / 2;
    const x = (t: number) => (duration > 0 ? (t / duration) * size.w : 0);

    if (shown) {
      g.fillStyle = token("--c-fg", 0.1);
      g.fillRect(x(shown[0]), 0, x(shown[1]) - x(shown[0]), size.h);
    }

    g.fillStyle = token("--c-muted", 0.35);
    g.fillRect(0, mid, size.w, 1);

    if (peaks && peaks.length >= 2) {
      const n = peaks.length / 2;
      const played = x(position);
      for (let px = 0; px < size.w; px++) {
        // Each pixel column covers a run of peak pairs; take their extremes.
        const a = Math.floor((px / size.w) * n);
        const b = Math.max(a + 1, Math.floor(((px + 1) / size.w) * n));
        let lo = 1;
        let hi = -1;
        for (let i = a; i < b && i < n; i++) {
          lo = Math.min(lo, peaks[i * 2]);
          hi = Math.max(hi, peaks[i * 2 + 1]);
        }
        const top = mid - hi * scale * mid * 0.95;
        const bottom = mid - lo * scale * mid * 0.95;
        g.fillStyle = px < played ? token("--c-fg") : token("--c-muted");
        g.fillRect(px, top, 1, Math.max(1, bottom - top));
      }
    }

    if (shown) {
      g.fillStyle = token("--c-fg", 0.7);
      g.fillRect(x(shown[0]), 0, 1, size.h);
      g.fillRect(x(shown[1]) - 1, 0, 1, size.h);
    }
    if (duration > 0) {
      g.fillStyle = token("--c-accent");
      g.fillRect(Math.min(size.w - 1, x(position)), 0, 1, size.h);
    }
  }, [peaks, scale, duration, position, shown, size]);

  function secsAt(clientX: number): number {
    const r = wrap.current!.getBoundingClientRect();
    return Math.min(1, Math.max(0, (clientX - r.left) / r.width)) * duration;
  }

  return (
    <div
      ref={wrap}
      className="relative h-full w-full cursor-crosshair touch-none select-none rounded-lg bg-panel"
      onPointerDown={(e) => {
        if (duration <= 0) return;
        e.currentTarget.setPointerCapture(e.pointerId);
        drag.current = { x0: e.clientX, moved: false };
      }}
      onPointerMove={(e) => {
        const d = drag.current;
        if (!d) return;
        if (!d.moved && Math.abs(e.clientX - d.x0) < DRAG_PX) return;
        d.moved = true;
        const a = secsAt(d.x0);
        const b = secsAt(e.clientX);
        setDraft([Math.min(a, b), Math.max(a, b)]);
      }}
      onPointerUp={(e) => {
        const d = drag.current;
        drag.current = null;
        if (!d) return;
        if (d.moved && draft) onRegion(draft);
        else onSeek(secsAt(e.clientX));
        setDraft(null);
      }}
      onPointerCancel={() => {
        drag.current = null;
        setDraft(null);
      }}
    >
      <canvas ref={canvas} className="absolute inset-0 h-full w-full" />
      {peaks && scale >= 1.1 && (
        <span className="pointer-events-none absolute right-2 top-1.5 text-xs tabular-nums text-muted">
          view ×{scale.toFixed(1)}
        </span>
      )}
      {!peaks && (
        <div className="absolute inset-0 flex items-center justify-center text-sm text-muted">
          Choose a file on the left.
        </div>
      )}
    </div>
  );
}
