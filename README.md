<div align="center">

![kantor, token-budgeted context packing with dependency and duplicate control](./assets/banner.jpg)

# kantor

**Pack the most useful chunks into an agent's token budget while respecting dependencies, discounting cached prefixes, and down-weighting near-duplicates.**

[![CI](https://github.com/david-engelmann/kantor/actions/workflows/ci.yml/badge.svg)](https://github.com/david-engelmann/kantor/actions/workflows/ci.yml)
[![Python 3.9+](https://img.shields.io/badge/python-3.9%2B%20(abi3)-3776AB?style=flat-square&logo=python&logoColor=white)](./crates/kantor-py/pyproject.toml)
[![unsafe forbidden](https://img.shields.io/badge/unsafe-forbidden-10B981?style=flat-square&logo=rust)](./crates/kantor/src/lib.rs)
[![License: MIT](https://img.shields.io/badge/license-MIT-F59E0B?style=flat-square)](./LICENSE)

[**The Problem**](#the-problem) · [**Did It Work?**](#did-it-actually-work) · [**Quickstart**](#30-second-quickstart) · [**Docs**](#install--docs)

</div>

---

## The Problem

Naive Top-K retrieval ranks chunks purely by individual similarity score: it fills half your context window with near-duplicate paragraphs, pulls in multi-hop notes whose parent definition got dropped, or leaks untrusted web text. Dumping the whole graph blows past token limits.

`kantor` picks chunks against a per-token price threshold: it keeps dependency chains intact, prices cached prefixes cheaply, charges a risk tax on untrusted sources, and discounts overlapping chunks so duplicates don't crowd out fresh facts.

## Did It Actually Work?

**Yes when chunks have dependencies or duplicates (-81% effective tokens at full quality); ties simple density-greedy on plain independent chunks.**

![kantor token cost and utility retention](./assets/money-shot.svg)

| Context Compiler (50 workloads, 4,000-tok budget) | Effective Tokens | Useful Info Retained | Untrusted Chunks Blocked |
| :--- | :--- | :--- | :--- |
| **`kantor`** | **2,740** | **43.9** | **100.0%** |
| Naive Top-K (`<= 4k`) | 4,218 | 15.2 | 84.3% |
| Full 3-Hop Dump | 14,417 | 43.8 | 0.0% |

**When it helps vs. when it does not:**
- **Where it shines (`kantor` dedup & `scalepan` R1/S3):** When retrieved candidates contain overlapping clusters (`+15.93` utility gain on 8-way overlaps at penalty scale 0.5) or multi-hop parent dependencies, `kantor` beats Top-K and dense dumps handily.
- **Where it adds nothing (`scalepan` Q11):** On clean independent chunks with zero overlap and zero dependencies, `kantor` essentially ties simple value-per-token greedy (`90.38` vs `90.40`). Use plain greedy if your chunks never overlap or depend on each other.

## 30-Second Quickstart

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

![kantor live terminal session](./assets/demo.svg)

</details>

## Install & Docs

**Rust** (`crates/kantor`):

```toml
[dependencies]
kantor = { git = "https://github.com/david-engelmann/kantor" }
```

**Python 3.9+** (`crates/kantor-py`):

```sh
python3 -m venv .venv
./.venv/bin/pip install maturin
./.venv/bin/maturin develop --release --manifest-path crates/kantor-py/Cargo.toml
```

**Documentation:**
- [How it works](./docs/how-it-works.md): Prefix cache discounts, dependency closure, and overlap penalties
- [Math spec](./docs/math.md): Lagrangian shadow price, depth decay, and write amortization
- [API reference](./docs/api.md): ContextCompiler, OverlapPair, and memory-write gate APIs
- [Ontology graph spec & benchmark JSON](./docs/ontology-graph-spec.md): Graph chunk schema and benchmark numbers

## The Agent Economics Suite

| Library | What it does |
| :--- | :--- |
| [`chow`](https://github.com/david-engelmann/chow) | Route each agent action to the cheapest check that pays for itself |
| [`wald`](https://github.com/david-engelmann/wald) | Stop eval runs early without inflating false alarms |
| [`brierbook`](https://github.com/david-engelmann/brierbook) | Combine multiple AI judges while down-weighting correlated clones |
| **`kantor`** *(this repo)* | Pack the highest-value context into a token budget while cutting duplicates and broken deps |
| [`deror`](https://github.com/david-engelmann/deror) | Share scarce locks across agents without starvation or circular deadlocks |
| [`pigou`](https://github.com/david-engelmann/pigou) | Prioritize high-value agent requests during traffic spikes to stop 429 retry storms |
| [`weitzman`](https://github.com/david-engelmann/weitzman) | Order expensive model/tool calls and stop once you have a good-enough answer |
| [`harsanyi`](https://github.com/david-engelmann/harsanyi) | Measure which workflow steps actually earn their cost and prune deadweight |
| [`vickrey`](https://github.com/david-engelmann/vickrey) | Pick subagent contractors using second-score auctions and anti-shirking escrows |
| [`kamenica`](https://github.com/david-engelmann/kamenica) | Compress noisy telemetry into compact signals and audit framing bias |
| [`walras`](https://github.com/david-engelmann/walras) | Balance shared GPU, context, and reviewer budgets across competing agent teams |
| [`scalepan`](https://github.com/david-engelmann/scalepan) | Pre-registered benchmark suite showing where each library beats simple baselines and where it does not |

## License

MIT. Copyright (c) 2026 David Engelmann. See [LICENSE](./LICENSE).
