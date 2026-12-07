<div align="center">

![kantor: Shadow-Price Context & Graph Compiler](./assets/banner.jpg)

# kantor

**Shadow-priced, dependency-closed context compilation and memory write amortization for multi-hop agent RAG.**

[![CI](https://github.com/david-engelmann/kantor/actions/workflows/ci.yml/badge.svg)](https://github.com/david-engelmann/kantor/actions/workflows/ci.yml)
[![Python 3.9+](https://img.shields.io/badge/python-3.9%2B%20(abi3)-3776AB?style=flat-square&logo=python&logoColor=white)](./crates/kantor-py/pyproject.toml)
[![unsafe forbidden](https://img.shields.io/badge/unsafe-forbidden-10B981?style=flat-square&logo=rust)](./crates/kantor/src/lib.rs)
[![License: MIT](https://img.shields.io/badge/license-MIT-F59E0B?style=flat-square)](./LICENSE)

[**Quickstart**](#quickstart) · [**Benchmarks**](#benchmark-50-three-hop-knowledge-graph-workloads) · [**Mathematical Spec**](#mathematical-specification) · [**API Reference**](#api-reference) · [**Agent Economics Suite**](#the-agent-economics-suite)

</div>

---

`kantor` takes candidate context chunks (`ContextAtom`) with token counts, expected gains, DAG ancestor dependencies, KV-cache prefix groups, and source trust tiers, and compiles a dependency-closed subset against a token shadow price $\lambda$ or hard token budget, with Minoux lazy-greedy submodular overlap discounting (`compile_with_overlaps`) and discounted-NPV memory write gating (`should_write`, `compact_memory`).

## Run It

From a fresh clone, with a stable Rust toolchain:

```sh
git clone https://github.com/david-engelmann/kantor
cd kantor
cargo run -q -p kantor --example quickstart
```

Output:

```text
Selected: ["sys_core", "entity_hop1"] | Dropped: {"web_spam": BelowShadowPrice} | Raw=650 | Eff=200.0 | CacheSaved=450.0
Write approved=true PV=3.322 cost=1.200 net=+2.122
```

The example is [`crates/kantor/examples/quickstart.rs`](./crates/kantor/examples/quickstart.rs) (with matching Python example [`examples/quickstart.py`](./examples/quickstart.py)). It compiles a three-atom workload containing a cached `Trusted` system root (`sys_core`), a 1-hop `Internal` entity that depends on `sys_core`, and a 2-hop `ExternalUntrusted` web chunk (`web_spam`). `kantor` keeps the closed `["sys_core", "entity_hop1"]` subgraph (`450.0` effective tokens saved by KV-cache pricing), rejects `web_spam` with `DropReason::BelowShadowPrice`, and approves a 120-token memory write whose discounted 6-read NPV (`3.322`) exceeds its shadow write cost (`1.200`).

A second example covers near-duplicate chunks and memory compaction:

```bash
cargo run -q -p kantor --example overlaps_and_memory
```

```text
no overlap penalty:   selected=["refund_policy_v1", "refund_policy_v2", "shipping_faq"] utility=14.50
with overlap penalty: selected=["refund_policy_v1", "shipping_faq"] utility=9.00 dropped={"refund_policy_v2": Redundant}
memory: retained=["user_prefers_metric"] evicted=["old_ticket_thread", "api_key_rotation_steps", "one_off_debug_log"] used_tokens=40 net_value=0.736 implied_lambda=0.0147
```

Without an overlap penalty both refund-policy chunks are packed. With a penalty of 5.0 on the pair, `compile_with_overlaps` keeps the higher-gain chunk and reports the other as `Redundant`. `compact_memory` then keeps only `user_prefers_metric` under a 250-token capacity: `api_key_rotation_steps` also beats the shadow price but does not fit, so the implied shadow price rises to its value per token, `0.0147`.

## Scope

| In scope | Entry point |
| :--- | :--- |
| Exact Picard Dinic $s$-$t$ min-cut dependency-closed context compilation under a shadow price $\lambda$ or Lagrangian-bisected token budget, emitted cached-prefix-first in topological order | `ContextCompiler::new`, `ContextCompiler::compile`, `ContextCompiler::compile_batch` |
| Minoux lazy-greedy dependency-closed compilation with pairwise submodular overlap penalties and counterfactual `DropReason::Redundant` attribution | `ContextCompiler::compile_with_overlaps`, `OverlapPenalty::new`, `DropReason` |
| Effective KV-cache / untrusted token cost and multi-hop branching dilution $b^d$ helpers | `ContextCompiler::effective_atom_tokens`, `ContextCompiler::adjusted_atom_gain`, `ContextAtom::new`, `TrustTier` |
| Write-side discounted multi-read NPV gating and budgeted long-term memory compaction | `ContextCompiler::should_write`, `ContextCompiler::compact_memory`, `MemoryEntry::new` |
| Deterministic binary snapshots (`KTC1`) and Python `pickle` support | `ContextCompiler::to_bytes`, `ContextCompiler::from_bytes` |
| Prototype Neo4j Ontology Graph Specification (`OGS 1.1.0`) schema-to-atom importer | [`examples/ogs/import_compile.py`](./examples/ogs/import_compile.py), [`docs/ontology-graph-spec.md`](./docs/ontology-graph-spec.md) |
| Python `abi3` bindings with full `.pyi` type stubs | `crates/kantor-py` |

| Out of scope | Notes |
| :--- | :--- |
| Embedding models, vector indexes, tokenizers, or LLM API calls | Token counts, expected gains, dependencies, and pairwise overlaps are caller-supplied inputs |
| Enforcing database schema or cardinality rules at write time | `kantor` compiles schema/RAG context packets; database constraints remain with the store |
| Dynamic multi-tenant congestion pricing over time | Pair `ContextCompiler` shadow prices with [`pigou`](https://github.com/david-engelmann/pigou) or [`walras`](https://github.com/david-engelmann/walras) |

## Related Repos

- [`pigou`](https://github.com/david-engelmann/pigou) adjusts live multi-resource congestion tolls $\lambda_t$ that feed directly into `ContextCompiler::new(shadow_price, ...)`.
- [`walras`](https://github.com/david-engelmann/walras) computes multi-resource general-equilibrium shadow prices across context tokens, GPU seconds, and review bandwidth.
- [`weitzman`](https://github.com/david-engelmann/weitzman) decides which costly retrieval or tool boxes to probe sequentially before compilation.
- [`kamenica`](https://github.com/david-engelmann/kamenica) compresses upstream telemetry streams under a Shannon mutual-information budget.
- [`scalepan`](https://github.com/david-engelmann/scalepan) benchmarks `kantor` against cosine Top-$K$ and Maximal Marginal Relevance (`Q6`), plus an ablation anatomy (`S3`) isolating the exact regime where `compile_with_overlaps` beats greedy density.

## Docs

- [docs/README.md](./docs/README.md) is the docs index (covering user guides and the Ontology Graph Specification evaluation records).
- [docs/how-it-works.md](./docs/how-it-works.md) walks through shadow-priced compilation, Dinic closure, overlap discounting, and memory NPV amortization with worked numbers.
- [docs/api.md](./docs/api.md) covers every public type, method, parameter default, result field, and error condition.
- [docs/ontology-graph-spec.md](./docs/ontology-graph-spec.md) shows how to compile Neo4j Ontology Graph Specification (`OGS 1.1.0`) documents into dependency-closed context packets.
- [CHANGELOG.md](./CHANGELOG.md) lists changes by release (`0.1.0` through `0.4.0`).
- [CONTRIBUTING.md](./CONTRIBUTING.md) lists the local Rust and Python checks.
- [SECURITY.md](./SECURITY.md) covers reporting a vulnerability.

---

## Why `kantor` Exists

Naive cosine-similarity Top-$K$ retrieval prices every token at $1.0$ and treats chunks as independent bags of text. On real multi-hop knowledge graphs and agent workspaces, Top-$K$ fails in four ways simultaneously:
1. **Orphaned Graph Leaves:** Admits high-similarity 3-hop leaves while dropping the 1-hop schema and 2-hop entity ancestors needed to interpret them.
2. **KV-Cache Thrash:** Interleaves dynamic retrieved chunks ahead of cached system/schema prefixes, forfeiting the provider prompt-cache discount on those prefixes.
3. **Unpriced Fan-Out & Context Rot:** Fails to discount multi-hop branching dilution ($b^d$) or long-context attention decay past $T_{\text{rot}}$.
4. **Prompt Spam & Memory Bloat:** Admits untrusted external web chunks at the same price as trusted context and writes ephemeral notes into long-term memory without checking read amortization.

Named after Leonid **Kantorovich**'s duality and *shadow prices*, `kantor` compiles dependency-closed ancestor sets against a token shadow price $\lambda$ (or binary-searched Lagrangian multiplier $\lambda^*$ under a hard token budget), emits cached prefix groups strictly first in topological order, penalizes `ExternalUntrusted` distractors, discounts near-duplicate chunks via Minoux lazy-greedy submodular closure (`compile_with_overlaps`), and gates memory writes via discounted read NPV (`should_write`).

![kantor 3-hop context compilation output](./assets/money-shot.svg)

---

## Live Terminal Session

![kantor live terminal session](./assets/demo.svg)

This image is the benchmark's real output. [`docs/demo/capture.py`](./docs/demo/capture.py) runs the command and draws what it prints, so the image can be refreshed after a change. With the virtual environment from the Python install below active, run:

```sh
python docs/demo/capture.py --out assets/demo.svg --title "kantor 3-hop context compilation benchmark" --shown-command "python benchmarks/bench_depth_law.py" -- python benchmarks/bench_depth_law.py
```

---

## Installation

The `kantor` crate and the `kantor` Python package are not published on crates.io or PyPI yet. Install from the repository instead.

### Rust (from git, zero Python dependencies)

```bash
cargo add kantor --git https://github.com/david-engelmann/kantor
```

### Python (build from a clone)

```bash
git clone https://github.com/david-engelmann/kantor
cd kantor
python3 -m venv .venv
source .venv/bin/activate
pip install maturin
maturin develop --release --manifest-path crates/kantor-py/Cargo.toml
```

The bindings compile as `abi3` wheels targeting Python 3.9 and newer.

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

### Near-Duplicate Discounting (`compile_with_overlaps`, v0.3.0+)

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
print(pkt.dropped)       # {'chunk_a_dup': DropReason.Redundant}
```

```rust
use kantor::{ContextAtom, ContextCompiler, DropReason, OverlapPenalty, TrustTier};

let compiler = ContextCompiler::new(0.02, 0.1, 1.5, None, 0.0).unwrap();
let atom = |id: &str, gain: f64| {
    ContextAtom::new(id, 100, gain, 0, 1.0, None, false, TrustTier::Internal, vec![]).unwrap()
};
let atoms = vec![atom("chunk_a", 6.0), atom("chunk_a_dup", 5.8), atom("chunk_b", 4.5)];
let overlaps = vec![OverlapPenalty::new("chunk_a", "chunk_a_dup", 4.8).unwrap()];
let pkt = compiler.compile_with_overlaps(&atoms, &overlaps, Some(200)).unwrap();
assert_eq!(pkt.dropped.get("chunk_a_dup"), Some(&DropReason::Redundant));
```

> [!NOTE]
> `compile_with_overlaps` is a Minoux lazy-greedy closure heuristic with marginal overlap deduction; no worst-case submodular approximation ratio is claimed when DAG closures vary in token size.

### `Redundant` Drop Attribution and the Minoux Lazy Overlap Compiler (v0.4.0)

Two upgrades to `compile_with_overlaps`:

1. **Counterfactual `DropReason::Redundant` attribution.** An atom excluded only because of overlap penalties (one that the same compiler, at the same shadow price and budget, packs when overlap penalties are zeroed) reports `DropReason::Redundant` instead of `BelowShadowPrice`. Pre-existing reasons (`BelowShadowPrice`, `ContextRot`, `BudgetExceeded`) remain unchanged.
2. **Minoux lazy-greedy upper-bound queue.** Each candidate carries a monotone upper bound on its marginal closure density, and each round stops scanning as soon as the best evaluated density beats every remaining bound. On generic instances the lazy compiler returns the exact naive-scan selection (pinned by a 200-instance randomized oracle in [`crates/kantor/tests/phase2_lazy.rs`](./crates/kantor/tests/phase2_lazy.rs)), performing **19.0x fewer candidate evaluations** unconstrained and **11.0x fewer** under a hard budget on the RAG dedup benchmark ([`benchmarks/bench_rag_dedup.py`](./benchmarks/bench_rag_dedup.py), raw records in [`benchmarks/results/dedup_latest.json`](./benchmarks/results/dedup_latest.json) and [`benchmarks/results/dedup_ab.json`](./benchmarks/results/dedup_ab.json)). At $n = 500$ near-duplicate chunks under a 5% token budget, `kantor` packs utility **337.44** (38 chunks, 5,717 tokens) vs. MMR's ($\lambda = 0.5$) **251.21** (13 chunks, 5,795 tokens).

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
   Maximizing $\sum_{a \in C} (\operatorname{adj\_gain}(a) - \lambda \cdot \operatorname{eff\_tokens}(a))$ over all dependency-closed subsets $C \subseteq V$ reduces via Picard (1976) to exact polynomial-time $s$-$t$ min-cut (Dinic's algorithm), capturing shared-root synergy across multi-leaf subgraphs. When `budget_tokens` binds, `kantor` pairs 28-step parametric Lagrangian bisection for $\lambda^* \ge \lambda$ with $O(1)$-amortized descendant residual fill and context-rot filtering, classifying excluded items into `DropReason::{BelowShadowPrice, ContextRot, BudgetExceeded}` (plus `DropReason::Redundant` under `compile_with_overlaps`).
4. **Write-Side Amortization (`should_write`):**
   $$\operatorname{PV}_{\text{reads}} = \begin{cases} R \cdot g_{\text{read}} & d = 0 \\ g_{\text{read}} \frac{1 - (1 - d)^R}{d} & d > 0 \end{cases}, \qquad \text{approve iff } \operatorname{PV}_{\text{reads}} - \lambda \cdot w_{\text{tokens}} > 0$$

---

## API Reference

| Type / Method | Signature | Description |
| :--- | :--- | :--- |
| `TrustTier` | `Trusted \| Internal \| ExternalUntrusted` | Source provenance tier determining untrusted token surcharges. |
| `DropReason` | `BelowShadowPrice \| ContextRot \| BudgetExceeded \| Redundant` | Counterfactual exclusion reason for dropped atoms (`Redundant` when excluded by `OverlapPenalty`). |
| `ContextAtom` | `(id, tokens, expected_gain, hop_depth=0, branching_factor=1.0, cache_prefix_group=None, is_cached_prefix=False, trust_tier=Trusted, dependencies=None)` | Candidate context unit with DAG ancestor dependencies. |
| `ContextCompiler` | `(shadow_price, cache_discount=0.1, untrusted_surcharge=1.5, rot_threshold=None, rot_rate=0.0)` | Picard Dinic $s$-$t$ min-cut + Lagrangian prompt & memory compiler (`to_bytes` / `from_bytes` / `pickle`). |
| `OverlapPenalty` | `(atom_a, atom_b, penalty)` | Pairwise submodular redundancy penalty applied when both chunks are co-selected. |
| `compiler.compile` / `compile_batch` | `(atoms \| workloads, budget_tokens=None) -> CompiledPacket \| list[CompiledPacket]` | Returns `selected_ids`, `dropped`, `raw_tokens`, `effective_tokens`, `cache_savings_tokens`, `total_utility`, `implied_lambda`. |
| `compiler.compile_with_overlaps` | `(atoms, overlaps, budget_tokens=None) -> CompiledPacket` | Minoux lazy-greedy overlap-discounted dependency-closed context compilation under optional token budget. |
| `compiler.should_write` | `(write_tokens, expected_reads, gain_per_read, decay_rate=0.0) -> WriteDecision` | Evaluates discounted multi-read NPV (`pv_reads`, `write_cost`, `net_value`, `approved`). |
| `compiler.compact_memory` | `(entries, capacity_tokens=None) -> CompactionPlan` | Shadow-priced retention & eviction across `MemoryEntry` items under a long-term memory cap. |

---

## Benchmark: 50 Three-Hop Knowledge-Graph Workloads

Reproduce locally with `python benchmarks/bench_depth_law.py`:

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
> **Library time:** median **278.99 ms** (IQR 187.39 to 364.26 ms) over 5 runs · wall time 611.01 ms · shared x86_64 Linux VM, heavily contended at measurement time (load average 19 to 29) · rustc 1.91.1 · Python 3.12.3 · measured 2026-12-01 · [raw results](./benchmarks/results/latest.json)
<!-- bench-provenance:end -->

---

## The Agent Economics Suite

Each library implements one mechanism for one decision an autonomous agent system makes repeatedly.

| Library | Mechanism |
| :--- | :--- |
| [`chow`](https://github.com/david-engelmann/chow) | Costly state verification, Bellman cascades, and spot-audit scheduling |
| [`wald`](https://github.com/david-engelmann/wald) | Anytime-valid betting e-processes, confidence sequences, and drift detectors |
| [`brierbook`](https://github.com/david-engelmann/brierbook) | Correlation-discounted judge markets, calibration reports, and Bayesian Truth Serum |
| **`kantor`** *(this repo)* | Shadow-priced, dependency-closed context compilation and submodular overlap discounting |
| [`deror`](https://github.com/david-engelmann/deror) | Non-monetary karma clearinghouse, matching, advance locks, and deadlock netting |
| [`pigou`](https://github.com/david-engelmann/pigou) | Multi-resource congestion tolls, per-tenant budget caps, and queue admission pricing |
| [`weitzman`](https://github.com/david-engelmann/weitzman) | Pandora's Box reservation prices, conjugate prior updates, and sequential search |
| [`harsanyi`](https://github.com/david-engelmann/harsanyi) | Counterfactual DAG Shapley credit attribution, Owen sampling, and step pruning |
| [`vickrey`](https://github.com/david-engelmann/vickrey) | Second-score procurement auctions, optimal reserve scores, VCG, and escrows |
| [`kamenica`](https://github.com/david-engelmann/kamenica) | Rational-inattention channel frontier compression and persuasion auditing |
| [`walras`](https://github.com/david-engelmann/walras) | Fisher, CES, and Arrow-Debreu general equilibrium clearing with KKT certificates |
| [`scalepan`](https://github.com/david-engelmann/scalepan) | Pre-registered benchmarks comparing each mechanism against strong baselines |

---

## License

MIT License. Copyright (c) 2026 David Engelmann. See [LICENSE](./LICENSE).
