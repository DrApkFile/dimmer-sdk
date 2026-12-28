import assert from "node:assert/strict";
import { describe, it } from "node:test";
import { DimmerError, explain, type HistoryStore } from "../src/index.js";
import { open, paid, run } from "./helpers.js";

describe("payroll totals", () => {
  it("allows the first total and refuses a second that differs by one person", async () => {
    const { dimmer } = await open();
    const first = await dimmer.checkPayroll({ reader: "auditor", run: run("r1", 1, ["ada", "ben", "cy"]) });
    assert.equal(first.verdict.kind, "allow");
    assert.ok(first.approval);
    await dimmer.reserve(first.approval);

    const second = await dimmer.checkPayroll({ reader: "auditor", run: run("r2", 2, ["ada", "ben"]) });
    assert.equal(second.verdict.kind, "refuse");
    assert.equal(second.approval, null);
    if (second.verdict.kind !== "refuse") return;
    assert.deepEqual(second.verdict.exposed.map((e) => e.employee), ["cy"]);
    assert.match(explain(second.verdict, "auditor"), /cy's exact pay/);
  });

  it("lets a reader outside the group receive the second total", async () => {
    const { dimmer } = await open({ groups: { payroll: [["auditor"], ["bank"]] } });
    const first = await dimmer.checkPayroll({ reader: "auditor", run: run("r1", 1, ["ada", "ben", "cy"]) });
    await dimmer.reserve(first.approval!);
    const toBank = await dimmer.checkPayroll({ reader: "bank", run: run("r2", 2, ["ada", "ben"]) });
    assert.equal(toBank.verdict.kind, "allow");
  });

  it("treats every reader as one group by default", async () => {
    const { dimmer } = await open();
    const first = await dimmer.checkPayroll({ reader: "auditor", run: run("r1", 1, ["ada", "ben", "cy"]) });
    await dimmer.reserve(first.approval!);
    const toBank = await dimmer.checkPayroll({ reader: "bank", run: run("r2", 2, ["ada", "ben"]) });
    assert.equal(toBank.verdict.kind, "refuse");
  });

  it("refuses a one-person total, since it is that person's pay", async () => {
    const { dimmer } = await open();
    const alone = await dimmer.checkPayroll({ reader: "auditor", run: run("r1", 1, ["ada"]) });
    assert.equal(alone.verdict.kind, "refuse");
  });

  it("counts a salary the reader already knows: it can unlock someone else's", async () => {
    const { dimmer } = await open();
    const jan = await dimmer.checkPayroll({ reader: "auditor", run: run("jan", 1, ["ada", "ben", "cy", "dee"]) });
    await dimmer.reserve(jan.approval!);
    const blind = await dimmer.checkPayroll({ reader: "auditor", run: run("feb", 2, ["cy", "dee"]) });
    assert.equal(blind.verdict.kind, "allow");
    const told = await dimmer.checkPayroll({ reader: "auditor", run: run("feb", 2, ["cy", "dee"]), known: ["ben"] });
    assert.equal(told.verdict.kind, "refuse");
    if (told.verdict.kind === "refuse") assert.deepEqual(told.verdict.exposed.map((e) => e.employee), ["ada"]);
  });

  it("keeps counting a salary it was told about in every later check, even if not told again", async () => {
    const { dimmer } = await open();
    const jan = await dimmer.checkPayroll({ reader: "auditor", run: run("jan", 1, ["ada", "ben", "cy", "dee"]), known: ["ben"] });
    assert.equal(jan.verdict.kind, "allow");
    await dimmer.reserve(jan.approval!);
    const feb = await dimmer.checkPayroll({ reader: "auditor", run: run("feb", 2, ["cy", "dee"]) });
    assert.equal(feb.verdict.kind, "refuse");
    if (feb.verdict.kind === "refuse") assert.deepEqual(feb.verdict.exposed.map((e) => e.employee), ["ada"]);
  });

  it("does not count a check that was never reserved", async () => {
    const { dimmer } = await open();
    await dimmer.checkPayroll({ reader: "auditor", run: run("r1", 1, ["ada", "ben", "cy"]) });
    const second = await dimmer.checkPayroll({ reader: "auditor", run: run("r2", 2, ["ada", "ben"]) });
    assert.equal(second.verdict.kind, "allow");
  });

  it("treats a raise as a new unknown, so the old pay level stays hidden", async () => {
    const { dimmer } = await open();
    const first = await dimmer.checkPayroll({ reader: "auditor", run: run("r1", 1, ["ada", "ben"]) });
    await dimmer.reserve(first.approval!);
    const raised = await dimmer.checkPayroll({ reader: "auditor", run: run("r2", 2, ["ada", "ben"], ["ada"]) });
    assert.equal(raised.verdict.kind, "allow");
  });
});

describe("reserving approvals", () => {
  it("reserves once and reports a repeat as already reserved", async () => {
    const { dimmer } = await open();
    const checked = await dimmer.checkPayroll({ reader: "auditor", run: run("r1", 1, ["ada", "ben"]) });
    assert.equal(await dimmer.reserve(checked.approval!), "reserved");
    assert.equal(await dimmer.reserve(checked.approval!), "alreadyReserved");
  });

  it("refuses an approval older than ten minutes", async () => {
    const { dimmer, time } = await open();
    const checked = await dimmer.checkPayroll({ reader: "auditor", run: run("r1", 1, ["ada", "ben"]) });
    time.advance(10 * 60 * 1000 + 1);
    await assert.rejects(dimmer.reserve(checked.approval!), (e: unknown) => e instanceof DimmerError && e.code === "approval_expired");
  });

  it("refuses an approval whose group received something since the check", async () => {
    const { dimmer } = await open();
    const a = await dimmer.checkPayroll({ reader: "auditor", run: run("r1", 1, ["ada", "ben", "cy"]) });
    const b = await dimmer.checkPayroll({ reader: "auditor", run: run("r2", 2, ["ada", "ben"]) });
    await dimmer.reserve(a.approval!);
    await assert.rejects(dimmer.reserve(b.approval!), (e: unknown) => e instanceof DimmerError && e.code === "approval_stale");
  });

  it("accepts an approval when only another group received something", async () => {
    const { dimmer } = await open({ groups: { payroll: [["auditor"], ["bank"]] } });
    const a = await dimmer.checkPayroll({ reader: "auditor", run: run("r1", 1, ["ada", "ben"]) });
    const b = await dimmer.checkPayroll({ reader: "bank", run: run("r1", 1, ["ada", "ben"]) });
    await dimmer.reserve(b.approval!);
    assert.equal(await dimmer.reserve(a.approval!), "reserved");
  });

  it("refuses an approval made by another instance or by hand", async () => {
    const { dimmer } = await open();
    const { dimmer: other } = await open();
    const checked = await other.checkPayroll({ reader: "auditor", run: run("r1", 1, ["ada", "ben"]) });
    assert.ok(checked.approval);
    await assert.rejects(dimmer.reserve(checked.approval!), (e: unknown) => e instanceof DimmerError && e.code === "approval_unknown");
    const forged = { ...checked.approval! };
    await assert.rejects(other.reserve(forged), (e: unknown) => e instanceof DimmerError && e.code === "approval_unknown");
  });

  it("gives up with history_conflict when the store keeps rejecting writes", async () => {
    const stubborn: HistoryStore = { load: async () => null, save: async () => false };
    const { dimmer } = await open({ store: stubborn });
    const checked = await dimmer.checkPayroll({ reader: "auditor", run: run("r1", 1, ["ada", "ben"]) });
    assert.ok(checked.approval);
    await assert.rejects(dimmer.reserve(checked.approval!), (e: unknown) => e instanceof DimmerError && e.code === "history_conflict");
  });

  it("fails closed on a corrupted history document", async () => {
    const broken: HistoryStore = { load: async () => ({ revision: 1, value: "{\"version\":2}" }), save: async () => true };
    const { dimmer } = await open({ store: broken });
    await assert.rejects(dimmer.checkPayroll({ reader: "auditor", run: run("r1", 1, ["ada"]) }), (e: unknown) => e instanceof DimmerError && e.code === "internal");
  });
});

describe("input checks", () => {
  it("names the bad field", async () => {
    const { dimmer } = await open();
    await assert.rejects(
      dimmer.checkPayroll({ reader: "auditor\u0000", run: run("r1", 1, ["ada"]) }),
      (e: unknown) => e instanceof DimmerError && e.code === "invalid_request" && /payroll\.reader/.test(e.message)
    );
    await assert.rejects(
      dimmer.checkPayroll({ reader: "auditor", run: { id: "r1", period: 1, payments: [] } }),
      (e: unknown) => e instanceof DimmerError && e.code === "invalid_request"
    );
  });

  it("passes the checker's own refusal through as an error code", async () => {
    const { dimmer } = await open();
    const r1 = await dimmer.checkPayroll({ reader: "auditor", run: run("r1", 1, ["ada", "ben"]) });
    await dimmer.reserve(r1.approval!);
    await assert.rejects(
      dimmer.checkPayroll({ reader: "auditor", run: run("r1", 1, ["ada"]) }),
      (e: unknown) => e instanceof DimmerError && e.code === "invalid_request"
    );
  });
});

describe("Duke's three cases", () => {
  it("matches pay by amount, so a raise in a withheld month does not hide a later difference", async () => {
    const { dimmer } = await open();
    const jan = await dimmer.checkPayroll({ reader: "accountant", run: paid("jan", 1, { ada: 3000n, ben: 2800n, cy: 3200n }) });
    await dimmer.reserve(jan.approval!);
    // February (Ada at 3,500) is never proved. March puts Ada back on 3,000 and Cy has left.
    const mar = await dimmer.checkPayroll({ reader: "accountant", run: paid("mar", 3, { ada: 3000n, ben: 2800n }) });
    assert.equal(mar.verdict.kind, "refuse");
    if (mar.verdict.kind === "refuse") assert.deepEqual(mar.verdict.exposed.map((e) => e.employee), ["cy"]);
    // A real change of pay in March is a new unknown, so nothing is pinned.
    const marRaised = await dimmer.checkPayroll({ reader: "accountant", run: paid("mar", 3, { ada: 3500n, ben: 2800n }) });
    assert.equal(marRaised.verdict.kind, "allow");
  });

  it("keeps amounts off the stored history: only hashes of pay levels are saved", async () => {
    const { dimmer, store } = await open();
    const jan = await dimmer.checkPayroll({ reader: "accountant", run: paid("jan", 1, { ada: 3141n, ben: 2718n }) });
    await dimmer.reserve(jan.approval!);
    const saved = (await store.load("dimmer/v1/payroll"))!.value;
    assert.doesNotMatch(saved, /3141|2718/);
    assert.match(saved, /"pay":"[0-9a-f]{32}"/);
  });

  it("counts a known total of several people, and remembers it", async () => {
    const { dimmer } = await open();
    const jan = await dimmer.checkPayroll({
      reader: "accountant",
      run: paid("jan", 1, { ada: 1000n, ben: 2000n, cy: 3000n, dee: 4000n }),
      known: [{ total: [{ employee: "ada" }, { employee: "ben" }] }],
    });
    // Ada and Ben's total, with January's total, gives Cy and Dee together only.
    assert.equal(jan.verdict.kind, "allow");
    await dimmer.reserve(jan.approval!);
    // February drops Dee: no new fact is passed, but the total is remembered,
    // so February minus Ada-and-Ben is Cy's pay.
    const feb = await dimmer.checkPayroll({ reader: "accountant", run: paid("feb", 2, { ada: 1000n, ben: 2000n, cy: 3000n }) });
    assert.equal(feb.verdict.kind, "refuse");
    if (feb.verdict.kind === "refuse") assert.deepEqual(feb.verdict.exposed.map((e) => e.employee).sort(), ["cy", "dee"]);
  });

  it("counts a known raise size between two runs", async () => {
    const { dimmer } = await open();
    const jan = await dimmer.checkPayroll({ reader: "accountant", run: paid("jan", 1, { ada: 3000n, ben: 2800n, cy: 3200n }) });
    await dimmer.reserve(jan.approval!);
    const run3 = paid("mar", 3, { ada: 3300n, ben: 2800n });
    assert.equal((await dimmer.checkPayroll({ reader: "accountant", run: run3 })).verdict.kind, "allow");
    const raise = { total: [{ employee: "ada" }, { employee: "ada", run: "jan", times: -1 }] };
    assert.equal((await dimmer.checkPayroll({ reader: "accountant", run: run3, known: [raise] })).verdict.kind, "refuse");
  });

  it("reserves before sharing: a failed write means nothing may be shared, and nothing is counted", async () => {
    let failWrites = true;
    const inner = new Map<string, { revision: number; value: string }>();
    const flaky: HistoryStore = {
      load: async (k) => inner.get(k) ?? null,
      save: async (k, v, expected) => {
        if (failWrites) throw new Error("disk full");
        const cur = inner.get(k)?.revision ?? 0;
        if (cur !== expected) return false;
        inner.set(k, { revision: cur + 1, value: v });
        return true;
      },
    };
    const { dimmer } = await open({ store: flaky });
    const jan = await dimmer.checkPayroll({ reader: "accountant", run: run("jan", 1, ["ada", "ben", "cy"]) });
    await assert.rejects(dimmer.reserve(jan.approval!));
    failWrites = false;
    assert.equal(await dimmer.reserve(jan.approval!), "reserved");
    // Once reserved it counts, whatever happens to the share afterwards.
    const feb = await dimmer.checkPayroll({ reader: "accountant", run: run("feb", 2, ["ada", "ben"]) });
    assert.equal(feb.verdict.kind, "refuse");
  });

  it("an approval that expired before it was reserved cannot be reserved, so it cannot be shared", async () => {
    const { dimmer, time } = await open();
    const jan = await dimmer.checkPayroll({ reader: "accountant", run: run("jan", 1, ["ada", "ben", "cy"]) });
    time.advance(11 * 60 * 1000);
    await assert.rejects(dimmer.reserve(jan.approval!), (e: unknown) => e instanceof DimmerError && e.code === "approval_expired");
  });

  it("a reservation stays counted after the approval would have expired", async () => {
    const { dimmer, time } = await open();
    const jan = await dimmer.checkPayroll({ reader: "accountant", run: run("jan", 1, ["ada", "ben", "cy"]) });
    await dimmer.reserve(jan.approval!);
    time.advance(24 * 60 * 60 * 1000);
    const feb = await dimmer.checkPayroll({ reader: "accountant", run: run("feb", 2, ["ada", "ben"]) });
    assert.equal(feb.verdict.kind, "refuse");
  });

  it("cancel takes back a reservation whose share never happened", async () => {
    const { dimmer } = await open();
    const jan = await dimmer.checkPayroll({ reader: "accountant", run: run("jan", 1, ["ada", "ben", "cy"]) });
    assert.equal(await dimmer.cancel(jan.approval!), "notReserved");
    await dimmer.reserve(jan.approval!);
    assert.equal(await dimmer.cancel(jan.approval!), "cancelled");
    assert.equal(await dimmer.cancel(jan.approval!), "notReserved");
    const feb = await dimmer.checkPayroll({ reader: "accountant", run: run("feb", 2, ["ada", "ben"]) });
    assert.equal(feb.verdict.kind, "allow");
  });

  it("only the instance that issued an approval can cancel it", async () => {
    const { dimmer, store } = await open();
    const other = await (await import("../src/index.js")).Dimmer.open({ store });
    const jan = await dimmer.checkPayroll({ reader: "accountant", run: run("jan", 1, ["ada", "ben", "cy"]) });
    await dimmer.reserve(jan.approval!);
    await assert.rejects(other.cancel(jan.approval!), (e: unknown) => e instanceof DimmerError && e.code === "approval_unknown");
  });

  it("two tabs checking the same reader at once: only the first reservation wins", async () => {
    const { dimmer, store } = await open();
    const tab2 = await (await import("../src/index.js")).Dimmer.open({ store });
    const a = await dimmer.checkPayroll({ reader: "accountant", run: run("jan", 1, ["ada", "ben", "cy"]) });
    const b = await tab2.checkPayroll({ reader: "accountant", run: run("feb", 2, ["ada", "ben"]) });
    assert.equal(a.verdict.kind, "allow");
    assert.equal(b.verdict.kind, "allow");
    await dimmer.reserve(a.approval!);
    await assert.rejects(tab2.reserve(b.approval!), (e: unknown) => e instanceof DimmerError && e.code === "approval_stale");
  });
});

describe("review findings", () => {
  it("two tabs reserving releases to readers neither had seen: the second reruns its check and is refused", async () => {
    const { dimmer, store } = await open();
    const tab2 = await (await import("../src/index.js")).Dimmer.open({ store });
    const a = await dimmer.checkPayroll({ reader: "accountant", run: run("jan", 1, ["ada", "ben", "cy"]) });
    const b = await tab2.checkPayroll({ reader: "tax", run: run("feb", 2, ["ada", "ben"]) });
    assert.equal(a.verdict.kind, "allow");
    assert.equal(b.verdict.kind, "allow");
    await dimmer.reserve(a.approval!);
    await assert.rejects(tab2.reserve(b.approval!), (e: unknown) => e instanceof DimmerError && e.code === "approval_stale");
  });

  it("a reservation for another group since the check is rechecked and still goes in", async () => {
    const groups = { payroll: [["accountant"], ["bank"]] };
    const { dimmer, store } = await open({ groups });
    const tab2 = await (await import("../src/index.js")).Dimmer.open({ store, groups });
    const a = await dimmer.checkPayroll({ reader: "accountant", run: run("jan", 1, ["ada", "ben", "cy"]) });
    const b = await tab2.checkPayroll({ reader: "bank", run: run("feb", 2, ["ada", "ben"]) });
    await dimmer.reserve(a.approval!);
    assert.equal(await tab2.reserve(b.approval!), "reserved");
  });

  it("a fact told for one reader does not count for a reader in another group", async () => {
    const { dimmer } = await open({ groups: { payroll: [["ada-herself"], ["tax"]] } });
    const toAda = await dimmer.checkPayroll({ reader: "ada-herself", run: run("jan", 1, ["ada", "ben", "cy"]), known: ["ada"] });
    assert.equal(toAda.verdict.kind, "allow");
    await dimmer.reserve(toAda.approval!);
    const solo = await dimmer.checkPayroll({ reader: "tax", run: run("feb", 2, ["ada"]) });
    assert.equal(solo.verdict.kind, "refuse");
  });

  it("a run that a later known total names can't be cancelled", async () => {
    const { dimmer } = await open();
    const jan = await dimmer.checkPayroll({ reader: "accountant", run: paid("jan", 1, { ada: 3000n, ben: 2800n, cy: 3100n }) });
    await dimmer.reserve(jan.approval!);
    const feb = await dimmer.checkPayroll({
      reader: "accountant",
      run: paid("feb", 2, { ada: 3300n, ben: 2800n, cy: 3100n }),
      known: [{ total: [{ employee: "ada" }, { employee: "ada", run: "jan", times: -1 }] }],
    });
    await dimmer.reserve(feb.approval!);
    await assert.rejects(dimmer.cancel(jan.approval!), (e: unknown) => e instanceof DimmerError && e.code === "reservation_in_use");
    // Checks keep working.
    const mar = await dimmer.checkPayroll({ reader: "accountant", run: paid("mar", 3, { ada: 3300n, ben: 2800n, cy: 3100n }) });
    assert.ok(mar.verdict.kind === "allow" || mar.verdict.kind === "refuse");
  });

  it("history from before pay was matched by amount stops payroll checks with history_outdated", async () => {
    const { store } = await open();
    const old = { version: 1, entries: [{ id: "x", at: 1, readers: ["accountant"], release: { reader: "accountant", run: { id: "jan", period: 1, payments: [{ employee: "ada" }, { employee: "ben", raised: true }] } }, known: ["ada"] }] };
    await store.save("dimmer/v1/payroll", JSON.stringify(old), 0);
    const { Dimmer } = await import("../src/index.js");
    const d = await Dimmer.open({ store });
    await assert.rejects(d.checkPayroll({ reader: "accountant", run: run("feb", 2, ["ada", "ben"]) }), (e: unknown) => e instanceof DimmerError && e.code === "history_outdated");
  });

  it("rejects agent and funds settings the checker could never count, when Dimmer opens", async () => {
    const { Dimmer, MemoryHistoryStore } = await import("../src/index.js");
    await assert.rejects(Dimmer.open({ store: new MemoryHistoryStore(), funds: { maxBalance: 10n ** 30n, floor: 1000n } }), (e: unknown) => e instanceof DimmerError && e.code === "invalid_request");
    await assert.rejects(Dimmer.open({ store: new MemoryHistoryStore(), agentCaps: { maxCap: 10n ** 12n, floor: 2n ** 33n } }), (e: unknown) => e instanceof DimmerError && e.code === "invalid_request");
    await Dimmer.open({ store: new MemoryHistoryStore(), funds: { maxBalance: 10n ** 30n, floor: 10n ** 21n, unit: 10n ** 18n } });
  });
});
