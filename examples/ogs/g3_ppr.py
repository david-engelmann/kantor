"""G3 query-side reference: Personalized PageRank over an entity
graph, HippoRAG's retrieval algorithm, applied as the common
query layer for the pipeline comparison.

Input graphs are normalized triples (subject, relation, object)
over entity mention texts, plus an entity type map. For each
query in g3-queries.json the walk is seeded at the seed entity
and the expected answer must rank first among non-seed entities
of the answer type. Operates on any triple set, so the gold
graph, the GLiNER2.5-extracted graph, and any other pipeline's
graph are scored identically.
"""

from __future__ import annotations

import json
from collections import defaultdict
from pathlib import Path
from typing import Any

HERE = Path(__file__).parent
DAMPING = 0.85
ITERS = 100


def pagerank(triples: list[tuple[str, str, str]], seed: str) -> dict[str, float]:
    nodes: set[str] = set()
    out: dict[str, list[str]] = defaultdict(list)
    for s, _r, o in triples:
        nodes.add(s)
        nodes.add(o)
        out[s].append(o)
        out[o].append(s)  # undirected walk, as in HippoRAG's graph pass
    if seed not in nodes:
        return {}
    rank = {n: (1.0 if n == seed else 0.0) for n in nodes}
    for _ in range(ITERS):
        nxt = {n: (1.0 - DAMPING) * (1.0 if n == seed else 0.0) for n in nodes}
        for n in nodes:
            if not out[n]:
                continue
            share = DAMPING * rank[n] / len(out[n])
            for m in out[n]:
                nxt[m] += share
        if max(abs(nxt[n] - rank[n]) for n in nodes) < 1e-12:
            rank = nxt
            break
        rank = nxt
    return rank


def gold_graph() -> tuple[list[tuple[str, str, str]], dict[str, str]]:
    corpus = json.loads((HERE / "a2-corpus.json").read_text())
    triples: list[tuple[str, str, str]] = []
    types: dict[str, str] = {}
    for doc in corpus["documents"]:
        for e in doc["gold_entities"]:
            types[e["text"]] = e["label"]
        for r in doc["gold_relations"]:
            triples.append((r["subject"], r["type"], r["object"]))
    return triples, types


def score(triples: list[tuple[str, str, str]], types: dict[str, str]) -> dict[str, Any]:
    queries = json.loads((HERE / "g3-queries.json").read_text())["queries"]
    rows = []
    hits = 0
    for q in queries:
        rank = pagerank(triples, q["seed"])
        candidates = sorted(
            (
                (score_, name)
                for name, score_ in rank.items()
                if name != q["seed"] and types.get(name) == q["answer_type"]
            ),
            reverse=True,
        )
        top = candidates[0][1] if candidates else None
        hit = top == q["answer"]
        hits += hit
        rows.append({"id": q["id"], "top": top, "expected": q["answer"], "hit": hit})
    return {"hits": hits, "of": len(queries), "rows": rows}


if __name__ == "__main__":
    triples, types = gold_graph()
    print(json.dumps(score(triples, types), indent=2))
