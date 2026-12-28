import { Dimmer, MemoryHistoryStore, type DimmerOptions } from "../src/index.js";

export function counter(): (n: number) => Uint8Array {
  let next = 1;
  return (n) => {
    const out = new Uint8Array(n);
    for (let i = 0; i < n; i++) out[i] = (next * 31 + i * 7) & 0xff;
    next++;
    return out;
  };
}

export interface Clock {
  now: () => number;
  advance: (ms: number) => void;
}

export function clock(start = 1_766_000_000_000): Clock {
  let t = start;
  return { now: () => t, advance: (ms) => (t += ms) };
}

export async function open(extra: Partial<DimmerOptions> = {}) {
  const store = new MemoryHistoryStore();
  const time = clock();
  const dimmer = await Dimmer.open({ store, now: time.now, randomBytes: counter(), ...extra });
  return { dimmer, store, time };
}

/** A run where everyone earns 3,000 except those listed as raised, who earn 3,500. */
export const run = (id: string, period: number, staff: string[], raised: string[] = []) => ({
  id,
  period,
  payments: staff.map((employee) => ({ employee, amount: raised.includes(employee) ? 3500n : 3000n })),
});

/** A run with each person's amount given. */
export const paid = (id: string, period: number, pay: Record<string, bigint>) => ({
  id,
  period,
  payments: Object.entries(pay).map(([employee, amount]) => ({ employee, amount })),
});
