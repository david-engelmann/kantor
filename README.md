<div align="center">

![kantor — Shadow-Price Context & Graph Compiler](./assets/banner.jpg)

# kantor

**Shadow-priced, dependency-closed context compilation and memory write amortization for multi-hop agent RAG.**

[![Crates.io](https://img.shields.io/crates/v/kantor.svg?style=flat-square&logo=rust)](https://crates.io/crates/kantor)
[![PyPI](https://img.shields.io/pypi/v/kantor.svg?style=flat-square&logo=python&logoColor=white)](https://pypi.org/project/kantor/)
[![Python 3.9+](https://img.shields.io/badge/python-3.9%2B%20(abi3)-3776AB?style=flat-square&logo=python&logoColor=white)](https://pypi.org/project/kantor/)
[![unsafe forbidden](https://img.shields.io/badge/unsafe-forbidden-10B981?style=flat-square&logo=rust)](./crates/kantor/src/lib.rs)
[![License: MIT](https://img.shields.io/badge/license-MIT-F59E0B?style=flat-square)](./LICENSE)

[**Quickstart**](#quickstart) · [**Money Shot & Benchmarks**](#benchmark-50-three-hop-knowledge-graph-workloads) · [**Mathematical Spec**](#mathematical-specification) · [**API Reference**](#api-reference) · [**Agent Economics Suite**](#the-agent-economics-suite)

</div>

---

## Why `kantor` Exists

Naive cosine-similarity Top-$K$ retrieval prices every token at $1.0$ and treats chunks as independent bags of text. On real multi-hop knowledge graphs and agent workspaces, Top-$K$ fails in four ways simultaneously:
1. **Orphaned Graph Leaves:** Admits high-similarity 3-hop leaves while dropping the 1-hop schema and 2-hop entity ancestors needed to interpret them.
2. **KV-Cache Thrash:** Interleaves dynamic retrieved chunks ahead of cached system/schema prefixes, destroying 90% KV-cache discounts.
3. **Unpriced Fan-Out & Context Rot:** Fails to discount multi-hop branching dilution ($b^d$) or long-context attention decay past $T_{\text{rot}}$.
4. **Prompt Spam & Memory Bloat:** Admits untrusted external web chunks at the same price as trusted context and writes ephemeral notes into long-term memory without checking read amortization.

Named after Leonid **Kantorovich**'s duality and *shadow prices*, `kantor` compiles dependency-closed ancestor sets against a token shadow price $\lambda$ (or binary-searched Lagrangian multiplier $\lambda^*$ under a hard token budget), emits cached prefix groups strictly first in topological order, penalizes `ExternalUntrusted` distractors, and gates memory writes via discounted read NPV (`should_write`).

![kantor 3-hop context compilation money shot](./assets/money-shot.svg)

---

## Live Terminal Session

![kantor live terminal session](./assets/demo.svg)

---

## Installation

### Python (`PyPI` — prebuilt `abi3` wheels)

```bash
pip install kantor
# or with uv:
uv add kantor
```

### Rust (`crates.io` — zero Python dependencies)

```bash
cargo add kantor
```

---

## Quickstart

### Python

```python
from kantor import ContextAtom, ContextCompiler, TrustTier

compiler = ContextCompiler(
    shadow_price=0.0085,
    cache_discount=0.10,
    untrusted_surcharge=1.60,
    rot_threshold=3_600,
    rot_rate=1.20,
)

atoms = [
    ContextAtom("sys_core", tokens=600, expected_gain=4.5,
                cache_prefix_group="system", is_cached_prefix=True, trust_tier=TrustTier.Trusted),
    ContextAtom("kg_schema", tokens=500, expected_gain=3.8,
                cache_prefix_group="schema", is_cached_prefix=True, dependencies=["sys_core"]),
    ContextAtom("hop1_entity", tokens=160, expected_gain=9.0,
                hop_depth=1, branching_factor=3.2, trust_tier=TrustTier.Internal, dependencies=["kg_schema"]),
    ContextAtom("web_distractor", tokens=280, expected_gain=14.0,
                hop_depth=2, branching_factor=3.2, trust_tier=TrustTier.ExternalUntrusted),
]

packet = compiler.compile(atoms, budget_tokens=4_000)
print(packet.selected_ids, packet.effective_tokens, packet.dropped)

# Write-side memory amortization gate
decision = compiler.should_write(write_tokens=120, expected_reads=6, gain_per_read=1.2, decay_rate=0.10)
assert decision.approved
```

### Rust

```rust
use kantor::{ContextAtom, ContextCompiler, TrustTier};

fn main() -> Result<(), kantor::KantorError> {
    let compiler = ContextCompiler::new(0.01, 0.1, 1.5, Some(3600), 1.2)?;
    let atoms = vec![
        ContextAtom::new("sys", 400, 3.0, 0, 1.0, Some("system".into()), true, TrustTier::Trusted, vec![])?,
        ContextAtom::new("hop1", 150, 8.0, 1, 2.5, None, false, TrustTier::Internal, vec!["sys".into()])?,
    ];
    let packet = compiler.compile(&atoms, Some(4000))?;
    assert_eq!(packet.selected_ids, vec!["sys", "hop1"]);
    Ok(())
}
```

### New in v0.3.0: Near-Duplicate Discounting (`compile_with_overlaps`)

```python
from kantor import ContextAtom, ContextCompiler, OverlapPenalty

compiler = ContextCompiler(shadow_price=0.02)
atoms = [
    ContextAtom("chunk_a", tokens=100, expected_gain=6.0),
    ContextAtom("chunk_a_dup", tokens=100, expected_gain=5.8),
    ContextAtom("chunk_b", tokens=100, expected_gain=4.5),
]
pkt = compiler.compile_with_overlaps(
    atoms, [OverlapPenalty("chunk_a", "chunk_a_dup", penalty=4.8)], budget_tokens=200
)
print(pkt.selected_ids)  # ['chunk_a', 'chunk_b']: the near-duplicate is discounted out
```

```rust
use kantor::{ContextAtom, ContextCompiler, OverlapPenalty, TrustTier};

let compiler = ContextCompiler::new(0.02, 0.1, 1.5, None, 0.0).unwrap();
let atom = |id: &str, gain: f64| {
    ContextAtom::new(id, 100, gain, 0, 1.0, None, false, TrustTier::Internal, vec![]).unwrap()
};
let atoms = vec![atom("chunk_a", 6.0), atom("chunk_a_dup", 5.8), atom("chunk_b", 4.5)];
let overlaps = vec![OverlapPenalty::new("chunk_a", "chunk_a_dup", 4.8).unwrap()];
let pkt = compiler.compile_with_overlaps(&atoms, &overlaps, Some(200)).unwrap();
assert!(!pkt.selected_ids.contains(&"chunk_a_dup".to_owned()));
```

> [!NOTE]
> This is a greedy closure heuristic with marginal overlap deduction. No approximation guarantee is claimed.

### New in v0.4.0: `Redundant` Drop Attribution and the Lazy Overlap Compiler

Two changes to `compile_with_overlaps`:

**Drops now say why.** An atom the overlap compiler excludes only because of its overlap penalties (one that the same compiler, at the same shadow price, would have packed with the penalties zeroed) reports `DropReason::Redundant` instead of `BelowShadowPrice`. The pre-existing labels (`BudgetExceeded`, `ContextRot`, `BelowShadowPrice`) are unchanged, and `Redundant` is only reachable when penalties actually exclude the atom. The attribution is at the level of the run, not of an individual penalty: an atom can inherit the label because its closure-mates were penalty-excluded, or because a dependent the penalty-free run packed would have dragged it in as an ancestor.

**The greedy core is lazy (Minoux).** Each candidate carries an upper bound on its marginal density (the best single-atom density in its closure, which no future density can exceed because a closure's density is a token-weighted average of its atoms' densities and overlap loss and context rot only push it down) and rounds evaluate candidates in bound order, stopping as soon as the best evaluated density beats every outstanding bound. On generic instances the lazy compiler returns the naive scan's exact selection (pinned by a 200-instance randomized oracle). The two can differ only among candidates whose densities agree within the scan's own epsilon (1e-13), where either winner is a valid greedy choice. On the RAG dedup bench corpus the lazy compiler performs **19.0× fewer candidate evaluations** unconstrained and **11.0× fewer** under a hard budget than the naive scan (deterministic counts, pinned by a unit test).

**RAG dedup bench** (`benchmarks/bench_rag_dedup.py`, results in `benchmarks/results/dedup_latest.json`): a deterministic corpus of near-duplicate chunks (clusters of 20 on a shared source, cosine-similarity penalties, 5% token budget) scored under kantor's own accounting against a maximal-marginal-relevance baseline (λ = 0.5, the strongest of the canonical settings tried). At n = 500 kantor packs utility **337.44** (38 chunks, 5,717 tokens) against MMR's **251.21** (13 chunks, 5,795 tokens). Full budgeted compile, wall clock, min of 15 runs with the two builds interleaved on one shared VM: **6.86 ms** lazy vs **34.62 ms** for the pre-0.4.0 scan (5.0×, and 24× at n = 1000 with 17.56 ms vs 428.74 ms). Medians on this VM swing several-fold with load, so the minimum is the reported statistic. The evaluation counts above are the load-independent figures. The A/B record lives in `benchmarks/results/dedup_ab.json`.

---

## Architecture & Compilation Pipeline

```mermaid
flowchart LR
    A["Candidate ContextAtoms<br/>+ DAG Dependencies"] --> V["3-Color DFS Validation<br/>Reject Missing / Cyclic Deps"]
    V --> S["Picard Dinic s-t Min-Cut<br/>Depth b^d · KV Discount · Rot m_rot(T)"]
    S --> L{"Budget B Binds?"}
    L -->|"No"| G["Optimal Closure C*(λ)"]
    L -->|"Yes"| BS["Parametric Search λ* ≥ λ<br/> + Residual Fill ≤ B"]
    G --> ORD["Prefix-Stable Topo Emit<br/>1. Cached Groups → 2. Uncached DAG"]
    BS --> ORD
```

---

## Mathematical Specification

1. **Effective Token Cost & Depth-Law Gain:**
   $$\operatorname{eff\_tokens}(a) = a.\text{tokens} \cdot \begin{cases} \delta_{\text{cache}} & a.\text{is\_cached\_prefix} \\ 1.0 & \text{otherwise} \end{cases} \cdot \begin{cases} \sigma_{\text{untrusted}} & \text{ExternalUntrusted} \\ 1.0 & \text{otherwise} \end{cases}$$
   $$\operatorname{adj\_gain}(a) = \frac{a.\text{expected\_gain}}{b_a^{d_a}}$$
2. **Context-Rot Decay at Cumulative Raw Tokens $T$:**
   $$m_{\text{rot}}(T) = \begin{cases} 1.0 & T_{\text{rot}} \text{ is None or } T \le T_{\text{rot}} \\ \exp\!\left(-r \cdot \frac{T - T_{\text{rot}}}{T_{\text{rot}}}\right) & T > T_{\text{rot}} \end{cases}$$
3. **Exact Picard Maximum-Weight Closure & Lagrangian Selection:**
   Maximizing $\sum_{a \in C} (\operatorname{adj\_gain}(a) - \lambda \cdot \operatorname{eff\_tokens}(a))$ over all dependency-closed subsets $C \subseteq V$ reduces via Picard (1976) to exact polynomial-time $s$-$t$ min-cut (Dinic's algorithm), capturing shared-root synergy across multi-leaf subgraphs. When `budget_tokens` binds, `kantor` pairs 28-step parametric Lagrangian bisection for $\lambda^* \ge \lambda$ with $O(1)$-amortized descendant residual fill and context-rot filtering, classifying excluded items into `DropReason::{BelowShadowPrice, ContextRot, BudgetExceeded}`.
4. **Write-Side Amortization (`should_write`):**
   $$\operatorname{PV}_{\text{reads}} = \begin{cases} R \cdot g_{\text{read}} & d = 0 \\ g_{\text{read}} \frac{1 - (1 - d)^R}{d} & d > 0 \end{cases}, \qquad \text{approve iff } \operatorname{PV}_{\text{reads}} - \lambda \cdot w_{\text{tokens}} > 0$$

---

## API Reference

| Type / Method | Signature | Description |
| :--- | :--- | :--- |
| `TrustTier` | `Trusted \| Internal \| ExternalUntrusted` | Source provenance tier determining untrusted token surcharges. |
| `DropReason` | `BelowShadowPrice \| ContextRot \| BudgetExceeded` | Counterfactual exclusion reason for dropped atoms. |
| `ContextAtom` | `(id, tokens, expected_gain, hop_depth=0, branching_factor=1.0, cache_prefix_group=None, is_cached_prefix=False, trust_tier=Trusted, dependencies=None)` | Candidate context unit with structural dependencies. |
| `ContextCompiler` | `(shadow_price, cache_discount=0.1, untrusted_surcharge=1.5, rot_threshold=None, rot_rate=0.0)` | Exact Picard Dinic $s$-$t$ min-cut + Lagrangian prompt & memory compiler (`pickle`-able). |
| `OverlapPenalty` | `(atom_a, atom_b, penalty)` | Pairwise submodular redundancy penalty applied when both chunks are co-selected. |
| `compiler.compile` / `compile_batch` | `(atoms \| workloads, budget_tokens=None) -> CompiledPacket \| list` | Returns `selected_ids`, `dropped`, `raw_tokens`, `effective_tokens`, `cache_savings_tokens`, `total_utility`, `implied_lambda`. |
| `compiler.compile_with_overlaps` | `(atoms, overlaps, budget_tokens=None) -> CompiledPacket` | Submodular overlap-discounted dependency-closed context compilation under optional token budget. |
| `compiler.should_write` | `(write_tokens, expected_reads, gain_per_read, decay_rate=0.0) -> WriteDecision` | Evaluates discounted multi-read NPV against write shadow cost. |
| `compiler.compact_memory` | `(entries, capacity_tokens=None) -> CompactionPlan` | Shadow-priced retention & eviction across `MemoryEntry` items under a long-term memory cap. |

---

## Benchmark: 50 Three-Hop Knowledge-Graph Workloads

Reproduce locally with `./.venv/bin/python benchmarks/bench_depth_law.py`:

```text
kantor 3-Hop Knowledge-Graph Compilation Benchmark (50 workloads, budget = 4,000 tokens)
----------------------------------------------------------------------------------------
Compiler                 Avg Raw Tok   Avg Eff Cost   Retained Util      Untrusted Rej
----------------------------------------------------------------------------------------
kantor (Lagrangian)           3730.0         2740.0          43.884             100.0%
Naive Top-K (<=4k)            3943.8         4218.0          15.155              84.3%
Full 3-Hop Dump              13401.3        14416.5          43.752               0.0%
----------------------------------------------------------------------------------------
```

<!-- bench-provenance:start -->
> **Library time:** median **35.18 ms** (IQR 17.96–60.01 ms) over 5 runs · wall time 67.15 ms · Apple M3 Max · rustc 1.99.1 (58cf8f9c3 2026-10-13) (Homebrew) · Python 3.12.7 · outcome lines verified identical across all runs · [raw results](./benchmarks/results/latest.json)
<!-- bench-provenance:end -->

---

## The Agent Economics Suite

`kantor` is part of an eleven-library pure-Rust + Python microeconomic stack for reliable multi-agent systems:

| Library | Mechanism | Production Problem Solved |
| :--- | :--- | :--- |
| [**`chow`**](https://github.com/david-engelmann/chow) | Costly State Verification & Bellman Cascades | Routes noisy inspection tiers & Stackelberg spot audits (`-75.0%` cost vs. static cutoff). |
| [**`wald`**](https://github.com/david-engelmann/wald) | Anytime-Valid Betting E-Processes & A/B | Sequential evals, drift detectors & `e-BH` FDR (`-63.6%` samples, valid $\alpha \le 5\%$). |
| [**`brierbook`**](https://github.com/david-engelmann/brierbook) | Cholesky Correlation LMSR & Truth Serum | Discounts correlated LLM judge clones + small-$N$ RBTS (`82.2%` vs. `63.0%` majority vote). |
| **`kantor`** *(this repo)* | Picard Min-Cut & Shadow-Price Context Compiler | Exact DAG ancestor closures with KV-cache & spam pricing (`100.3%` util @ `19.0%` cost). |
| [**`deror`**](https://github.com/david-engelmann/deror) | Karma Clearinghouse, Bundles & Cycle Netting | Non-monetary Gale-Shapley / Walrasian locks & deadlock swaps (`1.0 ep` p99, `0` lockouts). |
| [**`pigou`**](https://github.com/david-engelmann/pigou) | EIP-1559 Congestion Tolls & Naor Admission | Multi-resource token base-fees & queue tolls (`0` HTTP 429 storms, live `kantor` $\lambda_t$). |
| [**`weitzman`**](https://github.com/david-engelmann/weitzman) | Pandora's Box Optimal Sequential Search | Exact reservation-price Best-of-$N$ & DAG probing (`>55%` compute saved vs. fixed Best-of-$N$). |
| [**`harsanyi`**](https://github.com/david-engelmann/harsanyi) | Counterfactual DAG Shapley & Agent Pruning | Order-ideal Harsanyi attribution, synergy matrices & deadweight subagent pruning. |
| [**`vickrey`**](https://github.com/david-engelmann/vickrey) | Second-Score Auctions, VCG & Escrows | Multi-attribute subagent procurement & Holmström–Laffont anti-shirking bonds. |
| [**`kamenica`**](https://github.com/david-engelmann/kamenica) | Rational Inattention & Persuasion Auditing | Blahut–Arimoto telemetry compression & selective-disclosure sycophancy detection. |
| [**`walras`**](https://github.com/david-engelmann/walras) | Fisher DRF & Arrow–Debreu General Equilibrium | Multi-resource Eisenberg–Gale / Leontief DRF shadow prices & 11-crate full-stack clearing. |

---

## License

MIT License — Copyright (c) 2026 David Engelmann. See [LICENSE](./LICENSE).
