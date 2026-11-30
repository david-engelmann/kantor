# A1 interop record, kantor half

The joint interop run charged by the knowledge-formats census
addendum A1, executed 2026-11-30 against Relate v1.4.0 (release
binary relate-linux-amd64, SHA256 verified against the release
SHA256SUMS; the repository relatedb/relate was read at head
872866d for its ontology procedures reference). Kantor's worked
documents are the two files in examples/ogs. Anchorwatch runs
its own half with its loader documents. Nothing in the Relate
repository was modified. Relate is an interop surface here, not
a dependency, per the census caveat.

## Setup facts

The four procedures db.ontology.set, get, apply, and drop are
gated behind RELATE_PREVIEW=ontology, read once when the store
opens. A second gate appeared during the run. Applying the
movies document failed with a semantic error naming the preview
feature graph-type-implied-labels, because the document uses
implied labels. The full run therefore used
RELATE_PREVIEW=ontology,graph-type-implied-labels. Relate
accepts only the exact 1.1.0 schema URI at set time. The 1.0.0
URI fails the gate with no migration path, which is stricter
than the kantor importer policy recorded in the assessment.

## Results

| Leg | Outcome |
|---|---|
| set movies.json | stored; get('json') returns the document in canonical form, with the label shorthand expanded to labels.identifier and the key shorthand expanded to constraints |
| apply movies | one row, ontology Movies, 27 constraints created, 0 dropped; skipped list names exactly the constructs with no graph-type equivalent, namely aliases, all six cardinality bounds, descriptions, one_of on Movie.genre, and references |
| conforming node write | CREATE (:Actor:Person {id, name, born}) and (:Movie {id, title, genre, released}) succeed |
| implied label enforcement | CREATE (:Actor {id, name}) without the Person label fails with ConstraintValidationFailed, node with label Actor must also have label Person |
| conforming relationship | ACTED_IN from Actor to Movie with the roles list property succeeds and reads back |
| breaking write, missing must_exist | CREATE (:Movie {id, genre}) without title fails with ConstraintValidationFailed, requires properties |
| breaking write, wrong property type | CREATE (:Actor:Person {name: 42}) fails with ConstraintValidationFailed, property type |
| breaking write, wrong endpoints | ACTED_IN created from Movie to Actor fails with ConstraintValidationFailed, endpoint label presence verification failed |
| set and apply agent-economy.json | stored and applied in a fresh store, 17 constraints created; skipped names cardinalities, descriptions, and one_of on Agent.kind |
| conforming economy writes | Agent, Mechanism, Benchmark nodes and a PARTICIPATES_IN relationship succeed |
| breaking economy writes | PARTICIPATES_IN aimed at a Benchmark fails on endpoint labels; a Mechanism without its must_exist family fails on required properties |
| MCP handshake | relate serve --mcp --read-only answers initialize with protocolVersion 2024-11-05 and server relate-mcp 1.4.0, the older handshake shape the census recorded |
| MCP tools | tools/list returns exactly read_cypher and get_schema |
| MCP get_schema | returns the live graph schema, with Actor carrying born, id, name and the ACTED_IN relationship to Movie with its roles property, matching the applied ontology |
| MCP read_cypher | takes its argument as statement, not query; the Actor to Movie query returns the one written row |
| MCP write refusal | a CREATE through the read-only surface returns an error, only MATCH queries are allowed |

## What this proves and what it does not

Kantor's worked documents hold against a real OGS consumer.
They validate against the normative schema, Relate stores and
applies them, the applied form enforces key, must_exist,
property type, endpoint, and implied-label rules on writes, and
the read-only MCP surface serves the resulting graph. The
descriptive layer (descriptions, aliases, references) and the
data rules the specification itself leaves unenforced
(cardinality, one_of) are stored and reported as skipped at
apply, never silently enforced and never silently dropped from
the document.

Two limits stand. The apply path needs the second preview flag
when a document uses implied labels, so a consumer that wants
the full document shape must opt in twice. And Relate's schema
gate is exact-version only, so a document written against OGS
1.0.0 needs resubmission in 1.1.0 shape before Relate will hold
it. Both are recorded here as interop facts for the importer
scoped in the assessment, whose referential-integrity checks
mirror the endpoint and key rules this run exercised.
