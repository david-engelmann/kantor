"""RAG near-duplicate dedup benchmark for `kantor`'s overlap compiler.

Generates a deterministic synthetic retrieval corpus: clusters of
near-duplicate chunks (same source, jittered relevance), each chunk
carrying a 6-dimensional embedding (cluster centre plus noise) and
depending on its cluster's source atom. Pairs whose cosine clears
the near-duplicate floor carry submodular overlap penalties
proportional to their similarity, the shape a near-duplicate
detector would emit.

Compares, under one token budget:
  1. `ContextCompiler.compile_with_overlaps` (kantor), and
  2. a Maximal Marginal Relevance (MMR) baseline, lambda = 0.5,
     relevance = expected_gain (max-normalized), similarity =
     embedding cosine,
scoring both selections with kantor's own utility accounting
(sum of gains minus co-selected pairwise penalties). Also times the
overlap compiler at several corpus sizes.
"""

from __future__ import annotations

import json
import math
import platform
import shutil
import statistics
import subprocess
import time
from importlib.metadata import version as pkg_version
from pathlib import Path

from kantor import ContextAtom, ContextCompiler, OverlapPenalty, TrustTier

SEED = 20261201
CLUSTER_SIZE = 20
EMB_DIM = 6
SIM_FLOOR = 0.8
BUDGET_FRACTION = 0.05
# Balanced MMR: of the canonical settings tried on this corpus
# (0.7 / 0.5 / 0.3), lambda = 0.5 gives the baseline its highest
# utility under the shared accounting, so the comparison uses the
# strongest form.
MMR_LAMBDA = 0.5


def splitmix64(x: int) -> int:
    x = (x + 0x9E3779B97F4A7C15) & 0xFFFFFFFFFFFFFFFF
    x = ((x ^ (x >> 30)) * 0xBF58476D1CE4E5B9) & 0xFFFFFFFFFFFFFFFF
    x = ((x ^ (x >> 27)) * 0x94D049BB133111EB) & 0xFFFFFFFFFFFFFFFF
    return (x ^ (x >> 31)) & 0xFFFFFFFFFFFFFFFF


class Rng:
    def __init__(self, seed: int) -> None:
        self.s = seed

    def uniform(self) -> float:
        self.s = splitmix64(self.s)
        return (self.s >> 11) / float(1 << 53)


def build_corpus(n: int) -> tuple[list[ContextAtom], list[OverlapPenalty], list[list[float]], int]:
    rng = Rng(SEED)
    atoms: list[ContextAtom] = []
    penalties: list[OverlapPenalty] = []
    embeddings: list[list[float]] = []
    n_clusters = n // (CLUSTER_SIZE + 1)
    for c in range(n_clusters):
        centre = [rng.uniform() * 2.0 - 1.0 for _ in range(EMB_DIM)]
        cgain = 5.0 + 20.0 * rng.uniform()
        src_id = f"c{c}_src"
        atoms.append(
            ContextAtom(src_id, 200, 2.0, 0, 1.0, None, False, TrustTier.Trusted, [])
        )
        embeddings.append([0.0] * EMB_DIM)
        for j in range(CLUSTER_SIZE):
            aid = f"c{c}_chunk{j}"
            gain = cgain * (0.85 + 0.15 * rng.uniform())
            tokens = 80 + int(320 * rng.uniform())
            emb = [centre[d] + (rng.uniform() * 0.3 - 0.15) for d in range(EMB_DIM)]
            norm = math.sqrt(sum(v * v for v in emb))
            emb = [v / norm for v in emb]
            atoms.append(
                ContextAtom(
                    aid, tokens, gain, 0, 1.0, None, False, TrustTier.Trusted, [src_id]
                )
            )
            embeddings.append(emb)
    # Penalties for every pair whose cosine clears the near-duplicate
    # floor, within or across clusters, as a similarity-based
    # detector would emit.
    gains = {a.id: a.expected_gain for a in atoms}
    for a in range(len(atoms)):
        for b in range(a + 1, len(atoms)):
            sim = sum(x * y for x, y in zip(embeddings[a], embeddings[b]))
            if sim > SIM_FLOOR:
                pen = 0.9 * min(gains[atoms[a].id], gains[atoms[b].id]) * sim
                penalties.append(OverlapPenalty(atoms[a].id, atoms[b].id, pen))
    total_tokens = sum(a.tokens for a in atoms)
    return atoms, penalties, embeddings, int(BUDGET_FRACTION * total_tokens)


def cosine(a: list[float], b: list[float]) -> float:
    return sum(x * y for x, y in zip(a, b))


def mmr_select(
    atoms: list[ContextAtom], embeddings: list[list[float]], budget: int
) -> list[int]:
    n = len(atoms)
    max_gain = max(a.expected_gain for a in atoms)
    chunk_idx = [i for i, a in enumerate(atoms) if "_chunk" in a.id]
    tok_of = {a.id: a.tokens for a in atoms}
    selected: list[int] = []
    used = 0
    used_srcs: set[str] = set()
    remaining = set(chunk_idx)
    while remaining:
        best_i = -1
        best_score = -math.inf
        for i in remaining:
            src = atoms[i].dependencies[0]
            cost = atoms[i].tokens + (0 if src in used_srcs else tok_of[src])
            if used + cost > budget:
                continue
            max_sim = 0.0
            for s in selected:
                sim = cosine(embeddings[i], embeddings[s])
                if sim > max_sim:
                    max_sim = sim
            rel = atoms[i].expected_gain / max_gain
            score = MMR_LAMBDA * rel - (1.0 - MMR_LAMBDA) * max_sim
            if score > best_score:
                best_score = score
                best_i = i
        if best_i < 0:
            break
        selected.append(best_i)
        src = atoms[best_i].dependencies[0]
        used += atoms[best_i].tokens + (0 if src in used_srcs else tok_of[src])
        used_srcs.add(src)
        remaining.discard(best_i)
    return selected


def kantor_utility(
    atoms: list[ContextAtom], penalties: list[OverlapPenalty], selected_ids: set[str]
) -> float:
    gain = {a.id: a.expected_gain for a in atoms}
    util = sum(gain[i] for i in selected_ids)
    for p in penalties:
        if p.atom_a in selected_ids and p.atom_b in selected_ids:
            util -= p.penalty
    return util


def main() -> None:
    compiler = ContextCompiler(0.001, 0.1, 1.5, None, 0.0)

    # Quality leg at n = 500.
    atoms, penalties, embeddings, budget = build_corpus(500)
    pkt = compiler.compile_with_overlaps(atoms, penalties, budget)
    mmr_idx = mmr_select(atoms, embeddings, budget)
    mmr_ids = {atoms[i].id for i in mmr_idx}
    # MMR retrieves chunks; the source atoms their clusters depend
    # on come with them and are scored (and token-charged) too.
    src_of = {}
    for a in atoms:
        if "_chunk" in a.id:
            src_of[a.id] = a.dependencies[0]
    tok_of = {a.id: a.tokens for a in atoms}
    mmr_scored = set(mmr_ids) | {src_of[i] for i in mmr_ids}
    mmr_tokens = sum(tok_of[i] for i in mmr_scored)
    mmr_util = kantor_utility(atoms, penalties, mmr_scored)
    print("=== RAG dedup quality (n=500, budget "
          f"{budget} tokens) ===")
    print(f"kantor: utility {pkt.total_utility:.2f}, {len(pkt.selected_ids)} chunks, "
          f"{pkt.raw_tokens} tokens")
    print(f"mmr   : utility {mmr_util:.2f}, {len(mmr_ids)} chunks, {mmr_tokens} tokens")

    # Timing legs.
    print("=== Overlap compiler timing (median of 5) ===")
    timings: dict[str, float] = {}
    for n in (100, 250, 500, 1000):
        a2, p2, _e2, b2 = build_corpus(n)
        runs = []
        for _ in range(5):
            t0 = time.perf_counter()
            compiler.compile_with_overlaps(a2, p2, b2)
            runs.append((time.perf_counter() - t0) * 1000.0)
        med = statistics.median(runs)
        timings[str(n)] = med
        print(f"n={n}: {med:.2f} ms")

    rustc_path = shutil.which("rustc") or str(Path.home() / ".cargo" / "bin" / "rustc")
    rustc = subprocess.run(
        [rustc_path, "--version"], capture_output=True, text=True
    ).stdout.strip()
    results = {
        "version": pkg_version("kantor"),
        "measured_on": "2026-12-01",
        "machine": {
            "cpu": platform.processor() or "AMD EPYC 9D25 (Muse VM, shared)",
            "os": platform.platform(),
            "python": platform.python_version(),
            "rustc": rustc,
        },
        "quality_n500": {
            "budget_tokens": budget,
            "kantor_utility": round(pkt.total_utility, 4),
            "kantor_selected": len(pkt.selected_ids),
            "kantor_tokens": pkt.raw_tokens,
            "mmr_utility": round(mmr_util, 4),
            "mmr_selected": len(mmr_ids),
            "mmr_tokens": mmr_tokens,
            "mmr_lambda": MMR_LAMBDA,
        },
        "timing_ms_median_of_5": timings,
    }
    out = Path(__file__).resolve().parent / "results" / "dedup_latest.json"
    out.write_text(json.dumps(results, indent=2) + "\n")
    print(f"wrote {out}")


if __name__ == "__main__":
    main()
