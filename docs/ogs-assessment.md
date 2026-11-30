# Kantor and the Neo4j Ontology Graph Specification

Assessment charged by the knowledge-formats census of 2026-11-29
(section 10, kantor named under Touches, and addendum A1). The
specification was read at the primary source. The repository
neo4j/ontology-graph-spec was cloned and read at head d3b4ec6
(2026-11-26), including the normative JSON Schema, the format
documentation under docs/modules/format, and the spec test cases.

## What the specification is

The Ontology Graph Specification (OGS) defines an ontology for a
Neo4j graph as a single YAML or JSON document. Current version is
1.1.0, announced 2026-11-05. The document carries a `schema` field
whose value is the URL of the version's JSON Schema, and that JSON
Schema is the normative definition. Schemas are immutable per
version, with a `/current/` alias. A document has a model `id`, an
author `version` the specification does not interpret, and maps of
`nodes` and `relationships`.

A node has an identifying label, optional implied and optional
labels (implied labels express a hierarchy, so an Actor that
implies Person says every actor is a person), properties, aliases,
a free-text description, and a `reference` link to an external
definition such as a schema.org term. A property has a Neo4j type
(STRING, INTEGER, FLOAT, DATE, VECTOR variants, LIST forms, and
more), and may be marked as a key, unique, or must_exist, or
constrained by one_of or a pattern. A relationship has a type,
`from` and `to` endpoints that name nodes, optional cardinality
bounds at each end (min_count, max_count, count), and its own
properties. Top-level extensions carry data-source tables and
mappings from source columns to node and relationship properties,
plus display hints, indexes, and custom data. The specification
states plainly that cardinality and one_of are part of the model
but not yet enforced in the database. Libraries exist for JVM,
JavaScript/TypeScript, and Go. There is no Rust or Python library,
which is the gap this assessment scopes.

## Why it fits kantor

An agent working against a Neo4j store needs the ontology in its
context, and ontologies are exactly the kind of structured,
dependency-laden material kantor compiles. The document already
carries the graph kantor needs. Relationships name their endpoint
nodes, so the dependency closure is explicit. Implied labels are
node-to-node dependencies. Properties belong to a node or a
relationship, so they hang under it. What kantor adds is budgeted
selection with closure, so an agent receives a connected subgraph
it can afford and never a relationship whose endpoints were
dropped, plus trust pricing for externally sourced parts of the
model and rot handling when an ontology version goes stale.

## The mapping

The importer turns a document into ContextAtom values.

| OGS construct | Atom | Depends on | Hop |
|---|---|---|---|
| node type N | node:N | node atoms of implied labels present in the document | 0 |
| property P of node N | prop:N.P | node:N | 1 |
| relationship R | rel:R | node atoms of both endpoints | 1 |
| property P of relationship R | prop:R.P | rel:R | 2 |

Trust comes from the data-source mappings. A node or relationship
targeted by a data_source_mappings entry is priced
ExternalUntrusted, because its instances arrive from an outside
feed. Everything else is Trusted. Token counts are the rendered
schema block sizes under a token counter the caller supplies.
Gains are importer policy, not specification semantics. The
prototype defaults are 3.0 for a key property, 2.0 for a
must_exist property, 1.0 for a plain property, 2.0 for a node,
2.5 for a relationship, plus 0.5 when a description is present,
and every value is overridable per atom. The specification
assigns no importance weights, and the assessment does not
pretend otherwise.

## Evidence

Two worked documents live in examples/ogs. movies.json extends
the specification's own movies example with a Person hierarchy,
a Directed relationship, and a Review node fed by an external
data source with a full table and mapping extension.
agent-economy.json describes the agent-economics domain itself.
Both validate against the pinned 1.1.0 JSON Schema from the
cloned repository, checked with a standard JSON Schema
validator. Neither document was adjusted to pass. The first
draft of movies.json failed validation because node extensions
admit only indexes, display, and custom keys, and the data
source belonged at the top level. That correction is part of
the evidence that the schema, not this document, is normative.

The prototype importer in examples/ogs/import_compile.py
implements the mapping and compiles both documents with the
shipped kantor engine. The movies document yields 20 atoms and
363 raw tokens. At a 260-token budget the compiler keeps 13
atoms. The Review subtree drops whole, because its root is
priced with the untrusted surcharge and no longer clears the
budget, and ACTED_IN drops while DIRECTED survives with both
endpoints present. The agent-economy document yields 12 atoms.
At a 150-token budget all three node subtrees survive and both
relationships drop whole. In no run is a relationship or
property selected without its dependencies.

## What does not fit

Three limits are stated plainly. First, kantor does not
re-implement the 45 KB JSON Schema. Validation against the
schema stays with the caller or with Neo4j's libraries. The
importer checks the schema URI against the known 1.0.0 and
1.1.0 values and checks referential integrity, meaning
relationship endpoints and mapping targets name nodes that
exist. Second, cardinality bounds, one_of, and patterns are
data rules. Kantor compiles schema context, it does not enforce
data rules, and the scoped support carries them as atom text
only. Third, YAML input needs a YAML parser. The kantor core is
std plus serde, so the importer belongs in a companion crate or
in the Python bindings layer where serde_yaml or PyYAML is
available, and the core engine stays unchanged.

## Scoped support

One build, sized as a small Phase 2 class item.

1. A kantor-ogs importer, JSON first, in the Python bindings
   with a Rust companion if a Rust consumer appears. It parses
   a document, checks the schema URI and referential integrity,
   and emits atoms under the mapping above, with caller-supplied
   gains and token counter.
2. Round-trip tests against the two worked documents, plus the
   specification's own example from the cloned repository, and
   a compile test proving closure under budget pressure.
3. This assessment moves into the crate documentation, and the
   importer is listed in the README as the OGS input source.

## Follow-on charges

A1 runs these worked documents through a Relate store, set and
apply under RELATE_PREVIEW=ontology, one conforming write and
one breaking write, and then queries the read-only MCP surface
against the same store, jointly with anchorwatch. A2 derives a
GLiNER2.5 extraction schema from an OGS document by the Neo4j
Agent Memory conversion pattern, and G3 measures this compile
step against Cognee and LightRAG on a fixed document set. Both
stand behind this assessment, which fixes the document set they
use, namely the two worked documents in examples/ogs.
