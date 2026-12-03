"""G3 Cognee leg: run Cognee 1.6.11's cognify pipeline over the
fixed corpus, LLM routed through the local OpenRouter shim
(gpt-4o-mini), embeddings via Cognee's bundled fastembed engine.
Exports the built graph if the graph engine exposes it, and
scores it with the PPR reference under the same casefold
canonicalization used for the LightRAG leg.
"""

from __future__ import annotations

import asyncio
import json
import os
import sys
import time
from pathlib import Path
from typing import Any

os.environ.setdefault("LLM_PROVIDER", "openai")
os.environ.setdefault("LLM_MODEL", "openai/gpt-4o-mini")
os.environ.setdefault("LLM_ENDPOINT", "http://127.0.0.1:8932/v1")
os.environ.setdefault("LLM_API_KEY", "shim")
os.environ.setdefault("EMBEDDING_PROVIDER", "fastembed")
os.environ.setdefault("EMBEDDING_MODEL", "sentence-transformers/all-MiniLM-L6-v2")
os.environ.setdefault("TELEMETRY_DISABLED", "1")
os.environ.setdefault("COGNEE_TELEMETRY_DISABLED", "1")
os.environ.setdefault("DB_PROVIDER", "sqlite")
os.environ.setdefault("VECTOR_DB_PROVIDER", "lancedb")
os.environ.setdefault("GRAPH_DATABASE_PROVIDER", "ladybug")

HERE = Path(__file__).parent
sys.path.insert(0, str(HERE))
ROOT = Path.home() / "workspace/agent-economics/a2-run/cognee-root"
ROOT.mkdir(parents=True, exist_ok=True)
os.environ.setdefault("COGNEE_ROOT", str(ROOT))
os.environ.setdefault("DATA_ROOT_DIRECTORY", str(ROOT / "data"))
os.environ.setdefault("SYSTEM_ROOT_DIRECTORY", str(ROOT / "system"))

import cognee  # type: ignore[import-not-found]  # noqa: E402
from g3_ppr import gold_graph, pagerank, score  # noqa: E402


async def main() -> None:
    corpus = json.loads((HERE / "a2-corpus.json").read_text())["documents"]
    await cognee.prune.prune_data()
    await cognee.prune.prune_system(metadata=True)
    t0 = time.time()
    await cognee.add([d["text"] for d in corpus], dataset_name="g3corpus")
    t_add = time.time() - t0
    t1 = time.time()
    await cognee.cognify(datasets=["g3corpus"])
    t_cognify = time.time() - t1

    out: dict[str, Any] = {
        "add_seconds": round(t_add, 2),
        "cognify_seconds": round(t_cognify, 2),
    }
    try:
        from cognee.infrastructure.databases.graph import get_graph_engine  # type: ignore[import-not-found]

        engine = await get_graph_engine()
        nodes, edges = await engine.get_graph_data()
        _g, g_types = gold_graph()
        canon = {name.casefold(): name for name in g_types}

        def c(n: str) -> str:
            return canon.get(str(n).casefold(), str(n))

        triples: list[tuple[str, str, str]] = []
        types: dict[str, str] = {}
        for node in nodes:
            nid, data = node[0], node[1] if len(node) > 1 else {}
            name = c(data.get("name", str(nid)) if isinstance(data, dict) else str(nid))
            types[name] = g_types.get(name, "unknown")
            types.setdefault(c(str(nid)), types[name])
        id2name: dict[str, str] = {}
        for node in nodes:
            nid, data = node[0], node[1] if len(node) > 1 else {}
            id2name[str(nid)] = c(data.get("name", str(nid)) if isinstance(data, dict) else str(nid))
        for e in edges:
            s, t = id2name.get(str(e[0])), id2name.get(str(e[1]))
            if s and t:
                triples.append((s, "RELATED", t))
        out["graph_nodes"] = len(nodes)
        out["graph_edges"] = len(triples)
        out["ppr_typed_casefold"] = score(triples, types)
        queries = json.loads((HERE / "g3-queries.json").read_text())["queries"]
        rows: list[dict[str, Any]] = []
        hits = 0
        for q in queries:
            rank = pagerank(triples, q["seed"])
            cand = sorted(((s, n) for n, s in rank.items() if n != q["seed"]), reverse=True)
            top = cand[0][1] if cand else None
            hit = top == q["answer"]
            hits += hit
            rows.append({"id": q["id"], "top": top, "expected": q["answer"], "hit": hit})
        out["ppr_topology_only_casefold"] = {"hits": hits, "of": len(queries), "rows": rows}
        out["node_names"] = sorted(types)
    except Exception as e:  # the export surface is version-specific; record what happened
        out["graph_export_error"] = f"{type(e).__name__}: {e}"
    (HERE / "g3-cognee-leg.json").write_text(json.dumps(out, indent=2))
    print(json.dumps(out, indent=2)[:1500])


if __name__ == "__main__":
    asyncio.run(main())
