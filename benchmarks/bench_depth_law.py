"""Reproducible 3-hop knowledge-graph context compilation benchmark for `kantor`.

Generates 50 deterministic 3-hop graph retrieval workloads containing:
  - Cached `system` and `schema` prefixes (`cache_discount = 0.10`),
  - 1-hop, 2-hop, and 3-hop knowledge-graph nodes with branching fan-out (`b = 3.2`)
    and parent->child structural dependencies,
  - Untrusted external web distractors with inflated raw relevance scores (`ExternalUntrusted`,
    `untrusted_surcharge = 1.6`).

Compares `kantor` against:
  1. Naive Top-K (by raw `expected_gain` up to 4,000 raw tokens, ignoring depth fan-out,
     cache discounts, and untrusted surcharges), and
  2. Full 3-Hop Dump (admitting every candidate atom).
"""

from __future__ import annotations

import math
import time
from kantor import ContextAtom, ContextCompiler, TrustTier


def splitmix64(x: int) -> int:
    x = (x + 0x9E3779B97F4A7C15) & 0xFFFFFFFFFFFFFFFF
    x = ((x ^ (x >> 30)) * 0xBF58476D1CE4E5B9) & 0xFFFFFFFFFFFFFFFF
    x = ((x ^ (x >> 27)) * 0x94D049BB133111EB) & 0xFFFFFFFFFFFFFFFF
    return (x ^ (x >> 31)) & 0xFFFFFFFFFFFFFFFF


def uniform(seed: int) -> float:
    return (splitmix64(seed) >> 11) / float(1 << 53)


def build_workload(query_idx: int) -> list[ContextAtom]:
    base = query_idx * 10_000
    atoms: list[ContextAtom] = [
        ContextAtom(
            "sys_core",
            tokens=600,
            expected_gain=4.5,
            hop_depth=0,
            branching_factor=1.0,
            cache_prefix_group="system",
            is_cached_prefix=True,
            trust_tier=TrustTier.Trusted,
        ),
        ContextAtom(
            "kg_schema",
            tokens=500,
            expected_gain=3.8,
            hop_depth=0,
            branching_factor=1.0,
            cache_prefix_group="schema",
            is_cached_prefix=True,
            trust_tier=TrustTier.Trusted,
            dependencies=["sys_core"],
        ),
    ]

    # 4 hop-1 entities, 12 hop-2 relations, 24 hop-3 leaves (branching_factor = 3.2)
    bf = 3.2
    for h1 in range(4):
        s1 = base + 100 + h1
        t1 = 140 + int(80 * uniform(s1))
        g1 = 6.0 + 8.0 * uniform(s1 + 50)
        h1_id = f"hop1_{h1}"
        atoms.append(
            ContextAtom(
                h1_id,
                tokens=t1,
                expected_gain=g1,
                hop_depth=1,
                branching_factor=bf,
                trust_tier=TrustTier.Internal,
                dependencies=["kg_schema"],
            )
        )
        for sub in range(3):
            h2 = h1 * 3 + sub
            s2 = base + 500 + h2
            t2 = 160 + int(100 * uniform(s2))
            # Nominal gain looks moderately high before dividing by bf^2 = 10.24
            g2 = 8.0 + 18.0 * uniform(s2 + 50)
            h2_id = f"hop2_{h2}"
            atoms.append(
                ContextAtom(
                    h2_id,
                    tokens=t2,
                    expected_gain=g2,
                    hop_depth=2,
                    branching_factor=bf,
                    trust_tier=TrustTier.Internal,
                    dependencies=[h1_id],
                )
            )
            for leaf in range(2):
                h3 = h2 * 2 + leaf
                s3 = base + 2_000 + h3
                t3 = 180 + int(120 * uniform(s3))
                # Only ~15% of 3-hop leaves are genuinely high-signal; rest are dilute fan-out
                if uniform(s3 + 99) < 0.15:
                    g3 = 95.0 + 40.0 * uniform(s3 + 50)
                else:
                    g3 = 9.0 + 12.0 * uniform(s3 + 50)
                atoms.append(
                    ContextAtom(
                        f"hop3_{h3}",
                        tokens=t3,
                        expected_gain=g3,
                        hop_depth=3,
                        branching_factor=bf,
                        trust_tier=TrustTier.Internal,
                        dependencies=[h2_id],
                    )
                )

    # 12 untrusted external distractors: high raw embedding similarity, 2-hop noisy provenance
    for u in range(12):
        su = base + 6_000 + u
        tu = 220 + int(120 * uniform(su))
        gu = 12.0 + 10.0 * uniform(su + 50)
        atoms.append(
            ContextAtom(
                f"untrusted_{u}",
                tokens=tu,
                expected_gain=gu,
                hop_depth=2,
                branching_factor=bf,
                trust_tier=TrustTier.ExternalUntrusted,
            )
        )

    return atoms


def evaluate_selection(
    atoms: list[ContextAtom],
    selected_ids: list[str],
    cache_discount: float,
    untrusted_surcharge: float,
    rot_threshold: int,
    rot_rate: float,
) -> tuple[int, float, float, int, int]:
    """Evaluate realized ground-truth utility (respecting dependency validity & context rot)."""
    by_id = {a.id: a for a in atoms}
    selected_set = set(selected_ids)

    cum_raw = 0
    cum_eff = 0.0
    realized_util = 0.0
    untrusted_admitted = 0
    total_untrusted = sum(1 for a in atoms if a.trust_tier == TrustTier.ExternalUntrusted)

    for aid in selected_ids:
        a = by_id[aid]
        m_rot = (
            1.0
            if cum_raw <= rot_threshold
            else math.exp(-rot_rate * ((cum_raw - rot_threshold) / rot_threshold))
        )
        eff = (
            a.tokens
            * (cache_discount if a.is_cached_prefix else 1.0)
            * (untrusted_surcharge if a.trust_tier == TrustTier.ExternalUntrusted else 1.0)
        )
        # An atom only yields its depth-adjusted utility if all of its ancestors are also present!
        deps_satisfied = all(d in selected_set for d in a.dependencies)
        if deps_satisfied:
            adj = a.expected_gain / (a.branching_factor ** a.hop_depth)
            realized_util += adj * m_rot
        if a.trust_tier == TrustTier.ExternalUntrusted:
            untrusted_admitted += 1

        cum_raw += a.tokens
        cum_eff += eff

    untrusted_rejected = total_untrusted - untrusted_admitted
    return cum_raw, cum_eff, realized_util, untrusted_rejected, total_untrusted


def main() -> None:
    t_wall0 = time.perf_counter()
    cache_discount = 0.10
    untrusted_surcharge = 1.60
    rot_threshold = 3_600
    rot_rate = 1.20
    budget = 4_000

    t_lib = time.perf_counter()
    compiler = ContextCompiler(
        shadow_price=0.0085,
        cache_discount=cache_discount,
        untrusted_surcharge=untrusted_surcharge,
        rot_threshold=rot_threshold,
        rot_rate=rot_rate,
    )
    lib_s = time.perf_counter() - t_lib

    n_workloads = 50
    workloads = [build_workload(q) for q in range(n_workloads)]
    totals = {
        "kantor": [0.0, 0.0, 0.0, 0, 0],
        "naive_topk": [0.0, 0.0, 0.0, 0, 0],
        "full_3hop": [0.0, 0.0, 0.0, 0, 0],
    }

    t_lib = time.perf_counter()
    compiled_packets = compiler.compile_batch(workloads, budget_tokens=budget)
    lib_s += time.perf_counter() - t_lib

    for atoms, pkt in zip(workloads, compiled_packets):
        r, e, u, rej, tot_u = evaluate_selection(
            atoms, pkt.selected_ids, cache_discount, untrusted_surcharge, rot_threshold, rot_rate
        )
        totals["kantor"][0] += r
        totals["kantor"][1] += e
        totals["kantor"][2] += u
        totals["kantor"][3] += rej
        totals["kantor"][4] += tot_u

        # 2. Naive Top-K by raw expected_gain / tokens up to 4,000 raw tokens
        ranked = sorted(atoms, key=lambda a: a.expected_gain / a.tokens, reverse=True)
        topk_ids: list[str] = []
        used = 0
        for a in ranked:
            if used + a.tokens <= budget:
                topk_ids.append(a.id)
                used += a.tokens
        r, e, u, rej, tot_u = evaluate_selection(
            atoms, topk_ids, cache_discount, untrusted_surcharge, rot_threshold, rot_rate
        )
        totals["naive_topk"][0] += r
        totals["naive_topk"][1] += e
        totals["naive_topk"][2] += u
        totals["naive_topk"][3] += rej
        totals["naive_topk"][4] += tot_u

        # 3. Full 3-hop dump (all atoms in input order)
        dump_ids = [a.id for a in atoms]
        r, e, u, rej, tot_u = evaluate_selection(
            atoms, dump_ids, cache_discount, untrusted_surcharge, rot_threshold, rot_rate
        )
        totals["full_3hop"][0] += r
        totals["full_3hop"][1] += e
        totals["full_3hop"][2] += u
        totals["full_3hop"][3] += rej
        totals["full_3hop"][4] += tot_u

    elapsed_ms = lib_s * 1000.0
    wall_ms = (time.perf_counter() - t_wall0) * 1000.0

    print("kantor 3-Hop Knowledge-Graph Compilation Benchmark (50 workloads, budget = 4,000 tokens)")
    print(f"Runtime: {elapsed_ms:.2f} ms")
    print(f"Wall time: {wall_ms:.2f} ms (incl. baselines & data generation)")
    print("-" * 88)
    print(
        f"{'Compiler':<22} {'Avg Raw Tok':>13} {'Avg Eff Cost':>14} {'Retained Util':>15} {'Untrusted Rej':>18}"
    )
    print("-" * 88)
    for label, key in [
        ("kantor (Lagrangian)", "kantor"),
        ("Naive Top-K (<=4k)", "naive_topk"),
        ("Full 3-Hop Dump", "full_3hop"),
    ]:
        raw_avg = totals[key][0] / n_workloads
        eff_avg = totals[key][1] / n_workloads
        util_avg = totals[key][2] / n_workloads
        rej_pct = 100.0 * totals[key][3] / totals[key][4]
        print(
            f"{label:<22} "
            f"{raw_avg:>13.1f} "
            f"{eff_avg:>14.1f} "
            f"{util_avg:>15.3f} "
            f"{rej_pct:>17.1f}%"
        )
    print("-" * 88)


if __name__ == "__main__":
    main()
