/** Seeded randomness (xoshiro128**), so every benchmark run sees the same users. */
export interface Rng {
  next(): number;
  int(lo: number, hi: number): number;
  uniform(lo: number, hi: number): number;
  chance(p: number): boolean;
  logNormal(median: number, sigma: number): number;
  hex(bytes: number): string;
  pick<T>(xs: readonly T[]): T;
}

export function rng(seed: number, stream = 0): Rng {
  const rotl = (x: number, k: number) => ((x << k) | (x >>> (32 - k))) >>> 0;
  let a = (seed * 0x9e3779b1 + stream * 0x85ebca6b) >>> 0, b = 0x9e3779b9 ^ stream, c = 0x243f6a88 ^ seed, d = 0xb7e15162;
  const raw = () => {
    const r = Math.imul(rotl(Math.imul(b, 5), 7), 9) >>> 0;
    const t = b << 9;
    c ^= a; d ^= b; b ^= c; a ^= d; c ^= t; d = rotl(d, 11);
    return r;
  };
  for (let i = 0; i < 32; i++) raw();
  const next = () => raw() / 2 ** 32;
  return {
    next,
    int: (lo, hi) => lo + Math.floor(next() * (hi - lo + 1)),
    uniform: (lo, hi) => lo + next() * (hi - lo),
    chance: (p) => next() < p,
    logNormal: (median, sigma) => {
      const u = Math.max(next(), 1e-12), v = next();
      return median * Math.exp(sigma * Math.sqrt(-2 * Math.log(u)) * Math.cos(2 * Math.PI * v));
    },
    hex: (bytes) => Array.from({ length: bytes }, () => Math.floor(next() * 256).toString(16).padStart(2, "0")).join(""),
    pick: (xs) => xs[Math.floor(next() * xs.length)]!,
  };
}
