//! Phase 1 correctness hardening (brief §5, gates G1–G4) for
//! `kantor`.
//!
//! Oracles: the dependency-closure selection against brute-force
//! enumeration of all 2^n closed subsets (n <= 12) — the Picard
//! min-cut optimum — with full token accounting identities, budget
//! feasibility and gain monotonicity, overlap-path feasibility,
//! the `should_write` present-value closed form, the
//! `compact_memory` density rule recomputed independently, and a
//! 10,000-mutation `from_bytes` fuzz that must never panic.

use kantor::{
    CompiledPacket, ContextAtom, ContextCompiler, MemoryEntry, OverlapPenalty, TrustTier,
};
use std::collections::BTreeMap;

struct SplitMix64(u64);

impl SplitMix64 {
    fn next_u64(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut x = self.0;
        x = (x ^ (x >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        x = (x ^ (x >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        x ^ (x >> 31)
    }
    fn below(&mut self, n: usize) -> usize {
        (self.next_u64() % (n as u64)) as usize
    }
    fn unit(&mut self) -> f64 {
        (self.next_u64() >> 11) as f64 / (1u64 << 53) as f64
    }
    fn range(&mut self, lo: f64, hi: f64) -> f64 {
        lo + (hi - lo) * self.unit()
    }
}

/// Random DAG instance: atom i may depend on atoms j < i.
fn random_instance(rng: &mut SplitMix64, n: usize) -> Vec<ContextAtom> {
    let mut atoms = Vec::new();
    for i in 0..n {
        let mut deps = Vec::new();
        for j in 0..i {
            if rng.below(4) == 0 {
                deps.push(format!("a{j}"));
            }
        }
        let tier = match rng.below(3) {
            0 => TrustTier::Trusted,
            1 => TrustTier::Internal,
            _ => TrustTier::ExternalUntrusted,
        };
        atoms.push(
            ContextAtom::new(
                format!("a{i}"),
                5 + rng.below(120),
                rng.range(0.0, 6.0),
                rng.below(3) as u32,
                rng.range(1.2, 3.0),
                None,
                rng.below(4) == 0,
                tier,
                deps,
            )
            .unwrap(),
        );
    }
    atoms
}

fn closure_ok(atoms: &[ContextAtom], selected: &[bool]) -> bool {
    let idx: BTreeMap<&str, usize> = atoms
        .iter()
        .enumerate()
        .map(|(i, a)| (a.id.as_str(), i))
        .collect();
    for (i, a) in atoms.iter().enumerate() {
        if selected[i] {
            for d in &a.dependencies {
                if !selected[idx[d.as_str()]] {
                    return false;
                }
            }
        }
    }
    true
}

fn net_objective(compiler: &ContextCompiler, atoms: &[ContextAtom], selected: &[bool]) -> f64 {
    let mut net = 0.0;
    for (i, a) in atoms.iter().enumerate() {
        if selected[i] {
            net += ContextCompiler::adjusted_atom_gain(a)
                - compiler.shadow_price() * compiler.effective_atom_tokens(a);
        }
    }
    net
}

fn check_accounting(compiler: &ContextCompiler, atoms: &[ContextAtom], packet: &CompiledPacket) {
    let idx: BTreeMap<&str, usize> = atoms
        .iter()
        .enumerate()
        .map(|(i, a)| (a.id.as_str(), i))
        .collect();
    let mut selected = vec![false; atoms.len()];
    for id in &packet.selected_ids {
        selected[idx[id.as_str()]] = true;
    }
    assert!(
        closure_ok(atoms, &selected),
        "selection is not dependency-closed"
    );
    let raw: usize = atoms
        .iter()
        .zip(&selected)
        .filter(|(_, &s)| s)
        .map(|(a, _)| a.tokens)
        .sum();
    assert_eq!(packet.raw_tokens, raw, "raw token accounting");
    let eff: f64 = atoms
        .iter()
        .zip(&selected)
        .filter(|(_, &s)| s)
        .map(|(a, _)| compiler.effective_atom_tokens(a))
        .sum();
    assert!(
        (packet.effective_tokens - eff).abs() <= 1e-9,
        "effective token accounting"
    );
    let gains: f64 = atoms
        .iter()
        .zip(&selected)
        .filter(|(_, &s)| s)
        .map(|(a, _)| ContextCompiler::adjusted_atom_gain(a))
        .sum();
    assert!(
        (packet.total_utility - gains).abs() <= 1e-9,
        "total_utility {} != sum of adjusted gains {gains}",
        packet.total_utility
    );
    // Every atom is either selected or dropped with a reason.
    assert_eq!(
        packet.selected_ids.len() + packet.dropped.len(),
        atoms.len()
    );
    let savings: f64 = atoms
        .iter()
        .zip(&selected)
        .filter(|(a, &s)| s && a.is_cached_prefix)
        .map(|(a, _)| (a.tokens as f64) * (1.0 - compiler.cache_discount()))
        .sum();
    assert!((packet.cache_savings_tokens - savings).abs() <= 1e-9);
}

#[test]
fn exact_closure_selection_vs_brute_force() {
    let mut rng = SplitMix64(0xAEAA_0001);
    for case in 0..300 {
        let n = 2 + rng.below(11); // 2..=12
        let atoms = random_instance(&mut rng, n);
        let compiler = ContextCompiler::new(
            rng.range(0.002, 0.05),
            rng.range(0.3, 1.0),
            rng.range(1.0, 3.0),
            None,
            0.0,
        )
        .unwrap();
        let packet = compiler.compile(&atoms, None).unwrap();
        check_accounting(&compiler, &atoms, &packet);
        // Brute force over all closed subsets.
        let idx: BTreeMap<&str, usize> = atoms
            .iter()
            .enumerate()
            .map(|(i, a)| (a.id.as_str(), i))
            .collect();
        let mut engine_sel = vec![false; n];
        for id in &packet.selected_ids {
            engine_sel[idx[id.as_str()]] = true;
        }
        let engine_net = net_objective(&compiler, &atoms, &engine_sel);
        let mut best = f64::NEG_INFINITY;
        for mask in 0..(1u64 << n) {
            let sel: Vec<bool> = (0..n).map(|i| (mask >> i) & 1 == 1).collect();
            if closure_ok(&atoms, &sel) {
                best = best.max(net_objective(&compiler, &atoms, &sel));
            }
        }
        assert!(
            (engine_net - best).abs() <= 1e-9,
            "case {case}: engine net {engine_net} vs brute-force optimum {best}"
        );
    }
}

#[test]
fn budget_feasibility_and_gain_monotonicity() {
    let mut rng = SplitMix64(0xAEAA_0002);
    for _case in 0..60 {
        let n = 6 + rng.below(7);
        let atoms = random_instance(&mut rng, n);
        let compiler = ContextCompiler::new(0.01, 0.5, 2.0, None, 0.0).unwrap();
        let total_raw: usize = atoms.iter().map(|a| a.tokens).sum();
        let mut prev_gain = -1.0_f64;
        for frac in [0.0_f64, 0.15, 0.35, 0.6, 1.0] {
            let budget = (total_raw as f64 * frac) as usize;
            let packet = compiler.compile(&atoms, Some(budget)).unwrap();
            assert!(packet.raw_tokens <= budget, "budget exceeded");
            check_accounting(&compiler, &atoms, &packet);
            assert!(
                packet.total_utility >= prev_gain - 1e-9,
                "gains not monotone in budget: {} < {prev_gain}",
                packet.total_utility
            );
            prev_gain = packet.total_utility;
        }
        // A budget covering everything equals the unbudgeted compile.
        let full = compiler.compile(&atoms, Some(total_raw)).unwrap();
        let unb = compiler.compile(&atoms, None).unwrap();
        assert_eq!(full.selected_ids, unb.selected_ids);
    }
}

#[test]
fn overlaps_path_feasibility_and_empty_shortcut() {
    let mut rng = SplitMix64(0xAEAA_0003);
    for _case in 0..40 {
        let n = 5 + rng.below(5);
        let atoms = random_instance(&mut rng, n);
        let compiler = ContextCompiler::new(0.01, 0.5, 2.0, None, 0.0).unwrap();
        let overlaps = vec![
            OverlapPenalty::new("a0", "a1", rng.range(0.0, 3.0)).unwrap(),
            OverlapPenalty::new("a2", "a3", rng.range(0.0, 3.0)).unwrap(),
        ];
        let packet = compiler
            .compile_with_overlaps(&atoms, &overlaps, Some(200))
            .unwrap();
        assert!(packet.raw_tokens <= 200);
        let idx: BTreeMap<&str, usize> = atoms
            .iter()
            .enumerate()
            .map(|(i, a)| (a.id.as_str(), i))
            .collect();
        let mut sel = vec![false; n];
        for id in &packet.selected_ids {
            sel[idx[id.as_str()]] = true;
        }
        assert!(closure_ok(&atoms, &sel), "overlap selection not closed");
        assert_eq!(
            packet.selected_ids.len() + packet.dropped.len(),
            atoms.len()
        );
        // Empty overlap list is exactly compile().
        let plain = compiler.compile(&atoms, Some(200)).unwrap();
        let via = compiler
            .compile_with_overlaps(&atoms, &[], Some(200))
            .unwrap();
        assert_eq!(via.selected_ids, plain.selected_ids);
        assert_eq!(via.total_utility, plain.total_utility);
        // Unknown overlap atoms are rejected.
        let bad = vec![OverlapPenalty::new("a0", "ghost", 1.0).unwrap()];
        assert!(compiler.compile_with_overlaps(&atoms, &bad, None).is_err());
    }
}

#[test]
fn should_write_present_value_closed_form() {
    let compiler = ContextCompiler::new(0.02, 0.5, 2.0, None, 0.0).unwrap();
    // decay 0: pv = reads * gain.
    let d = compiler.should_write(100, 10.0, 3.0, 0.0).unwrap();
    assert!((d.pv_reads - 30.0).abs() <= 1e-12);
    assert!((d.write_cost - 2.0).abs() <= 1e-12);
    assert!(d.approved);
    // General decay: pv = gain * (1 - (1 - decay)^reads) / decay.
    let d = compiler.should_write(100, 10.0, 3.0, 0.1).unwrap();
    let want = 3.0 * (1.0 - 0.9_f64.powf(10.0)) / 0.1;
    assert!(
        (d.pv_reads - want).abs() <= 1e-9,
        "{} vs {want}",
        d.pv_reads
    );
    // decay 1: only the first read survives -> pv = gain (reads >= 1).
    let d = compiler.should_write(100, 5.0, 3.0, 1.0).unwrap();
    assert!((d.pv_reads - 3.0).abs() <= 1e-12);
    // Zero reads or zero gain: pv 0, never approved at positive cost.
    let d = compiler.should_write(100, 0.0, 3.0, 0.5).unwrap();
    assert_eq!(d.pv_reads, 0.0);
    assert!(!d.approved);
    assert!(compiler.should_write(100, -1.0, 3.0, 0.5).is_err());
    assert!(compiler.should_write(100, 1.0, 3.0, 1.5).is_err());
}

#[test]
fn compact_memory_matches_density_rule() {
    let mut rng = SplitMix64(0xAEAA_0004);
    for _case in 0..100 {
        let lambda = rng.range(0.005, 0.05);
        let compiler = ContextCompiler::new(lambda, 0.5, 2.0, None, 0.0).unwrap();
        let n = 3 + rng.below(8);
        let entries: Vec<MemoryEntry> = (0..n)
            .map(|i| {
                MemoryEntry::new(
                    format!("e{i}"),
                    10 + rng.below(90),
                    rng.range(0.0, 20.0),
                    rng.range(0.0, 4.0),
                    rng.range(0.0, 0.9),
                )
                .unwrap()
            })
            .collect();
        let cap = 150usize;
        let plan = compiler.compact_memory(&entries, Some(cap)).unwrap();
        // Independent recomputation of the density-greedy rule.
        let pv = |e: &MemoryEntry| -> f64 {
            if e.expected_reads == 0.0 || e.gain_per_read == 0.0 {
                0.0
            } else if e.decay_rate == 0.0 {
                e.expected_reads * e.gain_per_read
            } else if (e.decay_rate - 1.0).abs() <= 1e-15 {
                if e.expected_reads >= 1.0 {
                    e.gain_per_read
                } else {
                    e.expected_reads * e.gain_per_read
                }
            } else {
                e.gain_per_read * (1.0 - (1.0 - e.decay_rate).powf(e.expected_reads)) / e.decay_rate
            }
        };
        let mut order: Vec<usize> = (0..n).collect();
        order.sort_by(|&a, &b| {
            let da = pv(&entries[a]) / entries[a].tokens as f64;
            let db = pv(&entries[b]) / entries[b].tokens as f64;
            db.total_cmp(&da).then_with(|| a.cmp(&b))
        });
        let mut keep = vec![false; n];
        let mut used = 0usize;
        for &i in &order {
            let density = pv(&entries[i]) / entries[i].tokens as f64;
            if density <= lambda {
                continue;
            }
            if used + entries[i].tokens > cap {
                continue;
            }
            keep[i] = true;
            used += entries[i].tokens;
        }
        let want_retained: Vec<String> = entries
            .iter()
            .zip(&keep)
            .filter(|(_, &k)| k)
            .map(|(e, _)| e.id.clone())
            .collect();
        assert_eq!(plan.retained_ids, want_retained);
        assert_eq!(plan.used_tokens, used);
        assert!(plan.used_tokens <= cap);
        let want_pv: f64 = entries
            .iter()
            .zip(&keep)
            .filter(|(_, &k)| k)
            .map(|(e, _)| pv(e))
            .sum();
        assert!((plan.total_pv_reads - want_pv).abs() <= 1e-9);
        assert_eq!(plan.retained_ids.len() + plan.evicted_ids.len(), n);
    }
}

#[test]
fn from_bytes_mutation_fuzz_never_panics() {
    let mut rng = SplitMix64(0xAEAA_0005);
    let compiler = ContextCompiler::new(0.01, 0.5, 2.0, Some(1_000), 0.1).unwrap();
    let original = compiler.to_bytes();
    assert!(ContextCompiler::from_bytes(&original).is_ok());
    for _ in 0..10_000 {
        let mut mutated = original.clone();
        match rng.below(3) {
            0 => {
                let pos = rng.below(mutated.len());
                mutated[pos] ^= 1u8 << rng.below(8);
            }
            1 => {
                let cut = rng.below(mutated.len());
                mutated.truncate(cut);
            }
            _ => {
                let pos = rng.below(mutated.len());
                mutated[pos] = rng.next_u64() as u8;
            }
        }
        let _ = ContextCompiler::from_bytes(&mutated);
    }
    for len in 0..48 {
        let junk: Vec<u8> = (0..len).map(|_| rng.next_u64() as u8).collect();
        let _ = ContextCompiler::from_bytes(&junk);
    }
}

#[test]
fn validation_errors_are_structured() {
    assert!(ContextCompiler::new(0.0, 0.5, 2.0, None, 0.0).is_err());
    assert!(ContextCompiler::new(0.01, 0.0, 2.0, None, 0.0).is_err());
    assert!(ContextCompiler::new(0.01, 1.5, 2.0, None, 0.0).is_err());
    assert!(ContextCompiler::new(0.01, 0.5, 0.5, None, 0.0).is_err());
    assert!(ContextCompiler::new(0.01, 0.5, 2.0, Some(0), 0.0).is_err());
    assert!(
        ContextAtom::new("", 10, 1.0, 0, 2.0, None, false, TrustTier::Trusted, vec![]).is_err()
    );
    assert!(
        ContextAtom::new("x", 0, 1.0, 0, 2.0, None, false, TrustTier::Trusted, vec![]).is_err()
    );
    assert!(ContextAtom::new(
        "x",
        10,
        -1.0,
        0,
        2.0,
        None,
        false,
        TrustTier::Trusted,
        vec![]
    )
    .is_err());
    assert!(OverlapPenalty::new("a", "a", 1.0).is_err());
    assert!(OverlapPenalty::new("a", "b", -1.0).is_err());
    let compiler = ContextCompiler::new(0.01, 0.5, 2.0, None, 0.0).unwrap();
    let dup = vec![
        ContextAtom::new(
            "x",
            10,
            1.0,
            0,
            2.0,
            None,
            false,
            TrustTier::Trusted,
            vec![],
        )
        .unwrap(),
        ContextAtom::new(
            "x",
            10,
            1.0,
            0,
            2.0,
            None,
            false,
            TrustTier::Trusted,
            vec![],
        )
        .unwrap(),
    ];
    assert!(
        compiler.compile(&dup, None).is_err(),
        "duplicate atom ids must fail"
    );
    let dangling = vec![ContextAtom::new(
        "x",
        10,
        1.0,
        0,
        2.0,
        None,
        false,
        TrustTier::Trusted,
        vec!["ghost".to_string()],
    )
    .unwrap()];
    assert!(
        compiler.compile(&dangling, None).is_err(),
        "dangling dependency must fail"
    );
    // Empty input compiles to an empty packet.
    let empty = compiler.compile(&[], None).unwrap();
    assert!(empty.selected_ids.is_empty() && empty.raw_tokens == 0);
}

#[test]
fn snapshot_roundtrip_preserves_configuration() {
    let compiler = ContextCompiler::new(0.013, 0.4, 2.5, Some(500), 0.05).unwrap();
    let restored = ContextCompiler::from_bytes(&compiler.to_bytes()).unwrap();
    assert_eq!(restored.to_bytes(), compiler.to_bytes());
    assert_eq!(restored.shadow_price(), compiler.shadow_price());
    assert_eq!(restored.rot_threshold(), compiler.rot_threshold());
}
