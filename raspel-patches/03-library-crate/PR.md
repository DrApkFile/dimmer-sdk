Fork branch: `pr/03-library-crate`

# Title

Expose the checker as a library with an injectable solver

# Description

## Before
Raspel's checker is only reachable as the `raspelc` command: it prints its verdicts and starts a `z3` process. A wallet, a server or a browser extension that wants to check a disclosure before sharing has to shell out, and can't run it at all where processes don't exist (WebAssembly in a browser).

## After
```rust
let report = raspel::api::prove(policy, program, raspel::api::Integers::Mathematical)?;
if !report.verified { /* refuse, show report.lines */ }

// Somewhere without processes: answer SMT-LIB scripts yourself (or refuse them).
raspel::api::with_solver(|script| my_solver(script), || raspel::api::prove(policy, program, Integers::Machine));
```
The library builds for `wasm32-unknown-unknown` without warnings.

## What the change does
- Moves the compiler into a library crate (`raspel`, `src/lib.rs`) and keeps `raspelc` as a three-line binary over `raspel::main_entry`. No behaviour of the command changes.
- Adds `raspel::api`: `prove` runs the same proof as `raspelc prove` and returns the lines in a `Report` instead of printing them; `with_solver` answers every SMT-LIB script on the current thread with a caller-supplied function. Its answers go through the same validation as Z3's, and an error or `unknown` never verifies.
- Marks two Unix-only items so the wasm build is clean.

## How it was checked
- `cargo test`: 71 passed (two new api tests). Python suite: 324 passed, 7 skipped (macOS-only). `scripts/alpha.sh` passes. fmt and clippy clean.
- `cargo build --target wasm32-unknown-unknown` builds with no warnings.
