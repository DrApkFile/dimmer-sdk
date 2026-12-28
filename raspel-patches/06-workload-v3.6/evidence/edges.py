import os
"""Workload v3.6 edge check: ops 12 and 13 near the old wraparound, on both ELFs, against the patched oracle.

Usage: python -I edges.py ORACLE_DIR RASPEL.so ROOTBIT.so [--old-oracle DIR]
Prints one line per case where any implementation disagrees with the oracle, then a summary.
"""
import importlib.util, random, sys
from struct import Struct
sys.path.insert(0, os.environ.get("FINANCE_DIR", "benchmarks/finance"))
from run import Machine, KEY  # noqa: E402

INPUT, OUTPUT = Struct("<10Q"), Struct("<6Q")
U = 2**64 - 1

def load(path):
    spec = importlib.util.spec_from_file_location("oracle", f"{path}/oracle.py")
    mod = importlib.util.module_from_spec(spec); spec.loader.exec_module(mod)
    return mod.oracle

def cases(seed=36):
    r = random.Random(seed)
    top = 13176245766935
    out = []
    # op 12: (op, v1, requested, loaded, heap, price, signatures, ...)
    for price in [top, top - 1, top - 2, top + 1, U, 0, 1, 999_999, 1_000_000]:
        for units in [1_400_000, 1_399_999, 1, 0, 1_000_000, 2**32 - 1]:
            out.append((12, 0, units, 1, 32768, price, 1, 0, 0, 0))
    for _ in range(4000):
        price = r.choice([r.randrange(top - 10**7, top + 1), r.randrange(0, top + 1), r.randrange(top, U)])
        out.append((12, r.randrange(2), r.randrange(2**32), r.randrange(1, 2**32), r.randrange(32, 257) * 1024,
                    price, r.randrange(1, 65536), 0, 0, 0))
    # op 13: (op, signers, ed, k1, r1, writes, data, units, loaded, tip)
    cap = 2**40 - 1
    for tip in [U, U - 2500, U - 122_430_000, cap, cap - 2500, cap - 2501, 0, 10**12]:
        for s in [1, 12]:
            out.append((13, s, 0, 0, 0, 0, 0, 0, 0, tip))
            out.append((13, s, 16320, 16320, 16320, 64, 65535, 1_400_000, 2**26, tip))
    for _ in range(4000):
        tip = r.choice([r.randrange(U - 10**9, U + 1), r.randrange(cap - 10**9, cap + 10**9), r.randrange(U + 1)])
        out.append((13, r.randrange(1, 13), r.randrange(16321), r.randrange(16321), r.randrange(16321), r.randrange(65),
                    r.randrange(2**20), r.randrange(1_400_001), r.randrange(2**26 + 1), tip))
    return out

def run(elf_path, rows):
    m = Machine(open(elf_path, "rb").read())
    res = []
    for row in rows:
        t = m.simulate(INPUT.pack(*row))
        try:
            data = dict(t.post_accounts())[KEY].data
            res.append(OUTPUT.unpack(data) if not hasattr(t, "err") else None)
        except Exception:
            res.append(None)
    return res

def main():
    oracle = load(sys.argv[1]); old = load(sys.argv[sys.argv.index("--old-oracle") + 1]) if "--old-oracle" in sys.argv else None
    rows = cases()
    want = [oracle(list(r)) for r in rows]
    impls = {"raspel": run(sys.argv[2], rows), "rootbit": run(sys.argv[3], rows)}
    bad = 0; changed = 0
    for i, row in enumerate(rows):
        exp = want[i]; exp = None if exp[0] != 1 else tuple(exp)
        if old is not None:
            o = old(list(row)); o = None if o[0] != 1 else tuple(o)
            changed += o != exp
        for name, got in impls.items():
            if got[i] != exp:
                bad += 1
                if bad <= 10: print("MISMATCH", name, row, "got", got[i], "want", exp)
    print(f"{len(rows)} cases, {sum(e[0] == 1 for e in want)} accepted by the oracle, "
          f"{changed} whose expected output changed from v3.5, {bad} mismatches")
    sys.exit(1 if bad else 0)

main()
