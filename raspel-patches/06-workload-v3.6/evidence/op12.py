"""Mean CU on op 12's published accepted cases for each ELF given."""
import os, sys
from struct import Struct
sys.path.insert(0, os.environ.get("FINANCE_DIR", "benchmarks/finance"))
from run import Machine  # noqa: E402
INPUT = Struct("<10Q")
OP = int(sys.argv.pop(1))
rows = [tuple(map(int, l.split(","))) for i, l in enumerate(open(sys.argv[1])) if (OP-1)*10000 <= i < OP*10000]
for elf in sys.argv[2:]:
    m = Machine(open(elf, "rb").read()); cu = []
    for r in rows:
        t = m.simulate(INPUT.pack(*r[1:11])); cu.append(t.meta().compute_units_consumed())
    print(elf, f"{sum(cu)/len(cu):.3f}", max(cu))
