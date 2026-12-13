/** A stretch of time, in seconds. */
export type Span = [number, number];

/** Loop the whole sample. The player cuts a loop short at the end of what it is
    playing, so one far-off end suits A and B alike, whatever their lengths. */
export const WHOLE: Span = [0, 1e6];

/** Where B is while A leads at `t`: the same time, or past its end, where it
    has got to by repeating in the loop. Null is finished. As the player does. */
export function follow(t: number, duration: number, loop: Span | null): number | null {
  if (t < duration) return t;
  if (!loop || loop[0] >= duration) return null;
  return loop[0] + ((t - loop[0]) % (duration - loop[0]));
}

/** Ruler steps in seconds, each with how many small marks it divides into. */
const STEPS: [number, number][] = [
  [0.0001, 5], [0.0002, 4], [0.0005, 5],
  [0.001, 5], [0.002, 4], [0.005, 5],
  [0.01, 5], [0.02, 4], [0.05, 5],
  [0.1, 5], [0.2, 4], [0.5, 5],
  [1, 5], [2, 4], [5, 5], [10, 5], [15, 3], [30, 6],
  [60, 6], [120, 4], [300, 5], [600, 5],
];

/** The finest step whose labels still fit, for a view `width` pixels wide. */
export function rulerStep(view: Span, width: number): { major: number; minor: number } {
  const perPx = (view[1] - view[0]) / Math.max(1, width);
  const [major, parts] = STEPS.find(([s]) => s / perPx >= 90) ?? STEPS[STEPS.length - 1];
  return { major, minor: major / parts };
}

/** m:ss with only the decimals the step needs. */
export function rulerLabel(t: number, major: number): string {
  const places = Math.max(0, Math.ceil(-Math.log10(major) - 1e-9));
  const unit = 10 ** places;
  const ticks = Math.round(t * unit);
  const m = Math.floor(ticks / (60 * unit));
  const s = (ticks - m * 60 * unit) / unit;
  return `${m}:${s.toFixed(places).padStart(places ? places + 3 : 2, "0")}`;
}

/** Move a span by `by`, stopping at 0 and `total` with its length kept. */
export function slide([a, b]: Span, by: number, total: number): Span {
  const len = b - a;
  const start = Math.max(0, Math.min(Math.max(0, total - len), a + by));
  return [start, start + len];
}

/** Zoom by `factor` (under 1 is closer) around the time `at`. Null is the
    whole length. `least` is the shortest span allowed. */
export function zoom(view: Span, factor: number, at: number, total: number, least: number): Span | null {
  const len = view[1] - view[0];
  const next = Math.max(Math.min(least, total), len * factor);
  if (next >= total) return null;
  const start = at - ((at - view[0]) / len) * next;
  return slide([start, start + next], 0, total);
}
