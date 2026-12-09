# kantor docs

This folder documents the `kantor` crate, its Python bindings, and its Neo4j Ontology Graph Specification (`OGS`) integration and evaluation records. Every user page names the functions in [`crates/kantor/src/lib.rs`](../crates/kantor/src/lib.rs) that implement each step.

## Install

```sh
pip install kantor   # Python 3.9+ (prebuilt wheels)
cargo add kantor   # Rust
```

## User documentation

| Page | What it covers |
| :--- | :--- |
| [api.md](./api.md) | Every public type and method, its parameters, defaults, result fields, snapshots, and errors |
| [how-it-works.md](./how-it-works.md) | Worked walkthrough of Kantorovich shadow prices, Picard closure, Minoux overlap discounting, and NPV memory compaction |
| [ontology-graph-spec.md](./ontology-graph-spec.md) | How to map Neo4j Ontology Graph Specification (`OGS 1.1.0`) JSON schemas to `ContextAtom` DAGs and compile budgeted subgraphs with [`examples/ogs/import_compile.py`](../examples/ogs/import_compile.py) |
| [../README.md](../README.md) | Overview, reproducible `cargo run` quickstart, scope table, math specification, and benchmarks |
| [../examples/README.md](../examples/README.md) | Index of every example and `examples/ogs` file, with the output of each runnable one |
| [../crates/kantor/examples/quickstart.rs](../crates/kantor/examples/quickstart.rs) | The Rust quickstart shown in the README |
| [../examples/quickstart.py](../examples/quickstart.py) | The matching flow through the Python `abi3` bindings |
| [../crates/kantor/examples/overlaps_and_memory.rs](../crates/kantor/examples/overlaps_and_memory.rs) | Overlap penalties with `DropReason::Redundant`, and memory compaction under a token capacity |
| [../examples/overlaps_and_memory.py](../examples/overlaps_and_memory.py) | Python equivalent of `overlaps_and_memory.rs` through `kantor-py` |
| [../crates/kantor/tests/phase1_oracles.rs](../crates/kantor/tests/phase1_oracles.rs) | Oracle tests checking Picard closure optimality against brute-force subset enumeration and 10k snapshot fuzzing |
| [../crates/kantor/tests/phase2_lazy.rs](../crates/kantor/tests/phase2_lazy.rs) | Randomized 200-instance equivalence oracle for Minoux lazy overlap compilation and `DropReason::Redundant` |
| [../benchmarks/bench_depth_law.py](../benchmarks/bench_depth_law.py) | 50-workload 3-hop knowledge-graph benchmark ([../benchmarks/results/latest.json](../benchmarks/results/latest.json)) |
| [../benchmarks/bench_rag_dedup.py](../benchmarks/bench_rag_dedup.py) | Near-duplicate RAG corpus benchmark against MMR ([../benchmarks/results/dedup_latest.json](../benchmarks/results/dedup_latest.json)) |
| [demo/capture.py](./demo/capture.py) | Renders a real command's stdout to an SVG, used for [../assets/demo.svg](../assets/demo.svg) |
| [../CHANGELOG.md](../CHANGELOG.md) | Release history from `0.1.0` through `0.4.0` |
| [../CONTRIBUTING.md](../CONTRIBUTING.md) | Local formatting, clippy, rustdoc, stubtest, mypy, and test checks |

## Evaluation records (Ontology Graph Spec)

These primary evaluation records document the schema assessment, live store interop, and extraction/pipeline benchmarks over [`examples/ogs/`](../examples/ogs/):

| Record | What it covers |
| :--- | :--- |
| [ogs-assessment.md](./ogs-assessment.md) | Assessment of Neo4j `ontology-graph-spec` `1.1.0`, mapping table to `ContextAtom` closures, worked `movies.json` and `agent-economy.json` schemas, and scope boundaries |
| [ogs-a1-interop.md](./ogs-a1-interop.md) | Interop record testing `movies.json` and `agent-economy.json` against Relate `v1.4.0` (`db.ontology.*` constraint enforcement and read-only MCP schema queries) |
| [ogs-a2-g3.md](./ogs-a2-g3.md) | `GLiNER2.5` extraction evaluation (`A2`) and pipeline comparison (`G3`) against Cognee, LightRAG, and Personalized PageRank over a 12-document gold corpus |
| [math.md](./math.md) | Formal equations, decision rules, and theoretical guarantees |

Running `cargo doc --no-deps -p kantor --open` builds the full Rust API reference locally from source comments.
