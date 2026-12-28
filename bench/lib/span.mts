/** Exact span membership over the integers (no floating point), the oracle every payroll number rests on. */
export class Span {
  private rows: { pivot: number; row: bigint[] }[] = [];
  constructor(readonly width: number) {}

  private reduce(v: readonly bigint[]): bigint[] {
    let out = v.slice();
    for (const { pivot, row } of this.rows) {
      const x = out[pivot]!;
      if (x === 0n) continue;
      const p = row[pivot]!;
      out = out.map((value, i) => value * p - row[i]! * x);
      let g = 0n;
      for (const value of out) g = gcd(g, value < 0n ? -value : value);
      if (g > 1n) out = out.map((value) => value / g);
    }
    return out;
  }

  add(v: readonly bigint[]): void {
    const r = this.reduce(v);
    const pivot = r.findIndex((x) => x !== 0n);
    if (pivot >= 0) this.rows.push({ pivot, row: r });
  }

  containsUnit(i: number): boolean {
    const v = Array<bigint>(this.width).fill(0n);
    v[i] = 1n;
    return this.reduce(v).every((x) => x === 0n);
  }
}

function gcd(a: bigint, b: bigint): bigint {
  while (b !== 0n) [a, b] = [b, a % b];
  return a;
}

export function payrollParts(n: number): number[] {
  if (n <= 0) return [];
  const parts = Math.ceil(n / 32);
  const base = Math.floor(n / parts), extra = n % parts;
  return Array.from({ length: parts }, (_, i) => base + (i < extra ? 1 : 0));
}

export function percentile(xs: readonly number[], p: number): number {
  if (!xs.length) return NaN;
  const s = [...xs].sort((a, b) => a - b);
  return s[Math.min(s.length - 1, Math.floor((p / 100) * s.length))]!;
}
