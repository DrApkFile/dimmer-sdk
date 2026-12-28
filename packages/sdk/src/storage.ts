/**
 * Where Dimmer keeps what each reader has received. In Gloam this is the
 * same encrypted, backed-up store as notes and payroll schedules. Writes use
 * compare-and-swap on a revision, and a reservation reruns its check if anything was added since, so two tabs can't both reserve releases that only leak together.
 */
export interface Stored {
  readonly revision: number;
  readonly value: string;
}

export interface HistoryStore {
  load(key: string): Promise<Stored | null>;
  /** Write only if the stored revision is still `expected` (0 when absent). Returns false otherwise. */
  save(key: string, value: string, expected: number): Promise<boolean>;
}

/** An in-memory store, for tests and short-lived agents. */
export class MemoryHistoryStore implements HistoryStore {
  readonly #items = new Map<string, Stored>();

  async load(key: string): Promise<Stored | null> {
    return this.#items.get(key) ?? null;
  }

  async save(key: string, value: string, expected: number): Promise<boolean> {
    const current = this.#items.get(key)?.revision ?? 0;
    if (current !== expected) return false;
    this.#items.set(key, { revision: current + 1, value });
    return true;
  }
}
