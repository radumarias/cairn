/** Sums over bars that stand one after the other. */
import type { Bar, Start } from "../data";

export const seconds = (ms: number): string => (ms >= 995 ? `${(ms / 1000).toFixed(1)} s` : `${Math.round(ms)} ms`);

/** The middle time of every bar. */
export const middles = (s: Start): number[] => s.times.map(([middle]) => middle);

/** The time of the bars that fit. */
export const sum = (bars: readonly Bar[], times: readonly number[], fits: (b: Bar) => boolean): number => bars.reduce((n, b, i) => n + (fits(b) ? (times[i] ?? 0) : 0), 0);

/** Whether somebody waits for a bar. */
export const waited = (b: Bar): boolean => b.who !== "later";

/** The times once some bars got `factor` times as fast; 0 stands for free. */
export const faster = (bars: readonly Bar[], times: readonly number[], factor: number, hit: (b: Bar) => boolean): number[] => times.map((t, i) => (bars[i] && hit(bars[i]) ? (factor ? t / factor : 0) : t));
