# Changelog

All notable changes to `kantor` are documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.1.0/),
and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## Unreleased

- Suite hygiene: added `deny.toml`, set crate `homepage` to `https://david-engelmann.github.io/scalepan/`, linked `cambist v1.0.0` + live WASM playground and the `scalepan` empirical report site, and decoupled `macos` from blocking GitHub Release creation in `release.yml`.

## [0.4.3] - 2026-12-10

### Changed
- Updated `README.md` (`Did It Actually Work`) and `assets/money-shot.svg` with strong-baseline `scalepan` v0.5 margins, multi-seed spreads, and honest verdicts.
- Removed the redundant `package.homepage` key from `crates/kantor/Cargo.toml` to eliminate the Cargo manifest warning.

## [Unreleased]

### Changed
- Launch-readiness packaging & polish: `crates/kantor/LICENSE` for clean `.crate` archives, Python package `__version__`, live CI badge in `README.md`, automated GitHub Release artifact upload in `release.yml`, `__repr__` across stateful Python classes.
- Upgraded `kantor-py` Python bindings from `pyo3 0.24` to `pyo3 0.30.1` (`abi3-py39`), added `docs/` API reference, `docs/how-it-works.md`, `examples/overlaps_and_memory.py`, and refreshed `assets/demo.svg` via `docs/demo/capture.py`.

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
- Phase 1 correctness hardening (brief §5, gates G1-G4):
  `crates/kantor/tests/phase1_oracles.rs` (8 tests) checks the
  dependency-closure selection against brute-force enumeration
  of all closed subsets (n <= 12) - the engine's net objective
  equals the brute-force optimum on 300 random DAG instances
  with cache discounts and untrusted surcharges active - plus
  full raw/effective/cache-savings accounting identities, budget
  feasibility with gain monotonicity across a budget ladder, the
  overlap path's closure and accounting with the empty-overlaps
  shortcut equal to `compile`, the `should_write` present-value
  closed form at decay 0, general decay, and decay 1, the
  `compact_memory` density-greedy rule recomputed independently
  on 100 instances, and a 10,000-mutation `from_bytes` fuzz that
  must never panic. Test counts: **12 Rust** (4 unit + 8
  integration), **12 Python**.

## [0.4.2] - 2026-12-09

### Documentation
- Added one-line `pip install kantor` and `cargo add kantor` install commands to the top of the `README.md` quickstart, `docs/README.md`, and `docs.rs` crate docs.

## [0.4.1] - 2026-12-08

### Fixed
- Switched relative `README.md` asset and documentation links to canonical GitHub URLs so images and links render on `crates.io` and PyPI.

### Changed
- Added `homepage` metadata to `crates/kantor/Cargo.toml` and updated `Cargo.lock` (`serde` / `serde_core` `1.0.230` and `serde_json` (`1.0.157`)).

## [0.4.0] - 2026-12-01

### Added
- `DropReason::Redundant`: the overlap compiler now attributes
  a drop to redundancy when the atom would have been selected at
  the same shadow price with the overlap penalties zeroed (one
  extra counterfactual greedy run per compile). The existing
  labels are undisturbed. Only atoms previously labelled
  `BelowShadowPrice` that the penalty-free run selects change.
  The attribution is at the level of the run, not of an
  individual penalty: an atom can inherit the label because
  its closure-mates were penalty-excluded, or because a
  dependent the penalty-free run packed would have dragged
  it in as an ancestor.
  Python binding `DropReason.Redundant` (value 3), and the serde name
  `Redundant` appended without renaming existing variants.
- Minoux lazy-greedy overlap compiler: candidates carry an
  upper bound on their marginal density (the best single-atom
  density in the closure. A closure's density is an
  effective-token-weighted average of its atoms' densities, and
  overlap loss and the rot multiplier only push it down), rounds
  pop in bound order and stop once the best evaluated density
  beats every outstanding bound by more than the density
  epsilon. Freshly evaluated densities serve as bounds only
  while the candidate's closure is unchanged. The key reverts
  to the static bound eagerly when a closure atom is selected
  (a shrunken closure can be denser than a stale key, and the
  heap order the stop rule trusts covers every live key, not
  just the top one. The randomized oracle caught exactly this
  in an earlier draft of the design). Exact agreement with the
  naive scan is pinned on 200 randomized instances across
  shadow prices, rot on/off, hard budgets and seeded fills. On
  tie-heavy instances either epsilon-tied winner is a valid
  greedy choice and utilities can differ, as they can between
  any two tie-breaks of the same greedy rule.
- `benchmarks/bench_rag_dedup.py` with results in
  `benchmarks/results/dedup_latest.json`: kantor against a
  maximal-marginal-relevance baseline (lambda 0.5, the
  strongest of the canonical settings tried) on a deterministic
  near-duplicate corpus. At n = 500 kantor packs utility
  337.44 (38 chunks, 5,717 tokens) against MMR's 251.21
  (13 chunks, 5,795 tokens). Candidate evaluations versus the
  naive scan: 19.0x fewer unconstrained (1,197 vs 22,694) and
  11.0x fewer under a hard budget (1,090 vs 12,028),
  deterministic counts pinned by a unit test. Wall clock for
  the full budgeted compile, min of 15 runs with both builds
  interleaved on one shared VM (record in
  `benchmarks/results/dedup_ab.json`): 6.86 ms lazy vs 34.62 ms naive
  at n = 500 (5.0x) and 17.56 ms vs 428.74 ms at n = 1000
  (24x). The brief's 10x wall-clock bar at n = 500 is met on
  evaluation counts and at n = 1000, and missed at n = 500
  (5.0x), where per-evaluation heap overhead and the fixed
  costs of the 28-probe budget bisection dilute the scan's
  algorithmic win. Medians on this VM swing several-fold with
  load, so minima are the reported statistic.
- Oracles: `crates/kantor/tests/phase2_lazy.rs` (5 tests:
  Redundant attribution with and without a budget, unreachable
  without penalties and from plain `compile`, serde roundtrip
  and pre-0.4.0 payload compatibility) and four unit tests
  (lazy-vs-naive exact agreement, duplicate-tie packing,
  evaluation counts, NaN-density ineligibility). The lazy
  compiler's exactness claim is scoped to finite densities:
  a candidate whose adjusted gain and effective tokens both
  overflow to +inf has a NaN density and is treated as
  ineligible, where the pre-0.4.0 scan accidentally selected
  it. The evaluation counter behind the
  counts is thread-local, so the pinned figures hold under
  parallel test runs, and both greedy implementations share
  one run-finishing accounting path. The pre-existing Python overlap test's
  expectation for the near-duplicate chunk moves from
  `BelowShadowPrice` to `Redundant`, which is the attribution
  this release exists to make. Test counts: **21 Rust**
  (8 unit + 13 integration), **13 Python**.
- `benchmarks/results/latest.json` refreshed at 0.4.0: the
  depth-law headline reproduces exactly (retained utility
  43.884, 100.0% untrusted rejection). Runtime figures are
  this VM's, measured under heavy shared load.

## [0.3.0] - 2026-11-28

### Added
- Submodular pairwise information overlap discounting (`OverlapPenalty`, `ContextCompiler::compile_with_overlaps`) penalizing co-selected near-duplicate RAG chunks ($-\omega_{ab} x_a x_b$) under DAG ancestor closures and Lagrangian token-budget bisection.

## [0.2.0] - 2026-11-27

### Added
- Exact Picard (1976) maximum-weight dependency-closure solver via Dinic's $s$-$t$ min-cut + parametric bisection, capturing shared-root multi-leaf synergies missed by single-node greedy heuristics.
- Amortized $O(1)$ incremental ancestor residual maintenance (`~25x-40x` faster Lagrangian compilation) and `compile_batch` with Python GIL release (`py.allow_threads`).
- Shadow-priced long-term memory compaction & eviction (`MemoryEntry`, `compact_memory -> CompactionPlan`).
- Deterministic binary snapshots (`to_bytes` / `from_bytes` + `pickle` support).

## [0.1.0] - 2026-11-27

### Added
- Pure-Rust `kantor` crate (`#![forbid(unsafe_code)]`) implementing shadow-price and Lagrangian context compilation (`ContextCompiler`, `ContextAtom`, `TrustTier`, `DropReason`).
- Dependency-closed ancestor selection with 3-color DFS cycle/missing-dependency validation and deterministic Kahn topological ordering.
- Prefix-stable cached-atom grouping (`is_cached_prefix`, `cache_prefix_group`), multi-hop fan-out discounting ($b^d$), context-rot exponential decay, and untrusted provenance surcharges.
- Write-side discounted NPV amortization gate (`should_write -> WriteDecision`).
- `PyO3` (`abi3-py39`) Python bindings with complete PEP 484 `.pyi` stubs and `py.typed`.
