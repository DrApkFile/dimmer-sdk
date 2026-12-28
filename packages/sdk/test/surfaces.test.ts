import assert from "node:assert/strict";
import { describe, it } from "node:test";
import { DimmerError, explain } from "../src/index.js";
import { counter, open } from "./helpers.js";

const notes = [
  { id: "n1", amount: 500n },
  { id: "n2", amount: 300n },
  { id: "n3", amount: 120n },
];

describe("multi-note payments", () => {
  it("pays the exact amount without any part equal to a whole note", async () => {
    const { dimmer } = await open();
    const plan = await dimmer.planMultiNote({ payee: "shop", amount: 700n, notes });
    assert.equal(plan.kind, "plan");
    if (plan.kind !== "plan") return;
    const total = plan.parts.reduce((s, p) => s + BigInt(p.amount), 0n);
    assert.equal(total, 700n);
    for (const part of plan.parts) {
      assert.ok(BigInt(part.change) * 20n >= BigInt(part.noteAmount), `part from ${part.noteId} keeps less than a twentieth of its note`);
      assert.equal(BigInt(part.amount) + BigInt(part.change), BigInt(part.noteAmount));
    }
    assert.equal(plan.gloam.kind, "multi");
    if (plan.gloam.kind === "multi") assert.ok(plan.gloam.exposes.length > 0);
  });

  it("uses the smallest note that covers the amount and still keeps its share", async () => {
    const { dimmer } = await open();
    // 300 covers 250 and keeps a sixth, which is more than the default twentieth.
    const plan = await dimmer.planMultiNote({ payee: "shop", amount: 250n, notes });
    assert.equal(plan.kind, "plan");
    if (plan.kind === "plan") assert.deepEqual(plan.parts.map((p) => p.noteId), ["n2"]);
    // Asked to keep a fifth, 300 no longer qualifies; 500 does.
    const strict = await dimmer.planMultiNote({ payee: "shop", amount: 250n, notes, keepShareBps: 2000 });
    if (strict.kind === "plan") assert.deepEqual(strict.parts.map((p) => p.noteId), ["n1"]);
  });

  it("reports a shortfall", async () => {
    const { dimmer } = await open();
    const plan = await dimmer.planMultiNote({ payee: "shop", amount: 2_000n, notes });
    assert.equal(plan.kind, "short");
    if (plan.kind === "short") assert.equal(plan.short, "1080");
  });

  it("gives the same plan for the same randomness and differs otherwise", async () => {
    const a = await (await open({ randomBytes: counter() })).dimmer.planMultiNote({ payee: "shop", amount: 700n, notes });
    const b = await (await open({ randomBytes: counter() })).dimmer.planMultiNote({ payee: "shop", amount: 700n, notes });
    assert.deepEqual(a, b);
    const c = await (await open({ randomBytes: (n) => new Uint8Array(n).fill(0xab) })).dimmer.planMultiNote({ payee: "shop", amount: 700n, notes });
    assert.notDeepEqual(a, c);
    assert.ok(explain(a).length > 0);
  });
});

describe("agent spending caps", () => {
  const settings = { maxCap: 1_000n, floor: 100n, unit: 1n };

  it("answers until a further answer would narrow the cap past the floor, then declines", async () => {
    const { dimmer } = await open({ agentCaps: settings });
    const kinds: string[] = [];
    for (const price of [500n, 750n, 625n, 560n, 530n]) {
      const result = await dimmer.checkAgentQuote({ server: "api", price });
      kinds.push(result.verdict.kind);
      if (result.approval) await dimmer.reserve(result.approval);
    }
    assert.equal(kinds[0], "answer");
    assert.ok(kinds.includes("decline"), kinds.join(","));
    assert.match(explain({ surface: "agentCaps", kind: "decline", group: ["api"] }), /reveals nothing/);
  });

  it("always answers prices at or below the smallest possible limit, and they narrow nothing", async () => {
    const { dimmer } = await open({ agentCaps: { maxCap: 1_000n, minCap: 100n, floor: 100n } });
    for (const price of [5n, 50n, 100n, 99n]) {
      const result = await dimmer.checkAgentQuote({ server: "api", price });
      assert.equal(result.verdict.kind, "answer");
      await dimmer.reserve(result.approval!);
    }
    assert.equal((await dimmer.checkAgentQuote({ server: "api", price: 550n })).verdict.kind, "answer");
  });

  it("keeps no record of answers that tell the servers nothing new, so cheap calls never fill the history", async () => {
    // Real randomness: the test helper's counter repeats approval ids after 256 checks.
    const { dimmer, store } = await open({ agentCaps: { maxCap: 1_000n, minCap: 100n, floor: 100n }, randomBytes: (n) => crypto.getRandomValues(new Uint8Array(n)) });
    for (let i = 0; i < 700; i++) {
      const result = await dimmer.checkAgentQuote({ server: "api", price: i % 2 ? 5n : 550n });
      assert.equal(result.verdict.kind, "answer");
      assert.equal(await dimmer.reserve(result.approval!), "reserved");
    }
    // Only the first 550 cut anything.
    const doc = await store.load("dimmer/v1/agentCaps");
    const entries = doc ? (JSON.parse(doc.value) as { entries: unknown[] }).entries : [];
    assert.equal(entries.length, 1);
  });

  it("rejects settings where the smallest limit is not below the largest", async () => {
    await assert.rejects(open({ agentCaps: { maxCap: 100n, minCap: 100n, floor: 10n } }), (e: unknown) => e instanceof DimmerError && e.code === "invalid_request");
  });

  it("requires settings", async () => {
    const { dimmer } = await open();
    await assert.rejects(dimmer.checkAgentQuote({ server: "api", price: 1n }), (e: unknown) => e instanceof DimmerError && e.code === "invalid_request");
  });
  describe("daily limit", () => {
    const daily = { maxCap: 20_000n, floor: 2_500n };
    // The per-payment floor of 1 never binds here, so any decline is the daily limit's.
    const withDaily = { maxCap: 1_000n, floor: 1n, daily };

    it("declines a quote that would let the servers pin the daily limit from the day's running total", async () => {
      const { dimmer } = await open({ agentCaps: withDaily });
      const kinds: string[] = [];
      for (const spentToday of [5_000n, 7_500n, 6_200n]) {
        const result = await dimmer.checkAgentQuote({ server: "api", price: 100n, spentToday });
        kinds.push(result.verdict.kind);
        if (result.approval) await dimmer.reserve(result.approval);
      }
      assert.deepEqual(kinds, ["answer", "answer", "decline"]);
    });

    it("answers the same quotes when only the per-payment limit is protected", async () => {
      const { dimmer } = await open({ agentCaps: { maxCap: 1_000n, floor: 1n } });
      for (const spentToday of [5_000n, 7_500n, 6_200n]) {
        const result = await dimmer.checkAgentQuote({ server: "api", price: 100n, spentToday });
        assert.equal(result.verdict.kind, "answer");
        await dimmer.reserve(result.approval!);
      }
    });

    it("needs the day's spending on every quote", async () => {
      const { dimmer } = await open({ agentCaps: withDaily });
      await assert.rejects(dimmer.checkAgentQuote({ server: "api", price: 100n }), (e: unknown) => e instanceof DimmerError && e.code === "invalid_request");
    });

    it("refuses when earlier answers have no record of the day's spending", async () => {
      const store = (await open({ agentCaps: { maxCap: 1_000n, floor: 1n } })).store;
      const before = await open({ agentCaps: { maxCap: 1_000n, floor: 1n }, store });
      const first = await before.dimmer.checkAgentQuote({ server: "api", price: 100n });
      await before.dimmer.reserve(first.approval!);
      const after = await open({ agentCaps: withDaily, store });
      await assert.rejects(after.dimmer.checkAgentQuote({ server: "api", price: 100n, spentToday: 100n }), (e: unknown) => e instanceof DimmerError);
    });
  });
});

describe("funds proofs", () => {
  const settings = { maxBalance: 10_000n, floor: 1_000n };

  it("allows a first threshold and offers a safe lower one when a second would narrow too far", async () => {
    const { dimmer } = await open({ funds: settings });
    const first = await dimmer.checkFunds({ reader: "landlord", threshold: 5_000n });
    assert.equal(first.verdict.kind, "allow");
    await dimmer.reserve(first.approval!);
    const second = await dimmer.checkFunds({ reader: "landlord", threshold: 5_500n });
    assert.equal(second.verdict.kind, "refuse");
    if (second.verdict.kind === "refuse") {
      assert.ok(second.verdict.safeThreshold !== null);
      const safe = await dimmer.checkFunds({ reader: "landlord", threshold: BigInt(second.verdict.safeThreshold!) });
      assert.equal(safe.verdict.kind, "allow");
    }
  });

  it("counts every question when asked, so descending \"I can't\" answers stop at the floor", async () => {
    // The hunt's reproducer: the holder (47,000) proves 40,000, says "I can't"
    // to 60,000, 55,000 and 50,000, proves 45,000: the lender knows
    // [45,000, 50,000), exactly the 5,000 floor. Every question is reserved
    // before it is answered, so the "no" answers count and 47,000 is refused.
    const { dimmer } = await open({ funds: { maxBalance: 1_000_000n, floor: 5_000n } });
    const balance = 47_000n;
    const seen: [bigint, string][] = [];
    for (const threshold of [40_000n, 60_000n, 55_000n, 50_000n, 45_000n, 47_000n]) {
      const r = await dimmer.checkFunds({ reader: "lender", threshold, held: ["n1"] });
      seen.push([threshold, r.verdict.kind]);
      if (r.approval) await dimmer.reserve(r.approval); // then answer, yes or "I can't"
      void (balance >= threshold);
    }
    assert.deepEqual(seen, [
      [40_000n, "allow"], [60_000n, "allow"], [55_000n, "allow"], [50_000n, "allow"], [45_000n, "allow"], [47_000n, "refuse"],
    ]);
  });

  it("checks a receipt on a held payment together with funds questions", async () => {
    const { dimmer } = await open({ funds: { maxBalance: 100_000n, floor: 1_000n }, receipts: { maxPayment: 100_000n, floor: 5_000n } });
    const receipt = await dimmer.checkReceipt({ reader: "lender", payment: "pay1", min: 30_000n, note: "n9" });
    assert.equal(receipt.verdict.kind, "allow");
    await dimmer.reserve(receipt.approval!);
    // "At least 33,000?" would leave the payment in [30,000, 33,000).
    const close = await dimmer.checkFunds({ reader: "lender", threshold: 33_000n, held: ["n1", "n9"] });
    assert.equal(close.verdict.kind, "refuse");
    const apart = await dimmer.checkFunds({ reader: "lender", threshold: 36_000n, held: ["n1", "n9"] });
    assert.equal(apart.verdict.kind, "allow");
  });

  it("counts a shown amount against the balance it is part of", async () => {
    const { dimmer } = await open({ funds: { maxBalance: 100_000n, floor: 10_000n }, receipts: { maxPayment: 100_000n, floor: 5_000n } });
    const shown = await dimmer.checkReceipt({ reader: "lender", payment: "note7", min: 30_000n, note: "n7", exact: true });
    assert.equal(shown.verdict.kind, "allow");
    await dimmer.reserve(shown.approval!);
    assert.equal((await dimmer.checkFunds({ reader: "lender", threshold: 35_000n, held: ["n7"] })).verdict.kind, "refuse");
    assert.equal((await dimmer.checkFunds({ reader: "lender", threshold: 40_000n, held: ["n7"] })).verdict.kind, "allow");
  });

  it("needs receipt settings for receipts", async () => {
    const { dimmer } = await open({ funds: settings });
    await assert.rejects(dimmer.checkReceipt({ reader: "a", payment: "p", min: 1n }), (e: unknown) => e instanceof DimmerError && e.code === "invalid_request");
  });

  it("rejects a negative amount before calling the checker", async () => {
    const { dimmer } = await open({ funds: settings });
    await assert.rejects(dimmer.checkFunds({ reader: "landlord", threshold: -1n }), (e: unknown) => e instanceof DimmerError && e.code === "invalid_request");
  });
});

describe("plain-word explanations", () => {
  it("formats the safe amount the way the app shows amounts", () => {
    const text = explain({ surface: "funds", kind: "refuse", group: ["landlord"], safeThreshold: "4999000000" }, "landlord", (v) => `$${Number(BigInt(v) / 1_000_000n).toLocaleString("en-US")}`);
    assert.match(text, /Asking about up to \$4,999 is safe\./);
  });
});
