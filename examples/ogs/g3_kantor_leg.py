"""G3 kantor leg: compile the extracted graph (and, for contrast,
the gold graph) with kantor's engine, and score both graphs with
the PPR query reference in g3_ppr.py.

Instance atoms follow the importer's mapping shape. Each entity
instance is a node atom at hop 0 with gain 2.0. Each relation
instance is a rel atom at hop 1 with gain 2.5 depending on both
endpoint node atoms, admitted only when both endpoints were
extracted as entities. Token costs use the importer's
est_tokens estimate over the atom's rendered text.
"""

from __future__ import annotations

import json
import sys
import time
from pathlib import Path
from typing import Any

HERE = Path(__file__).parent
sys.path.insert(0, str(HERE))

import kantor  # noqa: E402
from g3_ppr import gold_graph, score  # noqa: E402
from import_compile import est_tokens  # noqa: E402


def compile_graph(
    triples: list[tuple[str, str, str]], types: dict[str, str], budget: int
) -> dict[str, Any]:
    atoms = []
    for name in types:
        atoms.append(
            kantor.ContextAtom(
                f"inst:{name}", est_tokens(name), 2.0, 0, 1.0, None, False, "trusted", []
            )
        )
    admitted = 0
    for s, r, o in triples:
        if s in types and o in types:
            admitted += 1
            atoms.append(
                kantor.ContextAtom(
                    f"relinst:{r}:{s}->{o}",
                    est_tokens(f"{s} {r} {o}"),
                    2.5,
                    1,
                    1.0,
                    None,
                    False,
                    "trusted",
                    [f"inst:{s}", f"inst:{o}"],
                )
            )
    compiler = kantor.ContextCompiler(0.02, 0.5, 2.0, None, 0.0)
    t0 = time.time()
    packet = compiler.compile(atoms, budget)
    dt = time.time() - t0
    return {
        "budget": budget,
        "atoms_offered": len(atoms),
        "relations_admitted": admitted,
        "atoms_selected": len(packet.selected_ids),
        "utility": round(packet.total_utility, 2),
        "raw_tokens": packet.raw_tokens,
        "compile_seconds": round(dt, 4),
    }


def main() -> None:
    scores = json.loads((HERE / "a2-scores.json").read_text())
    ext = scores["extracted_graph"]
    ext_triples: list[tuple[str, str, str]] = [
        (str(t[0]), str(t[1]), str(t[2])) for t in ext["triples"]
    ]
    ext_types: dict[str, str] = dict(ext["types"])
    g_triples, g_types = gold_graph()

    out = {
        "ppr_extracted": score(ext_triples, ext_types),
        "ppr_gold": score(g_triples, g_types),
        "compile_extracted_b260": compile_graph(ext_triples, ext_types, 260),
        "compile_gold_b260": compile_graph(g_triples, g_types, 260),
        "compile_extracted_b120": compile_graph(ext_triples, ext_types, 120),
        "compile_gold_b120": compile_graph(g_triples, g_types, 120),
    }
    (HERE / "g3-kantor-leg.json").write_text(json.dumps(out, indent=2))
    print(json.dumps(out, indent=2))


if __name__ == "__main__":
    main()
