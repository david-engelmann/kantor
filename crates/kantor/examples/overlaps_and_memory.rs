//! Near-duplicate retrieval chunks and long-term memory compaction.
//!
//! Two retrieved chunks say nearly the same thing. Without an overlap
//! penalty the compiler packs both; with one, it keeps the better chunk and
//! reports the other as `DropReason::Redundant`. Then `compact_memory`
//! keeps the memory entries whose discounted read value per token beats the
//! shadow price, within a token capacity.
//!
//! Run with `cargo run -p kantor --example overlaps_and_memory`.

use kantor::{ContextAtom, ContextCompiler, MemoryEntry, OverlapPenalty, TrustTier};

fn chunk(id: &str, tokens: usize, gain: f64) -> Result<ContextAtom, kantor::KantorError> {
    ContextAtom::new(
        id,
        tokens,
        gain,
        0,
        1.0,
        None,
        false,
        TrustTier::Internal,
        vec![],
    )
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let compiler = ContextCompiler::new(0.01, 0.1, 1.5, None, 0.0)?;

    let atoms = vec![
        chunk("refund_policy_v1", 300, 6.0)?,
        chunk("refund_policy_v2", 320, 5.5)?,
        chunk("shipping_faq", 200, 3.0)?,
    ];

    let plain = compiler.compile_with_overlaps(&atoms, &[], None)?;
    println!(
        "no overlap penalty:   selected={:?} utility={:.2}",
        plain.selected_ids, plain.total_utility
    );

    let overlap = OverlapPenalty::new("refund_policy_v1", "refund_policy_v2", 5.0)?;
    let deduped = compiler.compile_with_overlaps(&atoms, &[overlap], None)?;
    println!(
        "with overlap penalty: selected={:?} utility={:.2} dropped={:?}",
        deduped.selected_ids, deduped.total_utility, deduped.dropped
    );

    let entries = vec![
        MemoryEntry::new("user_prefers_metric", 40, 30.0, 0.05, 0.02)?,
        MemoryEntry::new("old_ticket_thread", 900, 2.0, 0.5, 0.3)?,
        MemoryEntry::new("api_key_rotation_steps", 250, 12.0, 0.4, 0.05)?,
        MemoryEntry::new("one_off_debug_log", 600, 1.0, 0.2, 0.5)?,
    ];
    let plan = compiler.compact_memory(&entries, Some(250))?;
    println!(
        "memory: retained={:?} evicted={:?} used_tokens={} net_value={:.3} implied_lambda={:.4}",
        plan.retained_ids,
        plan.evicted_ids,
        plan.used_tokens,
        plan.total_net_value,
        plan.implied_lambda
    );
    Ok(())
}
