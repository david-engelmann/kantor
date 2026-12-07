# kantor examples

The Rust examples live in [crates/kantor/examples](../crates/kantor/examples). The Python quickstart and the Ontology Graph Specification (`OGS 1.1.0`) files are in this folder. Each runnable command below is followed by the output it prints from a clone.

| Example | Shows | Run |
| :--- | :--- | :--- |
| [quickstart.rs](../crates/kantor/examples/quickstart.rs) | One compile with a cached system prefix, a dependent entity, and a dropped low-value atom, then one memory write decision | `cargo run -p kantor --example quickstart` |
| [overlaps_and_memory.rs](../crates/kantor/examples/overlaps_and_memory.rs) | Overlap penalties with `DropReason::Redundant`, and memory compaction under a token capacity | `cargo run -p kantor --example overlaps_and_memory` |
| [quickstart.py](./quickstart.py) | The Rust quickstart through the Python binding | `./.venv/bin/python examples/quickstart.py` |
| [overlaps_and_memory.py](./overlaps_and_memory.py) | Python equivalent of `overlaps_and_memory.rs` showing `DropReason.Redundant` and `compact_memory` | `./.venv/bin/python examples/overlaps_and_memory.py` |
| [ogs/import_compile.py](./ogs/import_compile.py) | Prototype importer from an `OGS 1.1.0` schema to `ContextAtom` values, compiled under a token budget | `./.venv/bin/python examples/ogs/import_compile.py examples/ogs/movies.json 260` |

## Rust

### quickstart

```bash
cargo run -p kantor --example quickstart
```

```text
Selected: ["sys_core", "entity_hop1"] | Dropped: {"web_spam": BelowShadowPrice} | Raw=650 | Eff=200.0 | CacheSaved=450.0
Write approved=true PV=3.322 cost=1.200 net=+2.122
```

### overlaps_and_memory

```bash
cargo run -p kantor --example overlaps_and_memory
```

```text
no overlap penalty:   selected=["refund_policy_v1", "refund_policy_v2", "shipping_faq"] utility=14.50
with overlap penalty: selected=["refund_policy_v1", "shipping_faq"] utility=9.00 dropped={"refund_policy_v2": Redundant}
memory: retained=["user_prefers_metric"] evicted=["old_ticket_thread", "api_key_rotation_steps", "one_off_debug_log"] used_tokens=40 net_value=0.736 implied_lambda=0.0147
```

The two refund chunks carry a 5.0 overlap penalty, so the compiler keeps `refund_policy_v1` and drops `refund_policy_v2` as `Redundant`. Memory compaction runs with a 250-token capacity and keeps only `user_prefers_metric`, which uses 40 tokens.

## Python

Build the extension first:

```bash
python3 -m venv .venv
./.venv/bin/pip install maturin
./.venv/bin/maturin develop --release --manifest-path crates/kantor-py/Cargo.toml
```

Then:

```bash
./.venv/bin/python examples/quickstart.py
```

```text
Selected : ['sys_core', 'entity_hop1']
Dropped  : {'web_spam': DropReason.BelowShadowPrice}
Raw=650 Eff=200.0 Saved=450.0
Memory write approved=True (PV=3.322 vs cost=1.200)
```

These are the same selection, drops, token counts and memory decision as the Rust quickstart, printed in Python form.

```bash
./.venv/bin/python examples/overlaps_and_memory.py
```

```text
no overlap penalty:   selected=['refund_policy_v1', 'refund_policy_v2', 'shipping_faq'] utility=14.50
with overlap penalty: selected=['refund_policy_v1', 'shipping_faq'] utility=9.00 dropped={'refund_policy_v2': DropReason.Redundant}
memory: retained=['user_prefers_metric'] evicted=['old_ticket_thread', 'api_key_rotation_steps', 'one_off_debug_log'] used_tokens=40 net_value=0.736 implied_lambda=0.0147
```

## Ontology Graph Specification files

[docs/ontology-graph-spec.md](../docs/ontology-graph-spec.md) explains the importer's mapping. Compile `movies.json` under a 260-token budget:

```bash
./.venv/bin/python examples/ogs/import_compile.py examples/ogs/movies.json 260
```

```text
20 atoms from movies; budget=260
selected (13): ['node:Movie', 'prop:Movie.genre', 'prop:Movie.id', 'prop:Movie.released', 'prop:Movie.title', 'node:Person', 'node:Actor', 'prop:Actor.id', 'prop:Actor.name', 'prop:Person.born', 'prop:Person.id', 'prop:Person.name', 'rel:DIRECTED']
utility=29.50 raw_tokens=226
  dropped node:Review: DropReason.BudgetExceeded
  dropped prop:ACTED_IN.roles: DropReason.BudgetExceeded
  dropped prop:Review.id: DropReason.BudgetExceeded
  dropped prop:Review.rating: DropReason.BudgetExceeded
  dropped prop:Review.source: DropReason.BudgetExceeded
  dropped rel:ACTED_IN: DropReason.BudgetExceeded
  dropped rel:REVIEWED: DropReason.BudgetExceeded
```

The other files in [ogs/](./ogs) are the inputs and recorded results behind [docs/ogs-a2-g3.md](../docs/ogs-a2-g3.md) and [docs/ogs-assessment.md](../docs/ogs-assessment.md):

| File | What it is | Runs offline |
| :--- | :--- | :--- |
| [movies.json](./ogs/movies.json), [agent-economy.json](./ogs/agent-economy.json) | The two worked `OGS 1.1.0` schema documents | Input data |
| [a2-corpus.json](./ogs/a2-corpus.json) | Twelve short documents with hand-checked gold entities and relations | Input data |
| [g3-queries.json](./ogs/g3-queries.json) | Six retrieval queries over the corpus | Input data |
| [extract_a2.py](./ogs/extract_a2.py) | GLiNER2.5 extraction over the corpus; writes `a2-raw-results.json` | No: needs the `gliner2` package and its model |
| [a2-raw-results.json](./ogs/a2-raw-results.json) | Recorded raw extraction output | Recorded result |
| [score_a2.py](./ogs/score_a2.py) | Scores the raw output against the gold; rewrites `a2-scores.json` | Yes |
| [a2-scores.json](./ogs/a2-scores.json) | Recorded extraction scores and the extracted graph | Recorded result |
| [g3_ppr.py](./ogs/g3_ppr.py) | Personalized PageRank query reference used to score every graph | Yes |
| [g3_kantor_leg.py](./ogs/g3_kantor_leg.py) | Compiles the extracted and gold graphs with kantor and scores them; rewrites `g3-kantor-leg.json` | Yes |
| [g3_cognee_leg.py](./ogs/g3_cognee_leg.py), [g3_lightrag_leg.py](./ogs/g3_lightrag_leg.py) | The Cognee and LightRAG comparison legs | No: need those packages and LLM access |
| [g3_openrouter_shim.py](./ogs/g3_openrouter_shim.py) | Local OpenAI-compatible shim the two comparison legs call | No: needs LLM access |
| [g3-kantor-leg.json](./ogs/g3-kantor-leg.json), [g3-cognee-leg.json](./ogs/g3-cognee-leg.json), [g3-lightrag-leg.json](./ogs/g3-lightrag-leg.json) | Recorded results of the three legs | Recorded result |

`score_a2.py` and `g3_kantor_leg.py` overwrite their committed JSON when run. Rerunning them reproduces the recorded scores and hit counts; timings and the order of extracted edges can differ.
