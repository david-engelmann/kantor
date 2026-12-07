"""Near-duplicate retrieval chunks and long-term memory compaction in `kantor`."""

from __future__ import annotations

from kantor import ContextAtom, ContextCompiler, MemoryEntry, OverlapPenalty, TrustTier


def chunk(chunk_id: str, tokens: int, gain: float) -> ContextAtom:
    return ContextAtom(
        chunk_id,
        tokens=tokens,
        expected_gain=gain,
        hop_depth=0,
        branching_factor=1.0,
        cache_prefix_group=None,
        is_cached_prefix=False,
        trust_tier=TrustTier.Internal,
        dependencies=[],
    )


def main() -> None:
    compiler = ContextCompiler(shadow_price=0.01, cache_discount=0.1, untrusted_surcharge=1.5)

    atoms = [
        chunk("refund_policy_v1", 300, 6.0),
        chunk("refund_policy_v2", 320, 5.5),
        chunk("shipping_faq", 200, 3.0),
    ]

    plain = compiler.compile_with_overlaps(atoms, [])
    print(f"no overlap penalty:   selected={plain.selected_ids} utility={plain.total_utility:.2f}")

    overlap = OverlapPenalty("refund_policy_v1", "refund_policy_v2", 5.0)
    deduped = compiler.compile_with_overlaps(atoms, [overlap])
    print(
        f"with overlap penalty: selected={deduped.selected_ids} "
        f"utility={deduped.total_utility:.2f} dropped={deduped.dropped}"
    )

    entries = [
        MemoryEntry("user_prefers_metric", 40, 30.0, 0.05, 0.02),
        MemoryEntry("old_ticket_thread", 900, 2.0, 0.5, 0.3),
        MemoryEntry("api_key_rotation_steps", 250, 12.0, 0.4, 0.05),
        MemoryEntry("one_off_debug_log", 600, 1.0, 0.2, 0.5),
    ]
    plan = compiler.compact_memory(entries, capacity_tokens=250)
    print(
        f"memory: retained={plan.retained_ids} evicted={plan.evicted_ids} "
        f"used_tokens={plan.used_tokens} net_value={plan.total_net_value:.3f} "
        f"implied_lambda={plan.implied_lambda:.4f}"
    )


if __name__ == "__main__":
    main()
