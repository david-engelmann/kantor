<div align="center">

![kantor, token-budgeted context packing with dependency and duplicate control](https://raw.githubusercontent.com/david-engelmann/kantor/main/assets/banner.jpg)

# kantor

**Pack high-value chunks into an LLM context budget using shadow pricing, dependency closure, and deduplication**

[![CI](https://github.com/david-engelmann/kantor/actions/workflows/ci.yml/badge.svg)](https://github.com/david-engelmann/kantor/actions/workflows/ci.yml)
[![crates.io](https://img.shields.io/crates/v/kantor?style=flat-square&color=F59E0B)](https://crates.io/crates/kantor)
[![docs.rs](https://img.shields.io/docsrs/kantor?style=flat-square)](https://docs.rs/kantor)
[![PyPI](https://img.shields.io/pypi/v/kantor?style=flat-square&color=3776AB)](https://pypi.org/project/kantor/)
[![Python 3.9+](https://img.shields.io/badge/python-3.9%2B%20(abi3)-3776AB?style=flat-square&logo=python&logoColor=white)](https://github.com/david-engelmann/kantor/blob/main/crates/kantor-py/pyproject.toml)
[![unsafe forbidden](https://img.shields.io/badge/unsafe-forbidden-10B981?style=flat-square&logo=rust)](https://github.com/david-engelmann/kantor/blob/main/crates/kantor/src/lib.rs)
[![License: MIT](https://img.shields.io/badge/license-MIT-F59E0B?style=flat-square)](https://github.com/david-engelmann/kantor/blob/main/LICENSE)

[**The Problem**](#the-problem) · [**Did It Work?**](#did-it-actually-work) · [**Quickstart**](#30-second-quickstart) · [**Docs**](#install--docs)

</div>

---

## The Problem

Naive Top-K retrieval ranks chunks purely by individual similarity score: it fills half your context window with near-duplicate paragraphs, pulls in multi-hop notes whose parent definition got dropped, or leaks untrusted web text. Dumping the whole graph blows past token limits.

`kantor` picks chunks against a per-token price threshold: it keeps dependency chains intact, prices cached prefixes cheaply, charges a risk tax on untrusted sources, and discounts overlapping chunks so duplicates don't crowd out fresh facts.

## Did It Actually Work?

**Verdict: Loss / tie against plain value-per-token density greedy when chunks are independent (`91.880` vs `91.895`, `-0.015`, `-0---`), and Win when chunks have overlap penalties (`77.824` vs `68.426`, `+9.40`, `+++++`).**

![kantor independent loss vs overlap win](https://raw.githubusercontent.com/david-engelmann/kantor/main/assets/money-shot.svg)

In the pre-registered [`scalepan` v0.5 audit](https://github.com/david-engelmann/scalepan/blob/main/docs/results.md) (5 fixed SplitMix64 seeds x 300 rounds, 14 atoms, 1,200-token budget):

| Context Regime (`BUDGET = 1200`, 5-seed mean) | `kantor` Utility | Density Greedy (`gain / tok`) | Margin (5-Seed Spread) | Verdict |
| :--- | :--- | :--- | :--- | :--- |
| **Independent chunks (`overlap = 0.0`)** | 91.880 | **91.895** | **`-0.015`** (`-0.023` to `+0.000`, `-0---`) | **Loss** (practical tie) |
| **Overlapping cluster (`scale = 0.35`, 8 atoms)** | **77.824** | 68.426 | **`+9.40`** (`+8.97` to `+9.59`, `+++++`) | **Win** |
| **Strict provider gain inflation (`scalepan` Q11)** | 87.41 | 87.41 | `~0` (shadow price tracks greedy) | Ties greedy |

**When to use `kantor` vs plain greedy:**
- **Plain RAG without overlap or dependencies -> use plain density greedy:** Sorting chunks by `gain / tokens` beats or ties `kantor` on all `5/5` seeds (`-0.015`) with far less machinery.
- **Dense clusters & DAG dependencies -> use `kantor` (`S3` + `R1` + `v0.5`):** Once pairwise redundancy penalties or parent dependencies apply, `kantor` gains `+8.97` to `+9.59` on `5/5` seeds (`+15.93` at `scale=0.5` in `S3`).

## 30-Second Quickstart

```sh
pip install kantor   # Python 3.9+ (prebuilt wheels)
cargo add kantor   # Rust
```

**Rust:**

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

**Python:**

```python
from kantor import ContextAtom, ContextCompiler, TrustTier

compiler = ContextCompiler(shadow_price=0.01, cache_discount=0.1, untrusted_surcharge=1.5, rot_threshold=3_000, rot_rate=1.2)
atoms = [
    ContextAtom("sys_core", tokens=500, expected_gain=4.0, cache_prefix_group="system", is_cached_prefix=True, trust_tier=TrustTier.Trusted),
    ContextAtom("entity_hop1", tokens=150, expected_gain=9.0, hop_depth=1, branching_factor=2.5, dependencies=["sys_core"]),
    ContextAtom("web_spam", tokens=250, expected_gain=2.0, hop_depth=2, branching_factor=3.0, trust_tier=TrustTier.ExternalUntrusted),
]
packet = compiler.compile(atoms, budget_tokens=2_000)
print(packet.selected_ids, packet.dropped, packet.effective_tokens)
```

<details>
<summary>Terminal session recording</summary>

![kantor live terminal session](https://raw.githubusercontent.com/david-engelmann/kantor/main/assets/demo.svg)

</details>

## Install & Docs

**Rust** (`crates/kantor`):

```sh
cargo add kantor
```

Or in `Cargo.toml`:

```toml
[dependencies]
kantor = "0.4"
```

**Python 3.9+** (`crates/kantor-py`):

```sh
pip install kantor
```

Prebuilt wheels for Linux (`x86_64`, `aarch64`), macOS (`x86_64`, `aarch64`), and Windows (`x64`) are also attached to [GitHub Releases](https://github.com/david-engelmann/kantor/releases/latest). Or build from source:

```sh
python3 -m venv .venv
./.venv/bin/pip install maturin
./.venv/bin/maturin develop --release --manifest-path crates/kantor-py/Cargo.toml
```

**Documentation:**
- [How it works](https://github.com/david-engelmann/kantor/blob/main/docs/how-it-works.md): Prefix cache discounts, dependency closure, and overlap penalties
- [Math spec](https://github.com/david-engelmann/kantor/blob/main/docs/math.md): Lagrangian shadow price, depth decay, and write amortization
- [API reference](https://github.com/david-engelmann/kantor/blob/main/docs/api.md): ContextCompiler, OverlapPair, and memory-write gate APIs
- [Ontology graph spec & benchmark JSON](https://github.com/david-engelmann/kantor/blob/main/docs/ontology-graph-spec.md): Graph chunk schema and benchmark numbers

## The Agent Economics Suite

| Library | What it does |
| :--- | :--- |
| [`chow`](https://github.com/david-engelmann/chow) | Decide when to trust, verify, or block agent actions using tiered verification thresholds and spot audits |
| [`wald`](https://github.com/david-engelmann/wald) | Early stopping for AI evals and drift monitors using anytime-valid sequential e-processes |
| [`brierbook`](https://github.com/david-engelmann/brierbook) | Aggregate AI judge scores using Brier scoring, correlation discounting, and Bayesian Truth Serum |
| **`kantor`** *(this repo)* | Pack high-value chunks into an LLM context budget using shadow pricing, dependency closure, and deduplication |
| [`deror`](https://github.com/david-engelmann/deror) | Schedule shared locks across AI agents using karma credits, stable matching, and deadlock cycle netting |
| [`pigou`](https://github.com/david-engelmann/pigou) | Prevent 429 retry storms across AI agent fleets using priority admission and dynamic congestion pricing |
| [`weitzman`](https://github.com/david-engelmann/weitzman) | Order model and tool calls and stop early using Weitzman's Pandora's Box reservation prices |
| [`harsanyi`](https://github.com/david-engelmann/harsanyi) | Attribute credit and prune deadweight steps in multi-agent DAGs using Shapley values |
| [`vickrey`](https://github.com/david-engelmann/vickrey) | Pick the best agent bid and verify delivery using truthful VCG auctions and refundable deposits |
| [`kamenica`](https://github.com/david-engelmann/kamenica) | Compress agent telemetry and audit misleading summaries using rational inattention and Bayesian persuasion |
| [`walras`](https://github.com/david-engelmann/walras) | Allocate shared GPU, token, and review budgets across agent teams using Fisher market equilibrium |
| [`cambist`](https://github.com/david-engelmann/cambist) | Unified v1.0.0 umbrella crate (`cargo add cambist`, `pip install cambist`), 6-stage `ClearingFloor`, and [live WASM playground](https://david-engelmann.github.io/cambist/) |
| [`scalepan`](https://github.com/david-engelmann/scalepan) | Pre-registered benchmark suite and [static empirical report site](https://david-engelmann.github.io/scalepan/) comparing agent-economics libraries against strong simple baselines on shared random streams |

## License

MIT. Copyright (c) 2026 David Engelmann. See [LICENSE](https://github.com/david-engelmann/kantor/blob/main/LICENSE).
