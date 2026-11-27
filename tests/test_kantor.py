from __future__ import annotations

import math
import pytest

import kantor
from kantor import ContextAtom, ContextCompiler, DropReason, TrustTier


def test_prefix_stable_ordering_and_dependency_closure() -> None:
    compiler = ContextCompiler(shadow_price=0.01, cache_discount=0.1, untrusted_surcharge=1.5)

    atoms = [
        # Uncached multi-hop leaf that depends on uncached hop-1 + cached schema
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
        # Low-gain prerequisite pulled in by high-gain child closure!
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
        # Untrusted distractor below shadow price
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

    # 1. All selected cached prefixes strictly precede all selected uncached atoms.
    cached_flags = [id_map[aid].is_cached_prefix for aid in pkt.selected_ids]
    seen_uncached = False
    for is_cached in cached_flags:
        if not is_cached:
            seen_uncached = True
        else:
            assert not seen_uncached, f"Cached atom appeared after uncached: {pkt.selected_ids}"

    # 2. Dependency closure + topological order invariant.
    pos = {aid: i for i, aid in enumerate(pkt.selected_ids)}
    for aid in pkt.selected_ids:
        atom = id_map[aid]
        for dep in atom.dependencies:
            assert dep in pos, f"Missing dependency {dep} for selected atom {aid}"
            dep_atom = id_map[dep]
            if not atom.is_cached_prefix or dep_atom.cache_prefix_group == atom.cache_prefix_group:
                assert pos[dep] < pos[aid], f"Dependency {dep} appeared after {aid}"

    # 3. Untrusted low-density distractor was dropped.
    assert "web_spam" in pkt.dropped
    assert pkt.dropped["web_spam"] == DropReason.BelowShadowPrice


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
        # Unrotted density = 5.0 / 200 = 0.025 >= 0.02, but at T=400 (>300), m_rot = exp(-2 * 100/300) = 0.5134 => 0.0128 < 0.02
        ContextAtom("c3", tokens=200, expected_gain=5.0),
    ]

    pkt_rot = compiler.compile(atoms)
    assert pkt_rot.selected_ids == ["c1", "c2"]
    assert pkt_rot.dropped["c3"] == DropReason.ContextRot

    # Hard budget cap strictly respected via Lagrangian binary search
    pkt_budget = compiler.compile(atoms, budget_tokens=250)
    assert pkt_budget.raw_tokens <= 250
    assert pkt_budget.selected_ids == ["c1"]
    assert pkt_budget.implied_lambda > compiler.shadow_price
    assert pkt_budget.dropped["c2"] == DropReason.BudgetExceeded


def test_write_amortization_d_zero_and_positive() -> None:
    compiler = ContextCompiler(shadow_price=0.04)

    # d = 0: PV = R * g_read = 5 * 1.0 = 5.0 vs cost 0.04 * 100 = 4.0 => approved
    d0 = compiler.should_write(write_tokens=100, expected_reads=5, gain_per_read=1.0, decay_rate=0.0)
    assert d0.approved is True
    assert bool(d0) is True
    assert math.isclose(d0.pv_reads, 5.0, rel_tol=0.0, abs_tol=1e-12)
    assert math.isclose(d0.write_cost, 4.0, rel_tol=0.0, abs_tol=1e-12)

    # d = 0.25: PV = 1.0 * (1 - 0.75^5) / 0.25 = 4 * (1 - 0.2373046875) = 3.05078125 < 4.0 => rejected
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
    # TrustTier and DropReason must be hashable (usable in sets and dict keys)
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

    # Full decay d = 1.0 saturates PV at a single read g_read
    w = compiler.should_write(write_tokens=50, expected_reads=10.0, gain_per_read=2.0, decay_rate=1.0)
    assert math.isclose(w.pv_reads, 2.0, rel_tol=0.0, abs_tol=1e-12)


def test_public_exports() -> None:
    assert set(kantor.__all__) == {
        "CompiledPacket",
        "ContextAtom",
        "ContextCompiler",
        "DropReason",
        "TrustTier",
        "WriteDecision",
    }
