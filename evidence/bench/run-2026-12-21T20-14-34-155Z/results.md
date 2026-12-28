# Benchmarks (1000 users per seed, seeds 1, 2, 3, 4, 5)

| Surface / guard | Users | Pinned within 1% | within 10% | Useful actions allowed | Check p50 / p95 |
|---|---|---|---|---|---|
| payroll/noneKnown/W1 | 5000 | 61.9% | 61.9% | 100% | 0.00 / 0.00 ms |
| payroll/noneKnown/W2 | 5000 | 22.9% | 22.9% | 61.2% | 0.00 / 0.00 ms |
| payroll/noneKnown/W3 | 5000 | 1.2% | 1.2% | 86.1% | 1.93 / 4.03 ms |
| payroll/noneKnown/W4 | 5000 | 0% | 0% | 86.1% | 1.40 / 9.33 ms |
| payroll/oneKnownDimmerTold/W1 | 5000 | 63.4% | 63.4% | 100% | 0.00 / 0.00 ms |
| payroll/oneKnownDimmerTold/W2 | 5000 | 28.1% | 28.1% | 61.2% | 0.00 / 0.00 ms |
| payroll/oneKnownDimmerTold/W3 | 5000 | 6% | 6% | 85.8% | 1.97 / 3.84 ms |
| payroll/oneKnownDimmerTold/W4 | 5000 | 0% | 0% | 85.5% | 1.36 / 9.12 ms |
| payroll/oneKnownDimmerNotTold/W1 | 5000 | 63.4% | 63.4% | 100% | 0.00 / 0.00 ms |
| payroll/oneKnownDimmerNotTold/W2 | 5000 | 28.1% | 28.1% | 61.2% | 0.00 / 0.00 ms |
| payroll/oneKnownDimmerNotTold/W3 | 5000 | 6% | 6% | 85.8% | 1.99 / 3.92 ms |
| payroll/oneKnownDimmerNotTold/W4 | 5000 | 14.7% | 14.7% | 86.1% | 1.36 / 9.00 ms |
| multiNote/W1 | 636 | 100% | 100% | 100% | 0.00 / 0.00 ms |
| multiNote/W2 | 149 | 4% | 59.7% | 23.4% | 0.00 / 0.00 ms |
| multiNote/W3 | 0 | n/a | n/a | 0% | 0.00 / 0.00 ms |
| multiNote/W4 | 522 | 0% | 82.4% | 82.1% | 0.19 / 0.42 ms |
| agentCaps/W1 | 5000 | 100% | 100% | 100% | n/a |
| agentCaps/W2 | 5000 | 90.8% | 100% | 66.5% | n/a |
| agentCaps/W4 | 5000 | 0% | 78.2% | 42.6% | 0.12 / 0.32 ms |
| funds/W1 | 5000 | 100% | 100% | 100% | n/a |
| funds/W2 | 5000 | 9.1% | 84.2% | 0% | n/a |
| funds/W4 | 5000 | 0% | 11.4% | 11% | 0.10 / 0.29 ms |
