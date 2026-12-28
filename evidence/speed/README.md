# Speed pass evidence (21 Dec 2026)

All runs use the Raspel finance harness (`benchmarks/finance/run.py`, `check_abi.py`, `compare.py`, `holdout.py`) with Python 3.14.6 and solders 0.29.0, and the EVM harness with Node 22.24.0 and EthereumJS EVM 10.1.2. The same setup first reproduced the launch's `paired.json`, `holdout.json` and EVM `summary.json`/`holdout.json` byte for byte (EVM apart from the node and worker fields), so differences below come from the programs.

| File | What it is |
| --- | --- |
| `launch-reproduced-paired.json` | Launch ELF vs Rootbit 3.5, identical to Raspel's published `paired.json` |
| `speed-paired.json`, `speed-second-draw.json` | Raspel with the two dead checks dropped vs Rootbit 3.5, both seeds |
| `rootbit-same-fixes.log` | Rootbit 3.5 with the same two checks dropped, published inputs |
| `raspel-v36.log`, `rootbit-v36.log` | Both ports with ops 12/13 saturating (workload v3.6), published inputs |
| `evm-speed-summary.json`, `evm-speed-second.json`, `evm-pairs-speed.txt` | EVM gas for the leaner port vs Solidity and Vyper |
| `elf-sha256.txt` | SHA-256 of every ELF measured |

| Published inputs, accepted | Mean CU | P95 | ELF bytes |
| --- | ---: | ---: | ---: |
| Raspel as launched | 130.698 | 342 | 8,256 |
| **Raspel, dead checks dropped** | **129.413** | **338** | **8,080** |
| Rootbit 3.5 range | 139.963 | 359 | 8,392 |
| Rootbit 3.5 range, same checks dropped | 138.108 | 357 | 8,168 |
| Raspel, workload v3.6 | 129.537 | 338 | 8,096 |
| Rootbit, workload v3.6 | 138.285 | 357 | 8,176 |

Second draw (seed 2355215315485389665): Raspel 129.426 mean, P95 338; Rootbit 139.967, P95 360.
