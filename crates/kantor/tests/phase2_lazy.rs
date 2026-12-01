//! Phase 2 v0.4.0 oracles for `kantor`: `DropReason::Redundant`
//! attribution in the overlap compiler and the lazy-greedy
//! compiler's public behaviour.
//!
//! The lazy compiler's exact agreement with the naive scan is
//! pinned at the unit level (the naive scan is crate-private);
//! these tests pin what callers can observe: a duplicate excluded
//! only by its overlap penalty is `Redundant`, the pre-existing
//! labels are undisturbed, and `Redundant` is unreachable when no
//! penalties are in play.

use kantor::{ContextAtom, ContextCompiler, DropReason, OverlapPenalty, TrustTier};

fn atom(id: &str, tokens: usize, gain: f64) -> ContextAtom {
    ContextAtom::new(
        id,
        tokens,
        gain,
        0,
        1.0,
        None,
        false,
        TrustTier::Trusted,
        vec![],
    )
    .unwrap()
}

/// A (gain 10) and its near-duplicate B (gain 9.9) under a 9.5
/// mutual penalty, plus an unrelated cheap atom C (gain 1).
/// Shadow price 0.05: A packs (density 0.10); B's penalized
/// density is (9.9 - 9.5) / 100 = 0.004, below the price, but
/// unpenalized it would pack at 0.099; C is below the price
/// either way.
fn abc() -> (Vec<ContextAtom>, Vec<OverlapPenalty>) {
    let atoms = vec![
        atom("a", 100, 10.0),
        atom("b", 100, 9.9),
        atom("c", 100, 1.0),
    ];
    let overlaps = vec![OverlapPenalty::new("a", "b", 9.5).unwrap()];
    (atoms, overlaps)
}

#[test]
fn penalty_excluded_duplicate_is_redundant() {
    let (atoms, overlaps) = abc();
    let compiler = ContextCompiler::new(0.05, 0.1, 1.5, None, 0.0).unwrap();
    let pkt = compiler
        .compile_with_overlaps(&atoms, &overlaps, None)
        .unwrap();
    assert_eq!(pkt.selected_ids, vec!["a".to_string()]);
    assert_eq!(pkt.dropped.get("b"), Some(&DropReason::Redundant));
    assert_eq!(pkt.dropped.get("c"), Some(&DropReason::BelowShadowPrice));
}

#[test]
fn redundant_attribution_holds_under_a_loose_budget() {
    let (atoms, overlaps) = abc();
    let compiler = ContextCompiler::new(0.05, 0.1, 1.5, None, 0.0).unwrap();
    let pkt = compiler
        .compile_with_overlaps(&atoms, &overlaps, Some(1_000))
        .unwrap();
    assert_eq!(pkt.selected_ids, vec!["a".to_string()]);
    assert_eq!(pkt.dropped.get("b"), Some(&DropReason::Redundant));
    assert_eq!(pkt.dropped.get("c"), Some(&DropReason::BelowShadowPrice));
}

#[test]
fn no_penalties_never_redundant() {
    let (atoms, _) = abc();
    let compiler = ContextCompiler::new(0.05, 0.1, 1.5, None, 0.0).unwrap();
    let pkt = compiler.compile_with_overlaps(&atoms, &[], None).unwrap();
    assert!(
        pkt.dropped.values().all(|r| *r != DropReason::Redundant),
        "empty penalty set: {:?}",
        pkt.dropped
    );
    // Without the penalty both a and b pack on density alone.
    assert_eq!(pkt.selected_ids.len(), 2);
}

#[test]
fn plain_compile_never_assigns_redundant() {
    let (atoms, _) = abc();
    let compiler = ContextCompiler::new(0.05, 0.1, 1.5, None, 0.0).unwrap();
    let pkt = compiler.compile(&atoms, None).unwrap();
    assert!(pkt.dropped.values().all(|r| *r != DropReason::Redundant));
}

#[test]
fn redundant_serde_roundtrip() {
    let s = serde_json::to_string(&DropReason::Redundant).unwrap();
    assert_eq!(s, "\"Redundant\"");
    let back: DropReason = serde_json::from_str(&s).unwrap();
    assert_eq!(back, DropReason::Redundant);
    // Pre-0.4.0 payloads keep decoding: variant names are stable.
    for (json, want) in [
        ("\"BelowShadowPrice\"", DropReason::BelowShadowPrice),
        ("\"ContextRot\"", DropReason::ContextRot),
        ("\"BudgetExceeded\"", DropReason::BudgetExceeded),
    ] {
        let got: DropReason = serde_json::from_str(json).unwrap();
        assert_eq!(got, want);
    }
}
