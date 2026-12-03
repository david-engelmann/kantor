"""G3 LightRAG leg: index the fixed corpus with LightRAG 1.5.8,
LLM calls routed through the local OpenRouter shim (gpt-4o-mini),
embeddings from a local all-MiniLM-L6-v2 encoder. Exports the
built graph, normalizes it to triples plus a type map, and
scores it with the PPR reference in g3_ppr.py, both with the
type filter (types normalized to gold labels for entities whose
text matches gold, LightRAG's own type otherwise) and
topology-only (no type filter).
"""

from __future__ import annotations

import asyncio
from collections.abc import Awaitable, Callable
import json
import sys
import time
from pathlib import Path
from typing import Any

import networkx as nx  # type: ignore[import-untyped]
import numpy as np  # type: ignore[import-not-found]

HERE = Path(__file__).parent
sys.path.insert(0, str(HERE))
WORK = Path.home() / "workspace/agent-economics/a2-run/lightrag-work2"

from lightrag import LightRAG  # type: ignore[import-not-found]  # noqa: E402
from lightrag.llm.openai import openai_complete_if_cache  # type: ignore[import-not-found]  # noqa: E402
from lightrag.utils import EmbeddingFunc  # type: ignore[import-not-found]  # noqa: E402
from g3_ppr import gold_graph, pagerank  # noqa: E402
import g3_ppr  # noqa: E402


def build_embedder() -> Callable[[list[str]], Awaitable[Any]]:
    import torch  # type: ignore[import-not-found]
    from transformers import AutoModel, AutoTokenizer  # type: ignore[import-not-found]

    tok = AutoTokenizer.from_pretrained("sentence-transformers/all-MiniLM-L6-v2")
    model = AutoModel.from_pretrained("sentence-transformers/all-MiniLM-L6-v2")
    model.eval()

    async def embed(texts: list[str]) -> Any:
        enc = tok(texts, padding=True, truncation=True, max_length=512, return_tensors="pt")
        with torch.no_grad():
            out = model(**enc).last_hidden_state
        mask = enc["attention_mask"].unsqueeze(-1).float()
        vec = (out * mask).sum(1) / mask.sum(1).clamp(min=1e-9)
        return torch.nn.functional.normalize(vec, p=2, dim=1).numpy()

    return embed


async def main() -> None:
    corpus = json.loads((HERE / "a2-corpus.json").read_text())["documents"]

    async def llm(
        prompt: str,
        system_prompt: str | None = None,
        history_messages: list[dict[str, Any]] | None = None,
        **kwargs: Any,
    ) -> Any:
        # LightRAG 1.5.8 passes its own model= from the role config;
        # a functools.partial binding collides with it, so the model
        # is fixed here inside a plain wrapper instead.
        kwargs.pop("model", None)
        return await openai_complete_if_cache(
            "openai/gpt-4o-mini",
            prompt,
            system_prompt=system_prompt,
            history_messages=history_messages or [],
            base_url="http://127.0.0.1:8932/v1",
            api_key="shim",
            **kwargs,
        )
    rag = LightRAG(
        working_dir=str(WORK),
        llm_model_func=llm,
        embedding_func=EmbeddingFunc(embedding_dim=384, max_token_size=512, func=build_embedder()),
    )
    await rag.initialize_storages()
    per_doc: dict[str, float] = {}
    t_all = time.time()
    for doc in corpus:
        t0 = time.time()
        await rag.ainsert(doc["text"], ids=[doc["id"]])
        per_doc[doc["id"]] = round(time.time() - t0, 2)
    total = round(time.time() - t_all, 2)
    await rag.finalize_storages()

    graphml = sorted(WORK.glob("*.graphml"))
    if graphml:
        graph = nx.read_graphml(str(graphml[0]))
        nodes = [(str(n), dict(d)) for n, d in graph.nodes(data=True)]
        edges = [(str(u), str(v)) for u, v in graph.edges()]
    else:
        storage = rag.chunk_entity_relation_graph
        raw_nodes = await storage.get_all_nodes()
        raw_edges = await storage.get_all_edges()
        nodes = [(str(n["id"]), dict(n)) for n in raw_nodes]
        edges = [(str(e["source"]), str(e["target"])) for e in raw_edges]
    _g_triples, g_types = gold_graph()
    triples: list[tuple[str, str, str]] = []
    types: dict[str, str] = {}
    for n, data in nodes:
        name = n.strip('"')
        types[name] = g_types.get(name, str(data.get("entity_type", "unknown")).strip('"'))
    for u, v in edges:
        triples.append((u.strip('"'), "RELATED", v.strip('"')))

    typed = g3_ppr.score(triples, types)
    queries = json.loads((HERE / "g3-queries.json").read_text())["queries"]
    topo_rows: list[dict[str, Any]] = []
    topo_hits = 0
    for q in queries:
        rank = pagerank(triples, q["seed"])
        cand = sorted(((s, n) for n, s in rank.items() if n != q["seed"]), reverse=True)
        top = cand[0][1] if cand else None
        hit = top == q["answer"]
        topo_hits += hit
        topo_rows.append({"id": q["id"], "top": top, "expected": q["answer"], "hit": hit})

    out = {
        "index_seconds_total": total,
        "index_seconds_per_doc": per_doc,
        "graph_nodes": len(nodes),
        "graph_edges": len(edges),
        "ppr_typed": typed,
        "ppr_topology_only": {"hits": topo_hits, "of": len(queries), "rows": topo_rows},
        "lightrag_types": {n.strip('"'): str(d.get("entity_type")) for n, d in nodes},
    }
    (HERE / "g3-lightrag-leg.json").write_text(json.dumps(out, indent=2))
    print(json.dumps({k: v for k, v in out.items() if k != "lightrag_types"}, indent=2))


if __name__ == "__main__":
    asyncio.run(main())
