"""A2 extraction run: derive GLiNER2.5 schemas from the worked OGS
documents by the Neo4j Agent Memory conversion pattern and extract
over the fixed corpus in a2-corpus.json.

Conversion pattern (Neo4j Agent Memory, verified in census item
46): each ontology node type becomes an entity label carrying its
description; each implied label is added as a label of its own;
each relationship type becomes a relation carrying its
description plus its permitted endpoint labels in words.

Model: fastino/gliner2.5-base-v1, CPU, library gliner2 2.2.0.
Raw model output is saved verbatim to a2-raw-results.json next to
this script; scoring lives in score_a2.py.
"""

from __future__ import annotations

import json
import time
from pathlib import Path

from gliner2 import AutoExtractor, Schema

HERE = Path(__file__).parent


def schema_from_ogs(doc: dict) -> Schema:
    entities: dict[str, dict[str, str]] = {}
    for name, node in (doc.get("nodes") or {}).items():
        entities[name] = {"description": node.get("description", name)}
        for implied in ((node.get("labels") or {}).get("implied") or []):
            entities.setdefault(implied, {"description": implied})
    relations: dict[str, dict[str, str]] = {}
    for rname, rel in (doc.get("relationships") or {}).items():
        desc = rel.get("description", rname)
        frm, to = rel["from"]["node"], rel["to"]["node"]
        relations[rname] = {
            "description": f"{desc} The subject is a {frm} and the object is a {to}."
        }
    return Schema().entities(entities).relations(relations).build()


def main() -> None:
    corpus = json.loads((HERE / "a2-corpus.json").read_text())
    schemas = {}
    for name in ("movies", "agent-economy"):
        doc = json.loads((HERE / f"{name}.json").read_text())
        schemas[doc["id"]] = schema_from_ogs(doc)
    domain_schema = {"movies": "movies", "agent-economy": "agent-economy"}

    t0 = time.time()
    # AutoExtractor resolves the checkpoint's declared architecture
    # (gliner2.5-base-v1 declares "boundary"); GLiNER2.from_pretrained
    # defaults to the span class and fails on this checkpoint.
    extractor = AutoExtractor.from_pretrained("fastino/gliner2.5-base-v1")
    load_s = time.time() - t0
    print(f"model loaded in {load_s:.1f}s")

    results = {"model": "fastino/gliner2.5-base-v1", "load_seconds": load_s, "docs": []}
    for entry in corpus["documents"]:
        schema = schemas[domain_schema[entry["domain"]]]
        t1 = time.time()
        out = extractor.extract(entry["text"], schema)
        dt = time.time() - t1
        results["docs"].append({"id": entry["id"], "seconds": dt, "raw": out})
        print(f"{entry['id']}: {dt:.2f}s -> {json.dumps(out)[:220]}")
    (HERE / "a2-raw-results.json").write_text(json.dumps(results, indent=2, default=str))
    print("raw results saved")


if __name__ == "__main__":
    main()
