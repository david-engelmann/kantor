#![forbid(unsafe_code)]
//! Write–read shadow-price context and knowledge-graph prompt compiler.
//!
//! `kantor` compiles dependency-closed sets of [`ContextAtom`] items under a shadow price
//! `lambda > 0` (or hard `budget_tokens` via Lagrangian binary search), applying depth-law
//! multi-hop gain discounting, KV-cache prefix discounts, untrusted-source surcharges,
//! context-rot decay, prefix-stable topological ordering, and write-side amortization.
//!
//! # Quickstart
//!
//! ```rust
//! use kantor::{ContextAtom, ContextCompiler, TrustTier};
//!
//! let compiler = ContextCompiler::new(0.01, 0.1, 1.5, Some(3600), 1.2).unwrap();
//! let atoms = vec![
//!     ContextAtom::new("sys", 400, 3.0, 0, 1.0, Some("system".into()), true, TrustTier::Trusted, vec![]).unwrap(),
//!     ContextAtom::new("hop1", 150, 8.0, 1, 2.5, None, false, TrustTier::Internal, vec!["sys".into()]).unwrap(),
//! ];
//! let packet = compiler.compile(&atoms, Some(4000)).unwrap();
//! assert_eq!(packet.selected_ids, vec!["sys", "hop1"]);
//!
//! let write_dec = compiler.should_write(120, 6.0, 1.2, 0.1).unwrap();
//! assert!(write_dec.approved);
//! ```

use std::cmp::Reverse;
use std::collections::{BTreeMap, BinaryHeap, HashMap};

use serde::{Deserialize, Serialize};
use thiserror::Error;

const LAGRANGIAN_ITERS: usize = 64;
const DENSITY_EPS: f64 = 1e-13;

/// Errors returned by `kantor` constructors and compilation routines.
#[derive(Debug, Clone, PartialEq, Error)]
pub enum KantorError {
    #[error("atom id must be non-empty")]
    EmptyAtomId,
    #[error("duplicate atom id: '{0}'")]
    DuplicateAtomId(String),
    #[error("invalid tokens for atom '{id}': {tokens} (must be > 0)")]
    InvalidAtomTokens { id: String, tokens: usize },
    #[error("invalid expected_gain for atom '{id}': {value} (must be finite and >= 0)")]
    InvalidExpectedGain { id: String, value: f64 },
    #[error("invalid branching_factor for atom '{id}': {value} (must be finite and > 0)")]
    InvalidBranchingFactor { id: String, value: f64 },
    #[error("missing dependency '{dependency}' referenced by atom '{atom}'")]
    MissingDependency { atom: String, dependency: String },
    #[error("cyclic dependency detected involving atom '{0}'")]
    CyclicDependency(String),
    #[error("invalid shadow_price: {0} (must be finite and > 0)")]
    InvalidShadowPrice(f64),
    #[error("invalid cache_discount: {0} (must be finite and in (0, 1])")]
    InvalidCacheDiscount(f64),
    #[error("invalid untrusted_surcharge: {0} (must be finite and >= 1.0)")]
    InvalidUntrustedSurcharge(f64),
    #[error("invalid rot_threshold: {0} (must be > 0 when set)")]
    InvalidRotThreshold(usize),
    #[error("invalid rot_rate: {0} (must be finite and >= 0)")]
    InvalidRotRate(f64),
    #[error("invalid write parameters: {0}")]
    InvalidWriteParams(&'static str),
}

/// Source provenance / trust classification of a [`ContextAtom`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum TrustTier {
    Trusted,
    Internal,
    ExternalUntrusted,
}

/// Reason an unselected [`ContextAtom`] was excluded from [`CompiledPacket`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum DropReason {
    BelowShadowPrice,
    ContextRot,
    BudgetExceeded,
}

/// Candidate context / retrieval unit submitted to [`ContextCompiler::compile`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ContextAtom {
    pub id: String,
    pub tokens: usize,
    pub expected_gain: f64,
    pub hop_depth: u32,
    pub branching_factor: f64,
    pub cache_prefix_group: Option<String>,
    pub is_cached_prefix: bool,
    pub trust_tier: TrustTier,
    pub dependencies: Vec<String>,
}

impl ContextAtom {
    /// Construct and validate a [`ContextAtom`].
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        id: impl Into<String>,
        tokens: usize,
        expected_gain: f64,
        hop_depth: u32,
        branching_factor: f64,
        cache_prefix_group: Option<String>,
        is_cached_prefix: bool,
        trust_tier: TrustTier,
        dependencies: Vec<String>,
    ) -> Result<Self, KantorError> {
        let id = id.into();
        if id.trim().is_empty() {
            return Err(KantorError::EmptyAtomId);
        }
        if tokens == 0 {
            return Err(KantorError::InvalidAtomTokens { id, tokens });
        }
        if !expected_gain.is_finite() || expected_gain < 0.0 {
            return Err(KantorError::InvalidExpectedGain {
                id,
                value: expected_gain,
            });
        }
        if !branching_factor.is_finite() || branching_factor <= 0.0 {
            return Err(KantorError::InvalidBranchingFactor {
                id,
                value: branching_factor,
            });
        }
        Ok(Self {
            id,
            tokens,
            expected_gain,
            hop_depth,
            branching_factor,
            cache_prefix_group,
            is_cached_prefix,
            trust_tier,
            dependencies,
        })
    }
}

/// Output of [`ContextCompiler::compile`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CompiledPacket {
    pub selected_ids: Vec<String>,
    pub dropped: BTreeMap<String, DropReason>,
    pub raw_tokens: usize,
    pub effective_tokens: f64,
    pub cache_savings_tokens: f64,
    pub total_utility: f64,
    pub implied_lambda: f64,
}

/// Output of [`ContextCompiler::should_write`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct WriteDecision {
    pub approved: bool,
    pub pv_reads: f64,
    pub write_cost: f64,
    pub net_value: f64,
}

#[derive(Debug, Clone)]
struct GreedyRun {
    selected: Vec<bool>,
    raw_tokens: usize,
    effective_tokens: f64,
    total_utility: f64,
}

#[derive(Debug, Clone)]
struct PreparedGraph<'a> {
    atoms: &'a [ContextAtom],
    deps: Vec<Vec<usize>>,
    ancestors: Vec<Vec<usize>>,
    eff_tokens: Vec<f64>,
    adj_gain: Vec<f64>,
}

/// Shadow-price and Lagrangian context compiler.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ContextCompiler {
    shadow_price: f64,
    cache_discount: f64,
    untrusted_surcharge: f64,
    rot_threshold: Option<usize>,
    rot_rate: f64,
}

impl ContextCompiler {
    /// Construct and validate a [`ContextCompiler`].
    pub fn new(
        shadow_price: f64,
        cache_discount: f64,
        untrusted_surcharge: f64,
        rot_threshold: Option<usize>,
        rot_rate: f64,
    ) -> Result<Self, KantorError> {
        if !shadow_price.is_finite() || shadow_price <= 0.0 {
            return Err(KantorError::InvalidShadowPrice(shadow_price));
        }
        if !cache_discount.is_finite() || cache_discount <= 0.0 || cache_discount > 1.0 {
            return Err(KantorError::InvalidCacheDiscount(cache_discount));
        }
        if !untrusted_surcharge.is_finite() || untrusted_surcharge < 1.0 {
            return Err(KantorError::InvalidUntrustedSurcharge(untrusted_surcharge));
        }
        if let Some(t_rot) = rot_threshold {
            if t_rot == 0 {
                return Err(KantorError::InvalidRotThreshold(t_rot));
            }
        }
        if !rot_rate.is_finite() || rot_rate < 0.0 {
            return Err(KantorError::InvalidRotRate(rot_rate));
        }
        Ok(Self {
            shadow_price,
            cache_discount,
            untrusted_surcharge,
            rot_threshold,
            rot_rate,
        })
    }

    #[must_use]
    pub const fn shadow_price(&self) -> f64 {
        self.shadow_price
    }

    #[must_use]
    pub const fn cache_discount(&self) -> f64 {
        self.cache_discount
    }

    #[must_use]
    pub const fn untrusted_surcharge(&self) -> f64 {
        self.untrusted_surcharge
    }

    #[must_use]
    pub const fn rot_threshold(&self) -> Option<usize> {
        self.rot_threshold
    }

    #[must_use]
    pub const fn rot_rate(&self) -> f64 {
        self.rot_rate
    }

    /// Compute effective token cost of `atom`.
    #[must_use]
    pub fn effective_atom_tokens(&self, atom: &ContextAtom) -> f64 {
        let cache_mult = if atom.is_cached_prefix {
            self.cache_discount
        } else {
            1.0
        };
        let trust_mult = if atom.trust_tier == TrustTier::ExternalUntrusted {
            self.untrusted_surcharge
        } else {
            1.0
        };
        (atom.tokens as f64) * cache_mult * trust_mult
    }

    /// Compute depth-law adjusted gain `expected_gain / branching_factor^hop_depth`.
    #[must_use]
    pub fn adjusted_atom_gain(atom: &ContextAtom) -> f64 {
        let denom = atom.branching_factor.powf(f64::from(atom.hop_depth));
        if !denom.is_finite() || denom <= 0.0 {
            0.0
        } else {
            atom.expected_gain / denom
        }
    }

    fn rot_multiplier(&self, cum_raw_tokens: usize, enable_rot: bool) -> f64 {
        if !enable_rot || self.rot_rate == 0.0 {
            return 1.0;
        }
        let Some(t_rot) = self.rot_threshold else {
            return 1.0;
        };
        if cum_raw_tokens <= t_rot {
            1.0
        } else {
            let excess = (cum_raw_tokens - t_rot) as f64;
            (-self.rot_rate * (excess / (t_rot as f64))).exp()
        }
    }

    fn prepare_graph<'a>(
        &self,
        atoms: &'a [ContextAtom],
    ) -> Result<PreparedGraph<'a>, KantorError> {
        let n = atoms.len();
        let mut id_to_idx = HashMap::with_capacity(n);
        for (idx, a) in atoms.iter().enumerate() {
            ContextAtom::new(
                &a.id,
                a.tokens,
                a.expected_gain,
                a.hop_depth,
                a.branching_factor,
                a.cache_prefix_group.clone(),
                a.is_cached_prefix,
                a.trust_tier,
                a.dependencies.clone(),
            )?;
            if id_to_idx.insert(a.id.as_str(), idx).is_some() {
                return Err(KantorError::DuplicateAtomId(a.id.clone()));
            }
        }

        let mut deps = vec![Vec::new(); n];
        for (idx, a) in atoms.iter().enumerate() {
            for dep_id in &a.dependencies {
                let Some(&dep_idx) = id_to_idx.get(dep_id.as_str()) else {
                    return Err(KantorError::MissingDependency {
                        atom: a.id.clone(),
                        dependency: dep_id.clone(),
                    });
                };
                if !deps[idx].contains(&dep_idx) {
                    deps[idx].push(dep_idx);
                }
            }
        }

        // Cycle check via 3-color DFS (0 = unvisited, 1 = visiting, 2 = visited).
        let mut color = vec![0_u8; n];
        for start in 0..n {
            if color[start] == 0 {
                Self::dfs_check_acyclic(start, &deps, &mut color, atoms)?;
            }
        }

        // Precompute full transitive ancestor closure (including self) for each atom.
        let mut ancestors = vec![Vec::new(); n];
        for i in 0..n {
            let mut visited = vec![false; n];
            let mut stack = vec![i];
            visited[i] = true;
            while let Some(cur) = stack.pop() {
                ancestors[i].push(cur);
                for &d in &deps[cur] {
                    if !visited[d] {
                        visited[d] = true;
                        stack.push(d);
                    }
                }
            }
            ancestors[i].sort_unstable();
        }

        let eff_tokens = atoms
            .iter()
            .map(|a| self.effective_atom_tokens(a))
            .collect();
        let adj_gain = atoms.iter().map(Self::adjusted_atom_gain).collect();

        Ok(PreparedGraph {
            atoms,
            deps,
            ancestors,
            eff_tokens,
            adj_gain,
        })
    }

    fn dfs_check_acyclic(
        u: usize,
        deps: &[Vec<usize>],
        color: &mut [u8],
        atoms: &[ContextAtom],
    ) -> Result<(), KantorError> {
        color[u] = 1;
        for &v in &deps[u] {
            if color[v] == 1 {
                return Err(KantorError::CyclicDependency(atoms[u].id.clone()));
            }
            if color[v] == 0 {
                Self::dfs_check_acyclic(v, deps, color, atoms)?;
            }
        }
        color[u] = 2;
        Ok(())
    }

    fn run_greedy(
        &self,
        graph: &PreparedGraph<'_>,
        lambda_threshold: f64,
        hard_budget: Option<usize>,
        enable_rot: bool,
    ) -> GreedyRun {
        let n = graph.atoms.len();
        let mut selected = vec![false; n];
        let mut raw_tokens = 0_usize;
        let mut effective_tokens = 0.0;
        let mut total_utility = 0.0;

        loop {
            let m_rot = self.rot_multiplier(raw_tokens, enable_rot);
            let mut best_target: Option<(usize, f64, usize, f64, f64)> = None;

            for i in 0..n {
                if selected[i] {
                    continue;
                }
                let mut c_raw = 0_usize;
                let mut c_eff = 0.0;
                let mut c_base_gain = 0.0;
                for &anc in &graph.ancestors[i] {
                    if !selected[anc] {
                        c_raw += graph.atoms[anc].tokens;
                        c_eff += graph.eff_tokens[anc];
                        c_base_gain += graph.adj_gain[anc];
                    }
                }
                if let Some(budget) = hard_budget {
                    if raw_tokens + c_raw > budget {
                        continue;
                    }
                }
                let c_gain = c_base_gain * m_rot;
                let rho = c_gain / c_eff;
                if rho + DENSITY_EPS < lambda_threshold {
                    continue;
                }

                match best_target {
                    None => best_target = Some((i, rho, c_raw, c_eff, c_gain)),
                    Some((_, best_rho, _, _, _)) => {
                        if rho > best_rho + DENSITY_EPS {
                            best_target = Some((i, rho, c_raw, c_eff, c_gain));
                        }
                    }
                }
            }

            let Some((winner, _, c_raw, c_eff, c_gain)) = best_target else {
                break;
            };
            for &anc in &graph.ancestors[winner] {
                selected[anc] = true;
            }
            raw_tokens += c_raw;
            effective_tokens += c_eff;
            total_utility += c_gain;
        }

        GreedyRun {
            selected,
            raw_tokens,
            effective_tokens,
            total_utility,
        }
    }

    fn topo_sort_subset(subset: &[usize], deps: &[Vec<usize>], total_n: usize) -> Vec<usize> {
        if subset.is_empty() {
            return Vec::new();
        }
        let mut in_subset = vec![false; total_n];
        for &u in subset {
            in_subset[u] = true;
        }

        let mut indegree = vec![0_usize; total_n];
        let mut dependents: Vec<Vec<usize>> = vec![Vec::new(); total_n];
        for &u in subset {
            for &d in &deps[u] {
                if in_subset[d] {
                    indegree[u] += 1;
                    dependents[d].push(u);
                }
            }
        }

        let mut heap: BinaryHeap<Reverse<usize>> = BinaryHeap::new();
        for &u in subset {
            if indegree[u] == 0 {
                heap.push(Reverse(u));
            }
        }

        let mut ordered = Vec::with_capacity(subset.len());
        while let Some(Reverse(u)) = heap.pop() {
            ordered.push(u);
            for &nxt in &dependents[u] {
                indegree[nxt] -= 1;
                if indegree[nxt] == 0 {
                    heap.push(Reverse(nxt));
                }
            }
        }
        ordered
    }

    fn order_selected(graph: &PreparedGraph<'_>, selected: &[bool]) -> Vec<String> {
        let n = graph.atoms.len();

        // 1. Cached-prefix selected atoms, grouped stably by cache_prefix_group in first-appearance order,
        //    with topological ordering inside each group.
        let mut group_order: Vec<Option<String>> = Vec::new();
        let mut group_members: HashMap<Option<String>, Vec<usize>> = HashMap::new();
        let mut uncached_members: Vec<usize> = Vec::new();

        for (idx, atom) in graph.atoms.iter().enumerate() {
            if !selected[idx] {
                continue;
            }
            if atom.is_cached_prefix {
                let key = atom.cache_prefix_group.clone();
                if !group_members.contains_key(&key) {
                    group_order.push(key.clone());
                }
                group_members.entry(key).or_default().push(idx);
            } else {
                uncached_members.push(idx);
            }
        }

        let mut out_ids = Vec::new();
        for key in group_order {
            if let Some(members) = group_members.get(&key) {
                let sorted = Self::topo_sort_subset(members, &graph.deps, n);
                for idx in sorted {
                    out_ids.push(graph.atoms[idx].id.clone());
                }
            }
        }

        // 2. Uncached selected atoms in deterministic topological order.
        let sorted_uncached = Self::topo_sort_subset(&uncached_members, &graph.deps, n);
        for idx in sorted_uncached {
            out_ids.push(graph.atoms[idx].id.clone());
        }

        out_ids
    }

    /// Compile `atoms` into a prefix-stable, dependency-closed [`CompiledPacket`].
    pub fn compile(
        &self,
        atoms: &[ContextAtom],
        budget_tokens: Option<usize>,
    ) -> Result<CompiledPacket, KantorError> {
        if atoms.is_empty() {
            return Ok(CompiledPacket {
                selected_ids: Vec::new(),
                dropped: BTreeMap::new(),
                raw_tokens: 0,
                effective_tokens: 0.0,
                cache_savings_tokens: 0.0,
                total_utility: 0.0,
                implied_lambda: self.shadow_price,
            });
        }

        let graph = self.prepare_graph(atoms)?;
        let unconstrained = self.run_greedy(&graph, self.shadow_price, None, true);
        let unrotted = self.run_greedy(&graph, self.shadow_price, None, false);

        let (final_run, implied_lambda) = match budget_tokens {
            None => (unconstrained.clone(), self.shadow_price),
            Some(budget) if unconstrained.raw_tokens <= budget => {
                (unconstrained.clone(), self.shadow_price)
            }
            Some(budget) => {
                // Binary search tightest shadow price lambda* >= shadow_price fitting within budget.
                let mut max_rho = self.shadow_price;
                for i in 0..atoms.len() {
                    let c_eff: f64 = graph.ancestors[i]
                        .iter()
                        .map(|&a| graph.eff_tokens[a])
                        .sum();
                    let c_gain: f64 = graph.ancestors[i].iter().map(|&a| graph.adj_gain[a]).sum();
                    let rho = c_gain / c_eff;
                    if rho > max_rho {
                        max_rho = rho;
                    }
                }
                let mut lo = self.shadow_price;
                let mut hi = max_rho + 1.0;
                for _ in 0..LAGRANGIAN_ITERS {
                    let mid = 0.5 * (lo + hi);
                    let probe = self.run_greedy(&graph, mid, None, true);
                    if probe.raw_tokens <= budget {
                        hi = mid;
                    } else {
                        lo = mid;
                    }
                }
                let constrained = self.run_greedy(&graph, hi, Some(budget), true);
                (constrained, hi)
            }
        };

        let selected_ids = Self::order_selected(&graph, &final_run.selected);

        let mut cache_savings_tokens = 0.0;
        let mut dropped = BTreeMap::new();
        for (idx, atom) in atoms.iter().enumerate() {
            if final_run.selected[idx] {
                if atom.is_cached_prefix {
                    cache_savings_tokens += (atom.tokens as f64) * (1.0 - self.cache_discount);
                }
            } else {
                let reason = if unconstrained.selected[idx] {
                    DropReason::BudgetExceeded
                } else if unrotted.selected[idx] {
                    DropReason::ContextRot
                } else if let Some(budget) = budget_tokens {
                    let closure_raw: usize =
                        graph.ancestors[idx].iter().map(|&a| atoms[a].tokens).sum();
                    if closure_raw > budget {
                        DropReason::BudgetExceeded
                    } else {
                        DropReason::BelowShadowPrice
                    }
                } else {
                    DropReason::BelowShadowPrice
                };
                dropped.insert(atom.id.clone(), reason);
            }
        }

        Ok(CompiledPacket {
            selected_ids,
            dropped,
            raw_tokens: final_run.raw_tokens,
            effective_tokens: final_run.effective_tokens,
            cache_savings_tokens,
            total_utility: final_run.total_utility,
            implied_lambda,
        })
    }

    /// Evaluate write-side amortization `PV_reads - lambda * write_tokens > 0`.
    pub fn should_write(
        &self,
        write_tokens: usize,
        expected_reads: f64,
        gain_per_read: f64,
        decay_rate: f64,
    ) -> Result<WriteDecision, KantorError> {
        if !expected_reads.is_finite() || expected_reads < 0.0 {
            return Err(KantorError::InvalidWriteParams(
                "expected_reads must be finite and >= 0",
            ));
        }
        if !gain_per_read.is_finite() || gain_per_read < 0.0 {
            return Err(KantorError::InvalidWriteParams(
                "gain_per_read must be finite and >= 0",
            ));
        }
        if !decay_rate.is_finite() || !(0.0..=1.0).contains(&decay_rate) {
            return Err(KantorError::InvalidWriteParams(
                "decay_rate must be finite and in [0, 1]",
            ));
        }

        let pv_reads = if expected_reads == 0.0 || gain_per_read == 0.0 {
            0.0
        } else if decay_rate == 0.0 {
            expected_reads * gain_per_read
        } else if (decay_rate - 1.0).abs() <= 1e-15 {
            if expected_reads >= 1.0 {
                gain_per_read
            } else {
                expected_reads * gain_per_read
            }
        } else {
            gain_per_read * (1.0 - (1.0 - decay_rate).powf(expected_reads)) / decay_rate
        };

        let write_cost = self.shadow_price * (write_tokens as f64);
        let net_value = pv_reads - write_cost;
        Ok(WriteDecision {
            approved: net_value > 0.0,
            pv_reads,
            write_cost,
            net_value,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cached_prefixes_strictly_precede_uncached_and_preserve_dependencies() {
        let compiler = ContextCompiler::new(0.01, 0.1, 1.5, None, 0.0).unwrap();
        let atoms = vec![
            ContextAtom::new(
                "doc_leaf",
                100,
                8.0,
                0,
                1.0,
                None,
                false,
                TrustTier::Internal,
                vec!["doc_root".into(), "sys_schema".into()],
            )
            .unwrap(),
            ContextAtom::new(
                "doc_root",
                100,
                2.0,
                0,
                1.0,
                None,
                false,
                TrustTier::Internal,
                vec!["sys_base".into()],
            )
            .unwrap(),
            ContextAtom::new(
                "sys_schema",
                200,
                3.0,
                0,
                1.0,
                Some("system".into()),
                true,
                TrustTier::Trusted,
                vec!["sys_base".into()],
            )
            .unwrap(),
            ContextAtom::new(
                "sys_base",
                200,
                2.0,
                0,
                1.0,
                Some("system".into()),
                true,
                TrustTier::Trusted,
                vec![],
            )
            .unwrap(),
        ];

        let pkt = compiler.compile(&atoms, None).unwrap();
        assert_eq!(
            pkt.selected_ids,
            vec!["sys_base", "sys_schema", "doc_root", "doc_leaf"]
        );
        assert_eq!(pkt.raw_tokens, 600);
        assert!((pkt.cache_savings_tokens - 360.0).abs() < 1e-9);
    }

    #[test]
    fn budget_lagrangian_and_context_rot_halt_packing() {
        let compiler = ContextCompiler::new(0.02, 0.1, 1.5, Some(200), 2.5).unwrap();
        let atoms = vec![
            ContextAtom::new(
                "a1",
                150,
                10.0,
                0,
                1.0,
                None,
                false,
                TrustTier::Trusted,
                vec![],
            )
            .unwrap(),
            ContextAtom::new(
                "a2",
                150,
                6.0,
                0,
                1.0,
                None,
                false,
                TrustTier::Trusted,
                vec![],
            )
            .unwrap(),
            ContextAtom::new(
                "a3",
                150,
                3.5,
                0,
                1.0,
                None,
                false,
                TrustTier::Trusted,
                vec![],
            )
            .unwrap(),
        ];

        // Without budget cap, a3 has unrotted density 3.5/150 = 0.0233 > 0.02,
        // but after 300 tokens (> rot_threshold=200), rot multiplier exp(-2.5 * 100/200) = 0.2865 drops it below 0.02!
        let pkt_rot = compiler.compile(&atoms, None).unwrap();
        assert_eq!(pkt_rot.selected_ids, vec!["a1", "a2"]);
        assert_eq!(pkt_rot.dropped["a3"], DropReason::ContextRot);

        // With hard budget = 180, only a1 fits and implied_lambda > shadow_price.
        let pkt_bud = compiler.compile(&atoms, Some(180)).unwrap();
        assert!(pkt_bud.raw_tokens <= 180);
        assert_eq!(pkt_bud.selected_ids, vec!["a1"]);
        assert!(pkt_bud.implied_lambda > compiler.shadow_price());
        assert_eq!(pkt_bud.dropped["a2"], DropReason::BudgetExceeded);
    }

    #[test]
    fn rejects_missing_and_cyclic_dependencies() {
        let compiler = ContextCompiler::new(0.01, 0.1, 1.5, None, 0.0).unwrap();
        let missing = vec![ContextAtom::new(
            "x",
            50,
            5.0,
            0,
            1.0,
            None,
            false,
            TrustTier::Trusted,
            vec!["ghost".into()],
        )
        .unwrap()];
        assert!(matches!(
            compiler.compile(&missing, None),
            Err(KantorError::MissingDependency { .. })
        ));

        let cyclic = vec![
            ContextAtom::new(
                "a",
                50,
                5.0,
                0,
                1.0,
                None,
                false,
                TrustTier::Trusted,
                vec!["b".into()],
            )
            .unwrap(),
            ContextAtom::new(
                "b",
                50,
                5.0,
                0,
                1.0,
                None,
                false,
                TrustTier::Trusted,
                vec!["a".into()],
            )
            .unwrap(),
        ];
        assert!(matches!(
            compiler.compile(&cyclic, None),
            Err(KantorError::CyclicDependency(_))
        ));
    }

    #[test]
    fn write_amortization_exact_present_value() {
        let compiler = ContextCompiler::new(0.05, 0.1, 1.5, None, 0.0).unwrap();
        // write_tokens = 100 => write_cost = 5.0
        // R = 4, g_read = 2.0, d = 0.2 => PV = 2.0 * (1 - 0.8^4) / 0.2 = 10 * (1 - 0.4096) = 5.904 > 5.0
        let dec = compiler.should_write(100, 4.0, 2.0, 0.2).unwrap();
        assert!(dec.approved);
        assert!((dec.pv_reads - 5.904).abs() < 1e-12);

        let dec_no = compiler.should_write(100, 2.0, 2.0, 0.2).unwrap();
        assert!(!dec_no.approved);
    }
}
