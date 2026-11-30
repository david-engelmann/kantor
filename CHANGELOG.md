# Changelog

All notable changes to `kantor` are documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.1.0/),
and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [Unreleased]

### Added
- Census charges A2 and G3 executed (docs/ogs-a2-g3.md):
  GLiNER2.5 with OGS-derived schemas over a fixed 12-document
  corpus scores entity F1 0.827 strict (0.946 span-only) and
  relation F1 0.566 against hand-checked gold; the G3 pipeline
  comparison puts kantor's compile (sub-millisecond to 62 ms,
  packet utility 81.0 vs gold 83.5 at a binding budget) beside
  LightRAG indexing (307 s, PPR 5/6) and Cognee cognify
  (209 s, PPR 4/6 typed over its raw graph), with HippoRAG's
  Personalized PageRank as the common query-side reference.
  Artifacts under examples/ogs (a2-*, g3_*).
- Phase 1 correctness hardening (brief §5, gates G1–G4):
  `crates/kantor/tests/phase1_oracles.rs` (8 tests) checks the
  dependency-closure selection against brute-force enumeration
  of all closed subsets (n <= 12) — the engine's net objective
  equals the brute-force optimum on 300 random DAG instances
  with cache discounts and untrusted surcharges active — plus
  full raw/effective/cache-savings accounting identities, budget
  feasibility with gain monotonicity across a budget ladder, the
  overlap path's closure and accounting with the empty-overlaps
  shortcut equal to `compile`, the `should_write` present-value
  closed form at decay 0, general decay, and decay 1, the
  `compact_memory` density-greedy rule recomputed independently
  on 100 instances, and a 10,000-mutation `from_bytes` fuzz that
  must never panic. Test counts: **12 Rust** (4 unit + 8
  integration), **12 Python**.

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
