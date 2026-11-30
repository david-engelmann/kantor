# A2 and G3 record, GLiNER2.5 evaluation and pipeline comparison

The two remaining census charges on kantor, executed
2026-11-30. A2 asks whether GLiNER2.5, fed an extraction schema
derived from an Ontology Graph Spec document by the Neo4j Agent
Memory conversion pattern, extracts well enough over a fixed
document set to serve as kantor's intake. G3 asks how kantor's
compile step compares with the deployed memory-engine
pipelines, Cognee's cognify and LightRAG's indexing, on the
same set, with HippoRAG's PageRank retrieval as the query-side
reference. All runs are local. The LLM-backed legs call
gpt-4o-mini through this workspace's OpenRouter connector,
routed by a small OpenAI-compatible shim
(examples/ogs/g3_openrouter_shim.py) so no credential leaves
the connector's own helper. Timing figures are wall-clock on a
shared 1.5-CPU box under contention from other seats and are
reported as such, never as clean-machine benchmarks.

## The fixed set

examples/ogs/a2-corpus.json holds twelve short documents, six
per worked ontology, with hand-checked gold: 35 distinct
entities (37 mentions) and 24 relations. The query set for the
retrieval reference is examples/ogs/g3-queries.json, six
questions whose gold answers the Personalized PageRank walk in
examples/ogs/g3_ppr.py must rank first among candidates. On
the gold graph itself the walk scores 6 of 6, typed and
topology-only, so the query set has no ambiguity left in it
(one earlier question was replaced after the walk showed the
Vickrey auction is graded by two benchmarks in the corpus and
either answer is defensible).

## A2, GLiNER2.5 extraction against gold

Setup facts that cost real time and are worth recording. The
checkpoint fastino/gliner2.5-base-v1 declares the boundary
architecture in its config; GLiNER2.from_pretrained defaults
to the span class and fails on it, so loading goes through
AutoExtractor. The library gliner2 2.2.0 declares transformers
anywhere from 4.43 to below 6, but the checkpoint's config
breaks under transformers 5.24 (an ExtractorConfig attribute
error), so the run pins transformers 4.57.6, plus protobuf and
sentencepiece for the tokenizer. Model load took 254 seconds
of wall-clock under contention; extraction took 660 seconds
over the twelve documents.

Scores (examples/ogs/score_a2.py over a2-raw-results.json):

| Measure | Precision | Recall | F1 |
|---|---|---|---|
| Entities, strict label and span | 0.816 | 0.838 | 0.827 |
| Entities, span only | 0.946 | 0.946 | 0.946 |
| Relations, strict | 0.517 | 0.625 | 0.566 |

The error structure matters more than the headline numbers.

Span detection is strong; label assignment is the weak layer.
In A1 the Mechanism and Benchmark labels are exactly swapped
between the Vickrey auction and the Common Random Numbers
harness, and in A4 both auctions come back labelled Benchmark
with Mechanism empty. Benchmark names over-extend by one word
in A3 and A6 ("Efficiency Ledger benchmark", "Disclosure
Audit benchmark"), which costs the entity point and then the
relation points that depend on the exact span.

DIRECTED is systematically misattributed in the movies
documents. In M1, M2, and M5 the model attaches DIRECTED to
the actor and misses the director entirely, and it invents
REVIEWED relations for actors in the same documents. The
model appears to bind the most salient person in the sentence
to every person-relation the schema offers. ACTED_IN, by
contrast, is nearly perfect.

One schema-coverage failure: M6's Shenzhen is extracted and
wired into DIRECTED and REVIEWED relations although the
ontology has no location type. A schema-conditioned extractor
still forces unmatched content into the nearest relation.

Adoption verdict for kantor's intake: GLiNER2.5 with an
OGS-derived schema is a credible first pass for entities
(span F1 0.946) and an untrustworthy one for relations
(F1 0.566) and for label assignment where two types are
semantically adjacent. An intake built on it needs a
verification layer over relations, which is precisely the
layer kantor's trust classes and the assessment's
referential-integrity checks describe. The scoped kantor-ogs
importer should therefore treat extracted relations as
ExternalUntrusted until checked, and may treat entity spans
as a candidate set rather than a result.

## G3, the pipeline comparison

Three pipelines over the same twelve documents.

Kantor pipeline. GLiNER2.5 extraction (above), instance atoms
by the importer's mapping, then compile. Compile itself is
negligible: 0.3 to 62 milliseconds for the whole corpus
graph, against 660 seconds of extraction. At a binding
120-token budget the extracted graph's packet reaches utility
81.0 against the gold graph's 83.5 (utility is graph-internal
and is compared here only because the two graphs share the
gain policy). Under the PPR reference the extracted graph
scores 4 of 6, typed and topology-only; the two misses trace
to A2 errors already named (the over-extended Disclosure
Audit span, and Lowell Sherman left with no extracted
relation at all).

LightRAG 1.5.8. Indexing the twelve documents took 307
seconds total (19 to 38 seconds per document, LLM calls
through the shim, embeddings from a local all-MiniLM-L6-v2).
The graph holds 37 nodes and 29 edges, comparable in size to
gold's 35 entities and 24 relations. Under the PPR reference
with casefold name canonicalization it scores 5 of 6, typed
and topology-only. The one miss is an entity-naming
divergence: LightRAG names the node "Myerson Auction
Mechanism", so the seed "Myerson auction" never resolves.
Its own entity types are free-form and lowercase (movies come
back typed "content"), so the typed score relies on the
gold-label normalization recorded in g3_lightrag_leg.py. Two
integration facts: LightRAG 1.5.8 passes its own model name
into the LLM callable, which collides with a
functools.partial binding; and importing the package upgrades
its OpenAI dependency in place via pipmaster.

Cognee 1.6.11. add took 43 seconds and cognify 209 seconds
through the same shim, with fastembed embeddings. The graph
holds 82 nodes and 67 edges, but Cognee's graph is a working
graph, not an entity graph: document and chunk nodes,
EntityType nodes, and entity nodes share it. Entity coverage
is good: 29 of 35 gold entities appear under their exact
names, and the other six appear in normalized variants
(apostrophes stripped in "ryan oneal", descriptors attached
in "truth-telling agent ada", "agent piotr", "myerson
auction mechanism", "disclosure audit benchmark"). Under the
PPR reference over the raw exported graph it scores 4 of 6
typed and 0 of 6 topology-only, and the failure mode is
structural: EntityType nodes such as "benchmark" connect
every benchmark in the corpus, so walk mass leaks across
documents (the scoring-auction seed returns the Common
Random Numbers harness). An entity-only projection is the
fairer retrieval surface for Cognee; the raw-graph scores
stand here as the conservative bound, with the projection
left as follow-up work. One extraction chunk also failed on
a fenced JSON response the structured-output parser refused,
and Cognee continued with a partial graph.

## What this proves and what it does not

On this corpus the three pipelines land within one query of
each other on the typed retrieval reference (extracted 4,
Cognee 4, LightRAG 5, gold 6), and the differences are all
traceable to named, mechanical causes: label swaps and
relation misattribution in the local extractor, an entity
name divergence in LightRAG, and type-node shortcuts in
Cognee's raw graph. Kantor's own step, compile, is three
orders of magnitude cheaper than every extraction or
indexing step measured and loses almost nothing at a binding
budget (81.0 against 83.5). The comparison therefore supports
the assessment's architecture: extraction quality is the
contested layer, it belongs outside the engine, and what the
engine receives from any of these pipelines should arrive
with trust classes attached and its relations checked.
Nothing here measures any pipeline at scale, on long
documents, or on text unlike the corpus's short declarative
sentences, and the timing figures carry the contention
caveat stated at the top.
