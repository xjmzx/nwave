import { useRef } from "react";
import { X } from "lucide-react";
import { follow, slide, type Span } from "../lib/view";
import { cn } from "../lib/cn";
import type { Slot } from "../lib/tauri";

interface Props {
  tracks: { slot: Slot; name: string; duration: number }[];
  /** The slot being heard, or A when both are. */
  active: Slot;
  both: boolean;
  /** Length of the time scale, shared with the waveform above. */
  total: number;
  view: Span | null;
  position: number;
  region: Span | null;
  looping: boolean;
  onSelect: (slot: Slot) => void;
  onUnload: (slot: Slot) => void;
  onAdjust: (region: Span) => void;
  onView: (view: Span) => void;
}

const DRAG_PX = 4;

/** A line for each loaded sample, always its whole length, under the one
    waveform: which is playing, where the loop lies in each, and which part is
    on screen. Click a line to hear it; drag the loop's bar to move the loop. */
export function Lanes({
  tracks, active, both, total, view, position, region, looping, onSelect, onUnload, onAdjust, onView,
}: Props) {
  const drag = useRef<{ x0: number; from: Span | null; moved: boolean } | null>(null);
  if (total <= 0 || tracks.length === 0) return null;
  const pct = (t: number) => `${(Math.max(0, Math.min(total, t)) / total) * 100}%`;
  const limit = Math.max(region?.[1] ?? 0, tracks.find((t) => t.slot === active)?.duration ?? 0);

  return (
    <div className="flex flex-col gap-1">
      {tracks.map(({ slot, name, duration }) => {
        const on = both || slot === active;
        const alone = on && !both;
        // With both, B follows A: in its loop, and no further than A goes.
        const lead = both ? tracks[0].duration : duration;
        const at = follow(position, duration, looping ? (region ?? [0, lead]) : null);
        const bar: Span | null =
          region && region[0] < duration
            ? [region[0], Math.min(region[1], duration)]
            : !region && looping
              ? [0, Math.min(duration, lead)]
              : null;
        return (
          <div
            key={slot}
            title={alone ? "Playing this one" : both ? `Hear only ${slot ? "B" : "A"}` : `Switch to ${slot ? "B" : "A"} (Tab)`}
            className={cn(
              "relative h-9 touch-none select-none overflow-hidden rounded-md",
              on ? "bg-surface text-fg" : "bg-panel text-muted",
              !alone && "cursor-pointer hover:bg-surfaceHover",
            )}
            onPointerDown={(e) => {
              if (e.button !== 0) return;
              e.currentTarget.setPointerCapture(e.pointerId);
              const held = (e.target as HTMLElement).dataset.loop !== undefined;
              drag.current = { x0: e.clientX, from: held ? region : null, moved: false };
            }}
            onPointerMove={(e) => {
              const d = drag.current;
              if (!d?.from) return;
              if (!d.moved && Math.abs(e.clientX - d.x0) < DRAG_PX) return;
              d.moved = true;
              const by = ((e.clientX - d.x0) / e.currentTarget.clientWidth) * total;
              onAdjust(slide(d.from, by, limit));
            }}
            onPointerUp={(e) => {
              const d = drag.current;
              drag.current = null;
              if (!d || d.moved) return;
              if (!alone) onSelect(slot);
              else if (view) {
                // Already the only one: the line is a map, so look there.
                const r = e.currentTarget.getBoundingClientRect();
                const at = ((e.clientX - r.left) / r.width) * total;
                onView(slide(view, at - (view[0] + view[1]) / 2, total));
              }
            }}
            onPointerCancel={() => {
              drag.current = null;
            }}
          >
            {view && (
              <div
                className="absolute inset-y-0 border-x border-muted/60 bg-fg/5"
                style={{ left: pct(view[0]), width: pct(view[1] - view[0]) }}
              />
            )}
            <div className="pointer-events-none absolute left-2 right-8 top-1 flex items-baseline gap-2 text-xs">
              <span className="font-semibold">{slot ? "B" : "A"}</span>
              <span className="truncate">{name}</span>
            </div>
            <div
              className={cn("absolute bottom-2 left-0 h-px", on ? "bg-fg/60" : "bg-muted/50")}
              style={{ width: pct(duration) }}
            />
            {bar && (
              <div
                // Nothing to move when it is the whole sample: part of the line.
                data-loop={region ? "" : undefined}
                title={region ? "Drag to move the loop" : undefined}
                className={cn(
                  "absolute bottom-0 flex h-4 min-w-1.5 items-end pb-1.5",
                  region && "cursor-grab active:cursor-grabbing",
                )}
                style={{ left: pct(bar[0]), width: pct(bar[1] - bar[0]) }}
              >
                <div
                  className={cn(
                    "pointer-events-none h-1 w-full rounded-full",
                    on ? "bg-fg" : "bg-muted",
                    !looping && "opacity-50",
                  )}
                />
              </div>
            )}
            {on && at !== null && (
              <div
                className="pointer-events-none absolute bottom-0 h-4 w-px bg-accent"
                style={{ left: `min(${pct(at)}, 100% - 1px)` }}
              />
            )}
            {tracks.length > 1 && (
              <button
                onClick={() => onUnload(slot)}
                // The line under it takes hold of the pointer otherwise.
                onPointerDown={(e) => e.stopPropagation()}
                title={`Empty ${slot ? "B" : "A"}`}
                aria-label={`Empty ${slot ? "B" : "A"}`}
                className="absolute right-1 top-1 rounded p-0.5 text-muted hover:bg-surfaceHover hover:text-fg"
              >
                <X size={12} />
              </button>
            )}
          </div>
        );
      })}
    </div>
  );
}
