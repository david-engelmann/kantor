from __future__ import annotations

import math
import pickle
import pytest

import kantor
from kantor import (
    CompactionPlan,
    ContextAtom,
    ContextCompiler,
    DropReason,
    MemoryEntry,
    TrustTier,
)


def test_prefix_stable_ordering_and_dependency_closure() -> None:
    compiler = ContextCompiler(shadow_price=0.01, cache_discount=0.1, untrusted_surcharge=1.5)

    atoms = [
        ContextAtom(
            "hop2_fact",
            tokens=120,
            expected_gain=18.0,
            hop_depth=2,
            branching_factor=2.0,
            is_cached_prefix=False,
            trust_tier=TrustTier.Internal,
            dependencies=["hop1_entity", "schema_v1"],
        ),
        ContextAtom(
            "hop1_entity",
            tokens=80,
            expected_gain=0.2,
            hop_depth=1,
            branching_factor=2.0,
            is_cached_prefix=False,
            trust_tier=TrustTier.Internal,
            dependencies=["sys_prompt"],
        ),
        ContextAtom(
            "tool_defs",
            tokens=300,
            expected_gain=2.0,
            cache_prefix_group="tools",
            is_cached_prefix=True,
            trust_tier=TrustTier.Trusted,
        ),
        ContextAtom(
            "schema_v1",
            tokens=250,
            expected_gain=1.5,
            cache_prefix_group="system",
            is_cached_prefix=True,
            trust_tier=TrustTier.Trusted,
            dependencies=["sys_prompt"],
        ),
        ContextAtom(
            "sys_prompt",
            tokens=400,
            expected_gain=3.0,
            cache_prefix_group="system",
            is_cached_prefix=True,
            trust_tier=TrustTier.Trusted,
        ),
        ContextAtom(
            "web_spam",
            tokens=200,
            expected_gain=1.5,
            hop_depth=2,
            branching_factor=3.0,
            is_cached_prefix=False,
            trust_tier=TrustTier.ExternalUntrusted,
        ),
    ]

    pkt = compiler.compile(atoms)
    id_map = {a.id: a for a in atoms}

    cached_flags = [id_map[aid].is_cached_prefix for aid in pkt.selected_ids]
    seen_uncached = False
    for is_cached in cached_flags:
        if not is_cached:
            seen_uncached = True
        else:
            assert not seen_uncached, f"Cached atom appeared after uncached: {pkt.selected_ids}"

    pos = {aid: i for i, aid in enumerate(pkt.selected_ids)}
    for aid in pkt.selected_ids:
        atom = id_map[aid]
        for dep in atom.dependencies:
            assert dep in pos, f"Missing dependency {dep} for selected atom {aid}"
            dep_atom = id_map[dep]
            if not atom.is_cached_prefix or dep_atom.cache_prefix_group == atom.cache_prefix_group:
                assert pos[dep] < pos[aid], f"Dependency {dep} appeared after {aid}"

    assert "web_spam" in pkt.dropped
    assert pkt.dropped["web_spam"] == DropReason.BelowShadowPrice


def test_picard_min_cut_shared_root_synergy_and_batch_compile() -> None:
    compiler = ContextCompiler(shadow_price=0.02, cache_discount=0.1, untrusted_surcharge=1.5)
    atoms = [ContextAtom("shared_schema", tokens=600, expected_gain=0.0)]
    for k in range(5):
        atoms.append(
            ContextAtom(
                f"leaf_{k}",
                tokens=20,
                expected_gain=4.0,
                dependencies=["shared_schema"],
            )
        )

    pkt = compiler.compile(atoms)
    assert len(pkt.selected_ids) == 6
    assert pkt.selected_ids[0] == "shared_schema"
    assert pkt.raw_tokens == 700
    assert math.isclose(pkt.total_utility, 20.0, abs_tol=1e-9)

    batch = compiler.compile_batch([atoms, atoms[:2]], budget_tokens=800)
    assert len(batch) == 2
    assert batch[0].raw_tokens == 700
    # With only 1 leaf (4.0 / 620 < 0.02), closure is unprofitable and empty!
    assert batch[1].raw_tokens == 0


def test_memory_compaction_and_pickle_roundtrip() -> None:
    compiler = ContextCompiler(shadow_price=0.03)
    entries = [
        MemoryEntry("high_pv", tokens=100, expected_reads=10.0, gain_per_read=1.0, decay_rate=0.0),
        MemoryEntry("med_pv", tokens=100, expected_reads=5.0, gain_per_read=1.0, decay_rate=0.0),
        MemoryEntry("low_pv", tokens=100, expected_reads=1.0, gain_per_read=1.0, decay_rate=0.0),
    ]
    plan: CompactionPlan = compiler.compact_memory(entries, capacity_tokens=150)
    assert plan.retained_ids == ["high_pv"]
    assert plan.evicted_ids == ["med_pv", "low_pv"]
    assert plan.used_tokens == 100
    assert plan.implied_lambda >= 0.05

    restored = pickle.loads(pickle.dumps(compiler))
    assert restored.shadow_price == compiler.shadow_price
    with pytest.raises(ValueError):
        ContextCompiler.from_bytes(b"bad")


def test_budget_cap_and_context_rot_cutoff() -> None:
    compiler = ContextCompiler(
        shadow_price=0.02,
        cache_discount=0.1,
        untrusted_surcharge=1.5,
        rot_threshold=300,
        rot_rate=2.0,
    )
    atoms = [
        ContextAtom("c1", tokens=200, expected_gain=14.0),
        ContextAtom("c2", tokens=200, expected_gain=10.0),
        ContextAtom("c3", tokens=200, expected_gain=5.0),
    ]

    pkt_rot = compiler.compile(atoms)
    assert pkt_rot.selected_ids == ["c1", "c2"]
    assert pkt_rot.dropped["c3"] == DropReason.ContextRot

    pkt_budget = compiler.compile(atoms, budget_tokens=250)
    assert pkt_budget.raw_tokens <= 250
    assert pkt_budget.selected_ids == ["c1"]
    assert pkt_budget.implied_lambda > compiler.shadow_price
    assert pkt_budget.dropped["c2"] == DropReason.BudgetExceeded


def test_write_amortization_d_zero_and_positive() -> None:
    compiler = ContextCompiler(shadow_price=0.04)

    d0 = compiler.should_write(write_tokens=100, expected_reads=5, gain_per_read=1.0, decay_rate=0.0)
    assert d0.approved is True
    assert bool(d0) is True
    assert math.isclose(d0.pv_reads, 5.0, rel_tol=0.0, abs_tol=1e-12)
    assert math.isclose(d0.write_cost, 4.0, rel_tol=0.0, abs_tol=1e-12)

    d_pos = compiler.should_write(
        write_tokens=100, expected_reads=5, gain_per_read=1.0, decay_rate=0.25
    )
    assert d_pos.approved is False
    assert math.isclose(d_pos.pv_reads, 4.0 * (1.0 - 0.75**5), rel_tol=0.0, abs_tol=1e-12)


def test_missing_cyclic_and_invalid_inputs_raise_value_error() -> None:
    compiler = ContextCompiler(shadow_price=0.01)

    with pytest.raises(ValueError):
        compiler.compile([ContextAtom("a", tokens=50, expected_gain=2.0, dependencies=["missing"])])

    with pytest.raises(ValueError):
        compiler.compile(
            [
                ContextAtom("a", tokens=50, expected_gain=2.0, dependencies=["b"]),
                ContextAtom("b", tokens=50, expected_gain=2.0, dependencies=["c"]),
                ContextAtom("c", tokens=50, expected_gain=2.0, dependencies=["a"]),
            ]
        )

    with pytest.raises(ValueError):
        ContextAtom("", tokens=10, expected_gain=1.0)
    with pytest.raises(ValueError):
        ContextAtom("a", tokens=0, expected_gain=1.0)
    with pytest.raises(ValueError):
        ContextAtom("a", tokens=10, expected_gain=-0.1)
    with pytest.raises(ValueError):
        ContextAtom("a", tokens=10, expected_gain=float("nan"))
    with pytest.raises(ValueError):
        ContextAtom("a", tokens=10, expected_gain=1.0, branching_factor=0.0)
    with pytest.raises(ValueError):
        ContextCompiler(shadow_price=0.0)
    with pytest.raises(ValueError):
        ContextCompiler(shadow_price=0.01, cache_discount=1.5)
    with pytest.raises(ValueError):
        ContextCompiler(shadow_price=0.01, untrusted_surcharge=0.8)
    with pytest.raises(ValueError):
        compiler.should_write(write_tokens=10, expected_reads=3, gain_per_read=1.0, decay_rate=1.2)


def test_enum_hashing_string_tiers_and_empty_compile() -> None:
    tier_set = {TrustTier.Trusted, TrustTier.Internal, TrustTier.ExternalUntrusted}
    reason_set = {DropReason.BelowShadowPrice, DropReason.ContextRot, DropReason.BudgetExceeded}
    assert len(tier_set) == 3
    assert len(reason_set) == 3

    compiler = ContextCompiler(shadow_price=0.01)
    empty_pkt = compiler.compile([])
    assert empty_pkt.selected_ids == [] and empty_pkt.raw_tokens == 0

    a_enum = ContextAtom("x", tokens=100, expected_gain=5.0, trust_tier=TrustTier.ExternalUntrusted)
    a_str = ContextAtom("x", tokens=100, expected_gain=5.0, trust_tier="external_untrusted")
    assert a_enum.trust_tier == a_str.trust_tier == TrustTier.ExternalUntrusted

    w = compiler.should_write(write_tokens=50, expected_reads=10.0, gain_per_read=2.0, decay_rate=1.0)
    assert math.isclose(w.pv_reads, 2.0, rel_tol=0.0, abs_tol=1e-12)


def test_submodular_overlap_discounting_drops_near_duplicate_chunk() -> None:
    compiler = ContextCompiler(shadow_price=0.02)
    atoms = [
        ContextAtom("chunk_a", tokens=100, expected_gain=6.0),
        ContextAtom("chunk_a_dup", tokens=100, expected_gain=5.8),
        ContextAtom("chunk_b_diverse", tokens=100, expected_gain=4.5),
    ]
    overlaps = [kantor.OverlapPenalty("chunk_a", "chunk_a_dup", penalty=4.8)]
    pkt = compiler.compile_with_overlaps(atoms, overlaps, budget_tokens=200)
    assert set(pkt.selected_ids) == {"chunk_a", "chunk_b_diverse"}
    # Since 0.4.0 the duplicate is Redundant, not BelowShadowPrice:
    # unpenalized, its density (0.058) clears the shadow price.
    assert pkt.dropped["chunk_a_dup"] == DropReason.Redundant
    assert math.isclose(pkt.total_utility, 10.5, abs_tol=1e-9)


def test_redundant_drop_reason_python() -> None:
    compiler = ContextCompiler(shadow_price=0.05)
    atoms = [
        ContextAtom("a", tokens=100, expected_gain=10.0),
        ContextAtom("b", tokens=100, expected_gain=9.9),
        ContextAtom("c", tokens=100, expected_gain=1.0),
    ]
    overlaps = [kantor.OverlapPenalty("a", "b", penalty=9.5)]
    pkt = compiler.compile_with_overlaps(atoms, overlaps)
    assert pkt.selected_ids == ["a"]
    assert pkt.dropped["b"] == DropReason.Redundant
    assert int(pkt.dropped["b"]) == 3
    assert pkt.dropped["c"] == DropReason.BelowShadowPrice


def test_public_exports() -> None:
    assert set(kantor.__all__) == {
        "CompactionPlan",
        "CompiledPacket",
        "ContextAtom",
        "ContextCompiler",
        "DropReason",
        "MemoryEntry",
        "OverlapPenalty",
        "TrustTier",
        "WriteDecision",
    }


def test_exact_selection_spot_python() -> None:
    c = kantor.ContextCompiler(0.01, 0.5, 2.0, None, 0.0)
    atoms = [
        kantor.ContextAtom("a", 100, 5.0, 0, 2.0, None, False, "trusted", []),
        kantor.ContextAtom("b", 50, 1.0, 0, 2.0, None, False, "trusted", ["a"]),
        kantor.ContextAtom("c", 10, 0.05, 0, 2.0, None, False, "trusted", []),
    ]
    p = c.compile(atoms, None)
    # Net objective: a+b = 6 - 1.5 = 4.5 beats a alone (4) and a+b+c (4.45).
    assert p.selected_ids == ["a", "b"]
    assert math.isclose(p.total_utility, 6.0)
    assert p.raw_tokens == 150
    assert p.dropped["c"] == kantor.DropReason.BelowShadowPrice


def test_should_write_closed_form_python() -> None:
    c = kantor.ContextCompiler(0.02, 0.5, 2.0, None, 0.0)
    d = c.should_write(100, 10.0, 3.0, 0.1)
    want = 3.0 * (1.0 - 0.9**10) / 0.1
    assert math.isclose(d.pv_reads, want, rel_tol=1e-9)
    assert math.isclose(d.write_cost, 2.0)
    assert d.approved == (d.net_value > 0)


def test_budget_identity_python() -> None:
    c = kantor.ContextCompiler(0.01, 0.5, 2.0, None, 0.0)
    atoms = [
        kantor.ContextAtom(f"a{i}", 40, 2.0 - 0.2 * i, 0, 2.0, None, False, "trusted", [])
        for i in range(6)
    ]
    prev = -1.0
    for budget in (0, 50, 120, 240):
        p = c.compile(atoms, budget)
        assert p.raw_tokens <= budget
        assert p.total_utility >= prev - 1e-9
        prev = p.total_utility

def test_version_and_repr() -> None:
    import kantor
    assert kantor.__version__ == "0.4.3"
    assert "ContextCompiler(" in repr(kantor.ContextCompiler(0.01))
