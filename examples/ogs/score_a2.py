"""A2 scoring: GLiNER2.5 raw output against the hand-checked gold
in a2-corpus.json.

Entity scoring is reported two ways. Strict counts a prediction
only when both the mention text and the label match gold.
Span-only counts a prediction when the mention text matches a
gold entity under any label, which separates span detection
from label assignment. Relation scoring is strict on type,
subject text, and object text. Prints a JSON summary and writes
a2-scores.json, including the extracted graph for the G3 pass.
"""

from __future__ import annotations

import json
from pathlib import Path
from typing import Any

HERE = Path(__file__).parent


def norm(text: str) -> str:
    return " ".join(text.split()).strip()


def main() -> None:
    corpus = {d["id"]: d for d in json.loads((HERE / "a2-corpus.json").read_text())["documents"]}
    raw = json.loads((HERE / "a2-raw-results.json").read_text())

    ent = {"tp": 0, "fp": 0, "fn": 0}
    span = {"tp": 0, "fp": 0, "fn": 0}
    rel = {"tp": 0, "fp": 0, "fn": 0}
    per_doc: dict[str, Any] = {}
    triples_pred: list[tuple[str, str, str]] = []
    types_pred: dict[str, str] = {}

    for docres in raw["docs"]:
        gold = corpus[docres["id"]]
        out = docres["raw"]
        if isinstance(out, str):
            out = json.loads(out)
        pred_ent = {
            (norm(t), label)
            for label, texts in (out.get("entities") or {}).items()
            for t in texts
        }
        gold_ent = {(norm(e["text"]), e["label"]) for e in gold["gold_entities"]}
        pred_span = {t for t, _ in pred_ent}
        gold_span = {t for t, _ in gold_ent}
        pred_rel = {
            (rtype, norm(h), norm(t))
            for rtype, pairs in (out.get("relation_extraction") or {}).items()
            for h, t in pairs
        }
        gold_rel = {
            (r["type"], norm(r["subject"]), norm(r["object"])) for r in gold["gold_relations"]
        }
        for rtype, h, t in pred_rel:
            triples_pred.append((h, rtype, t))
        for t, label in pred_ent:
            types_pred[t] = label
        d: dict[str, Any] = {
            "ent_tp": len(pred_ent & gold_ent),
            "ent_fp": len(pred_ent - gold_ent),
            "ent_fn": len(gold_ent - pred_ent),
            "span_tp": len(pred_span & gold_span),
            "rel_tp": len(pred_rel & gold_rel),
            "rel_fp": len(pred_rel - gold_rel),
            "rel_fn": len(gold_rel - pred_rel),
            "ent_fp_detail": sorted(pred_ent - gold_ent),
            "ent_fn_detail": sorted(gold_ent - pred_ent),
            "rel_fp_detail": sorted(pred_rel - gold_rel),
            "rel_fn_detail": sorted(gold_rel - pred_rel),
        }
        per_doc[docres["id"]] = d
        ent["tp"] += d["ent_tp"]
        ent["fp"] += d["ent_fp"]
        ent["fn"] += d["ent_fn"]
        span["tp"] += d["span_tp"]
        span["fp"] += len(pred_span - gold_span)
        span["fn"] += len(gold_span - pred_span)
        rel["tp"] += d["rel_tp"]
        rel["fp"] += d["rel_fp"]
        rel["fn"] += d["rel_fn"]

    def prf(c: dict[str, int]) -> dict[str, Any]:
        p = c["tp"] / (c["tp"] + c["fp"]) if c["tp"] + c["fp"] else 0.0
        r = c["tp"] / (c["tp"] + c["fn"]) if c["tp"] + c["fn"] else 0.0
        f = 2 * p * r / (p + r) if p + r else 0.0
        return {"precision": round(p, 4), "recall": round(r, 4), "f1": round(f, 4), **c}

    summary = {
        "model": raw["model"],
        "load_seconds": raw["load_seconds"],
        "extract_seconds_total": round(sum(d["seconds"] for d in raw["docs"]), 2),
        "entities_strict": prf(ent),
        "entities_span_only": prf(span),
        "relations_strict": prf(rel),
        "per_doc": per_doc,
        "extracted_graph": {"triples": triples_pred, "types": types_pred},
    }
    (HERE / "a2-scores.json").write_text(json.dumps(summary, indent=2))
    print(json.dumps({k: v for k, v in summary.items() if k != "extracted_graph"}, indent=2))


if __name__ == "__main__":
    main()
