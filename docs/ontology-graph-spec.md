# Compiling Neo4j Ontology Graph Specification (`OGS`) Schemas

An agent querying a property graph needs the graph's ontology in its prompt, yet full production ontologies frequently exceed the context budget an agent can spend per turn. Dropping schema elements by raw similarity can leave relationship types whose endpoint nodes were evicted or child labels stripped of their implied parent labels.

Neo4j's **Ontology Graph Specification (`OGS 1.1.0`)** encodes node labels, implied label hierarchies, properties, relationships, and external data-source mappings in a single JSON/YAML document, making every structural dependency explicit. [`examples/ogs/import_compile.py`](../examples/ogs/import_compile.py) maps an OGS JSON document into `kantor::ContextAtom` values so `ContextCompiler::compile` selects an affordable, dependency-closed sub-ontology.

## Structural mapping

| OGS construct | `ContextAtom` ID | `dependencies` | `hop_depth` | `trust_tier` |
| :--- | :--- | :--- | :---: | :--- |
| Node type `N` | `node:N` | `node:L` for each implied label `L` in the document | `0` | `ExternalUntrusted` if targeted by `extensions.data_source_mappings`, else `Trusted` |
| Property `P` on node `N` | `prop:N.P` | `["node:N"]` | `1` | Inherits `node:N` |
| Relationship `R` (`from -> to`) | `rel:R` | `["node:<from>", "node:<to>"]` | `1` | `ExternalUntrusted` if targeted by `extensions.data_source_mappings`, else `Trusted` |
| Property `P` on relationship `R` | `prop:R.P` | `["rel:R"]` | `2` | Inherits `rel:R` |

Because every property depends on its owning node or relationship and every relationship depends on both endpoint nodes, Picard closure guarantees that **no relationship is ever emitted into the prompt without both of its endpoint node definitions**, and no implied subtype is emitted without its parent label. Nodes or relationships populated by external data-source feeds automatically receive `TrustTier::ExternalUntrusted`, applying `untrusted_surcharge` when context budgets tighten.

Default importer gains (`3.0` for `key` properties, `2.0` for `must_exist` properties, `1.0` for optional properties, `2.0` for nodes, `2.5` for relationships, plus `0.5` when a `description` is present) are caller policy rather than OGS semantics; `to_atoms(doc, gains=...)` accepts per-atom overrides.

## Running the prototype importer

Two schema-validated `OGS 1.1.0` documents ship in [`examples/ogs/`](../examples/ogs/):
- [`examples/ogs/movies.json`](../examples/ogs/movies.json) (`20` atoms, `363` estimated tokens, including an `Actor -> Person` implied-label hierarchy and an externally mapped `Review` subtree).
- [`examples/ogs/agent-economy.json`](../examples/ogs/agent-economy.json) (`12` atoms describing mechanisms, agents, and benchmarks).

With `kantor` installed in your Python environment, compile `movies.json` under a `260`-token budget:

```sh
python examples/ogs/import_compile.py examples/ogs/movies.json 260
```

Output:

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

At a `260`-token cap, `kantor` retains `13` atoms (`226` raw tokens): `Movie`, `Person`, `Actor` (with its implied `Person` parent), and `DIRECTED` (with both endpoints intact), while dropping the surcharge-penalized external `Review` subtree whole.

## Scope boundaries and evaluation records

- **Normative JSON Schema validation stays external.** `import_compile.py` checks the `schema` URI (`1.0.0` or `1.1.0`) and referential integrity across endpoints and mappings, rather than re-embedding the 45 KB JSON Schema in `kantor` core.
- **Database constraint enforcement stays with the graph store.** Cardinality bounds, `one_of`, and regex patterns travel as schema context text for the agent.
- For full empirical records, including Relate `v1.4.0` constraint/MCP interop and `GLiNER2.5` extraction + Cognee/LightRAG/PageRank comparisons, see [ogs-assessment.md](./ogs-assessment.md), [ogs-a1-interop.md](./ogs-a1-interop.md), and [ogs-a2-g3.md](./ogs-a2-g3.md).
