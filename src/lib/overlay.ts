import type { Span } from "./view";

/** A stretch of the time scale showing one stretch of a sample: at time `t`,
    from `from` to `to`, the sample is at `t - shift`. */
export interface Piece {
  from: number;
  to: number;
  shift: number;
}

/** Most repeats laid out one by one. */
const MAX_PIECES = 4000;

/** Where a sample `len` long lies within `from..to`. It starts at zero; past its
    end it repeats from `loopStart`, or has finished if that is null. The player
    does the same (`repeat` in player.rs), so the drawing is what is heard. */
export function pieces(from: number, to: number, len: number, loopStart: number | null): Piece[] {
  const out: Piece[] = [];
  if (from < len && to > 0) out.push({ from: Math.max(0, from), to: Math.min(to, len), shift: 0 });
  if (loopStart === null || loopStart >= len || to <= len) return out;
  const body = len - loopStart;
  for (let k = Math.max(0, Math.floor((from - len) / body)); out.length < MAX_PIECES; k++) {
    const start = len + k * body;
    if (start >= to) break;
    if (start + body > from) {
      out.push({ from: Math.max(from, start), to: Math.min(to, start + body), shift: start - loopStart });
    }
  }
  return out;
}

/** The parts of the sample those pieces show, in its own time, each once. */
export function parts(list: Piece[]): Span[] {
  const all = list
    .map((p): Span => [p.from - p.shift, p.to - p.shift])
    .sort((a, b) => a[0] - b[0]);
  const out: Span[] = [];
  for (const [a, b] of all) {
    const last = out[out.length - 1];
    if (last && a <= last[1]) last[1] = Math.max(last[1], b);
    else out.push([a, b]);
  }
  return out;
}
