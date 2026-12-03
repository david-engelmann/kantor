"""Prototype OGS 1.1.0 -> kantor importer (assessment evidence, not the product).

Implements the mapping scoped in docs/ogs-assessment.md:

* node type N            -> atom node:N            (hop 0)
* property P of N        -> atom prop:N.P          (hop 1, depends on node:N)
* relationship R         -> atom rel:R             (hop 1, depends on both
                                                    endpoint node atoms)
* property P of R        -> atom prop:R.P          (hop 2, depends on rel:R)
* implied label L of N   -> node:N depends on node:L when L is in the doc
* a node or relationship targeted by a data_source_mappings entry
  is ExternalUntrusted; everything else is Trusted.

Tokens are the rendered schema-block size in words x 1.33 (a plain
tokenizer-free estimate; the product importer would take a counter).
Default gains are importer policy, not spec semantics: key property
3.0, must_exist 2.0, plain property 1.0, node 2.0, relationship 2.5,
plus 0.5 when a description is present. Callers override per atom id.

Usage: python3 import_compile.py <doc.json> [budget_tokens]
"""

from __future__ import annotations

import json
import sys
from typing import Any, Literal

import kantor

SCHEMA_URIS = {
    "https://neo4j.com/docs/ontology-graph-spec/1.1.0/schema.json",
    "https://neo4j.com/docs/ontology-graph-spec/1.0.0/schema.json",
}


def est_tokens(text: str) -> int:
    return max(1, round(len(text.split()) * 1.33))


def mapped_targets(doc: dict[str, Any]) -> set[str]:
    out: set[str] = set()
    ext = doc.get("extensions") or {}
    for mappings in (ext.get("data_source_mappings") or {}).values():
        for m in mappings:
            if m.get("type") == "NODE" and "node" in m:
                out.add(f"node:{m['node']}")
            if m.get("type") == "RELATIONSHIP" and "relationship" in m:
                out.add(f"rel:{m['relationship']}")
    return out


def to_atoms(
    doc: dict[str, Any], gains: dict[str, float] | None = None
) -> list[kantor.ContextAtom]:
    if doc.get("schema") not in SCHEMA_URIS:
        raise ValueError(f"unsupported schema URI: {doc.get('schema')!r}")
    gains = gains or {}
    untrusted = mapped_targets(doc)
    nodes = doc.get("nodes") or {}
    atoms: list[kantor.ContextAtom] = []

    def gain(atom_id: str, default: float) -> float:
        return gains.get(atom_id, default)

    def trust(atom_id: str) -> Literal["external_untrusted", "trusted"]:
        return "external_untrusted" if atom_id in untrusted else "trusted"

    for name, node in nodes.items():
        atom_id = f"node:{name}"
        deps = [
            f"node:{imp}"
            for imp in ((node.get("labels") or {}).get("implied") or [])
            if imp in nodes
        ]
        block = json.dumps({name: node}, sort_keys=True)
        atoms.append(
            kantor.ContextAtom(
                atom_id,
                est_tokens(block),
                gain(atom_id, 2.0 + (0.5 if node.get("description") else 0.0)),
                0,
                1.0,
                None,
                False,
                trust(atom_id),
                deps,
            )
        )
        for pname, prop in (node.get("properties") or {}).items():
            pid = f"prop:{name}.{pname}"
            default = 3.0 if prop.get("key") else 2.0 if prop.get("must_exist") else 1.0
            if prop.get("description"):
                default += 0.5
            atoms.append(
                kantor.ContextAtom(
                    pid,
                    est_tokens(f"{pname} {json.dumps(prop, sort_keys=True)}"),
                    gain(pid, default),
                    1,
                    1.0,
                    None,
                    False,
                    trust(atom_id),
                    [atom_id],
                )
            )
    for rname, rel in (doc.get("relationships") or {}).items():
        rid = f"rel:{rname}"
        frm, to = rel["from"]["node"], rel["to"]["node"]
        for endpoint in (frm, to):
            if endpoint not in nodes:
                raise ValueError(f"relationship {rname} references unknown node {endpoint}")
        atoms.append(
            kantor.ContextAtom(
                rid,
                est_tokens(json.dumps({rname: rel}, sort_keys=True)),
                gain(rid, 2.5 + (0.5 if rel.get("description") else 0.0)),
                1,
                1.0,
                None,
                False,
                trust(rid),
                [f"node:{frm}", f"node:{to}"],
            )
        )
        for pname, prop in (rel.get("properties") or {}).items():
            pid = f"prop:{rname}.{pname}"
            default = 2.0 if prop.get("must_exist") else 1.0
            atoms.append(
                kantor.ContextAtom(
                    pid,
                    est_tokens(f"{pname} {json.dumps(prop, sort_keys=True)}"),
                    gain(pid, default),
                    2,
                    1.0,
                    None,
                    False,
                    trust(rid),
                    [rid],
                )
            )
    return atoms


def main() -> None:
    doc = json.load(open(sys.argv[1]))
    budget = int(sys.argv[2]) if len(sys.argv) > 2 else None
    atoms = to_atoms(doc)
    compiler = kantor.ContextCompiler(0.02, 0.5, 2.0, None, 0.0)
    packet = compiler.compile(atoms, budget)
    print(f"{len(atoms)} atoms from {doc['id']}; budget={budget}")
    print(f"selected ({len(packet.selected_ids)}): {packet.selected_ids}")
    print(f"utility={packet.total_utility:.2f} raw_tokens={packet.raw_tokens}")
    for atom_id, reason in sorted(packet.dropped.items()):
        print(f"  dropped {atom_id}: {reason}")


if __name__ == "__main__":
    main()
