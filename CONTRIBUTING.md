# Contributing to `kantor`

Contributions are welcome! `kantor` enforces deterministic DAG compilation, strict prefix-before-uncached ordering invariants, and `#![forbid(unsafe_code)]`.

## Local Verification Gates

```bash
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
./.venv/bin/maturin develop --manifest-path crates/kantor-py/Cargo.toml
./.venv/bin/pytest tests/
./.venv/bin/python benchmarks/bench_depth_law.py
```

## Engineering Rules

1. Every dependency of a selected `ContextAtom` must also be selected, and cached prefix atoms must strictly precede uncached atoms.
2. Missing or cyclic dependencies must always be rejected cleanly via `KantorError` / Python `ValueError`.
3. Keep `crates/kantor` free of `pyo3`, network, and async dependencies.
