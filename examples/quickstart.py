"""30-second quickstart for `kantor`."""

from __future__ import annotations

from kantor import ContextAtom, ContextCompiler, TrustTier


def main() -> None:
    compiler = ContextCompiler(
        shadow_price=0.01,
        cache_discount=0.10,
        untrusted_surcharge=1.50,
        rot_threshold=3_000,
        rot_rate=1.20,
    )

    atoms = [
        ContextAtom(
            "sys_core",
            tokens=500,
            expected_gain=4.0,
            cache_prefix_group="system",
            is_cached_prefix=True,
            trust_tier=TrustTier.Trusted,
        ),
        ContextAtom(
            "entity_hop1",
            tokens=150,
            expected_gain=9.0,
            hop_depth=1,
            branching_factor=2.5,
            trust_tier=TrustTier.Internal,
            dependencies=["sys_core"],
        ),
        ContextAtom(
            "web_spam",
            tokens=250,
            expected_gain=2.0,
            hop_depth=2,
            branching_factor=3.0,
            trust_tier=TrustTier.ExternalUntrusted,
        ),
    ]

    pkt = compiler.compile(atoms, budget_tokens=2_000)
    print(f"Selected : {pkt.selected_ids}")
    print(f"Dropped  : {pkt.dropped}")
    print(f"Raw={pkt.raw_tokens} Eff={pkt.effective_tokens:.1f} Saved={pkt.cache_savings_tokens:.1f}")

    w = compiler.should_write(write_tokens=120, expected_reads=6, gain_per_read=0.8, decay_rate=0.15)
    print(f"Memory write approved={w.approved} (PV={w.pv_reads:.3f} vs cost={w.write_cost:.3f})")


if __name__ == "__main__":
    main()
