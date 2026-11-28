# Changelog

All notable changes to `kantor` are documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.1.0/),
and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [0.3.0] - 2026-11-28

### Added
- Submodular pairwise information overlap discounting (`OverlapPenalty`, `ContextCompiler::compile_with_overlaps`) penalizing co-selected near-duplicate RAG chunks ($-\omega_{ab} x_a x_b$) under DAG ancestor closures and Lagrangian token-budget bisection.

## [0.2.0] - 2026-11-27

### Added
- Exact Picard (1976) maximum-weight dependency-closure solver via Dinic's $s$-$t$ min-cut + parametric bisection, capturing shared-root multi-leaf synergies missed by single-node greedy heuristics.
- Amortized $O(1)$ incremental ancestor residual maintenance (`~25x–40x` faster Lagrangian compilation) and `compile_batch` with Python GIL release (`py.allow_threads`).
- Shadow-priced long-term memory compaction & eviction (`MemoryEntry`, `compact_memory -> CompactionPlan`).
- Deterministic binary snapshots (`to_bytes` / `from_bytes` + `pickle` support).

## [0.1.0] - 2026-11-27

### Added
- Pure-Rust `kantor` crate (`#![forbid(unsafe_code)]`) implementing shadow-price and Lagrangian context compilation (`ContextCompiler`, `ContextAtom`, `TrustTier`, `DropReason`).
- Dependency-closed ancestor selection with 3-color DFS cycle/missing-dependency validation and deterministic Kahn topological ordering.
- Prefix-stable cached-atom grouping (`is_cached_prefix`, `cache_prefix_group`), multi-hop fan-out discounting ($b^d$), context-rot exponential decay, and untrusted provenance surcharges.
- Write-side discounted NPV amortization gate (`should_write -> WriteDecision`).
- `PyO3` (`abi3-py39`) Python bindings with complete PEP 484 `.pyi` stubs and `py.typed`.
