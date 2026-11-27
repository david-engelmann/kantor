use kantor::{ContextAtom, ContextCompiler, TrustTier};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let compiler = ContextCompiler::new(0.01, 0.1, 1.5, Some(3_000), 1.2)?;

    let atoms = vec![
        ContextAtom::new(
            "sys_core",
            500,
            4.0,
            0,
            1.0,
            Some("system".into()),
            true,
            TrustTier::Trusted,
            vec![],
        )?,
        ContextAtom::new(
            "entity_hop1",
            150,
            9.0,
            1,
            2.5,
            None,
            false,
            TrustTier::Internal,
            vec!["sys_core".into()],
        )?,
        ContextAtom::new(
            "web_spam",
            250,
            2.0,
            2,
            3.0,
            None,
            false,
            TrustTier::ExternalUntrusted,
            vec![],
        )?,
    ];

    let packet = compiler.compile(&atoms, Some(2_000))?;
    println!(
        "Selected: {:?} | Dropped: {:?} | Raw={} | Eff={:.1} | CacheSaved={:.1}",
        packet.selected_ids,
        packet.dropped,
        packet.raw_tokens,
        packet.effective_tokens,
        packet.cache_savings_tokens
    );

    let write_dec = compiler.should_write(120, 6.0, 0.8, 0.15)?;
    println!(
        "Write approved={} PV={:.3} cost={:.3} net={:+.3}",
        write_dec.approved, write_dec.pv_reads, write_dec.write_cost, write_dec.net_value
    );
    Ok(())
}
