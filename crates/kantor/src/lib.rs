#![forbid(unsafe_code)]
#![warn(missing_docs)]
//! Write-read shadow-price context & knowledge-graph prompt compiler with exact Picard
//! `s-t` min-cut dependency closures and bounded memory compaction.
//!
//! `kantor` compiles dependency-closed sets of [`ContextAtom`] items under a shadow price
//! `lambda > 0` (or hard `budget_tokens` via parametric Dinic min-cut + incremental residual
//! packing), applying depth-law multi-hop gain discounting, KV-cache prefix discounts,
//! untrusted-source surcharges, context-rot decay, prefix-stable topological ordering, and
//! write-side / compaction memory amortization.
//!
//! # Install
//!
//! ```sh
//! cargo add kantor
//! ```
//!
//! Python bindings are available via `pip install kantor` (`import kantor`).
//!
//! # Quickstart
//!
//! ```rust
//! use kantor::{ContextAtom, ContextCompiler, MemoryEntry, TrustTier};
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
//!
//! let entries = vec![
//!     MemoryEntry::new("m1", 100, 8.0, 1.0, 0.1).unwrap(),
//!     MemoryEntry::new("m2", 200, 1.0, 0.2, 0.5).unwrap(),
//! ];
//! let plan = compiler.compact_memory(&entries, Some(150)).unwrap();
//! assert_eq!(plan.retained_ids, vec!["m1"]);
//! ```

use std::cmp::Reverse;
use std::collections::{BTreeMap, BinaryHeap, HashMap, VecDeque};

use serde::{Deserialize, Serialize};
use thiserror::Error;

const PICARD_BISECT_ITERS: usize = 28;
const DENSITY_EPS: f64 = 1e-13;
const FLOW_EPS: f64 = 1e-12;
const SNAP_KANTOR: &[u8; 4] = b"KT02";

/// Errors returned by `kantor` constructors, compilation, and memory compaction routines.
#[derive(Debug, Clone, PartialEq, Error)]
pub enum KantorError {
    #[error("atom id must be non-empty")]
    /// An atom or memory entry id is empty or whitespace only.
    EmptyAtomId,
    #[error("duplicate atom id: '{0}'")]
    /// Two atoms or memory entries share the given id.
    DuplicateAtomId(String),
    #[error("invalid tokens for '{id}': {tokens} (must be > 0)")]
    /// An atom or memory entry has a zero token count.
    InvalidAtomTokens {
        /// Id of the rejected atom or entry.
        id: String,
        /// The rejected token count.
        tokens: usize,
    },
    #[error("invalid expected_gain for atom '{id}': {value} (must be finite and >= 0)")]
    /// An atom's expected gain is not finite or is negative.
    InvalidExpectedGain {
        /// Id of the rejected atom.
        id: String,
        /// The rejected expected gain.
        value: f64,
    },
    #[error("invalid branching_factor for atom '{id}': {value} (must be finite and > 0)")]
    /// An atom's branching factor is not finite or not positive.
    InvalidBranchingFactor {
        /// Id of the rejected atom.
        id: String,
        /// The rejected branching factor.
        value: f64,
    },
    #[error("missing dependency '{dependency}' referenced by atom '{atom}'")]
    /// An atom depends on an id that is not among the candidates.
    MissingDependency {
        /// Id of the atom that declares the dependency.
        atom: String,
        /// The dependency id that could not be found.
        dependency: String,
    },
    #[error("cyclic dependency detected involving atom '{0}'")]
    /// The dependency graph contains a cycle through the given atom.
    CyclicDependency(String),
    #[error("invalid shadow_price: {0} (must be finite and > 0)")]
    /// The shadow price is not finite or not positive.
    InvalidShadowPrice(f64),
    #[error("invalid cache_discount: {0} (must be finite and in (0, 1])")]
    /// The cache discount is not finite or lies outside `(0, 1]`.
    InvalidCacheDiscount(f64),
    #[error("invalid untrusted_surcharge: {0} (must be finite and >= 1.0)")]
    /// The untrusted surcharge is not finite or is below `1.0`.
    InvalidUntrustedSurcharge(f64),
    #[error("invalid rot_threshold: {0} (must be > 0 when set)")]
    /// The context-rot threshold was set to zero.
    InvalidRotThreshold(usize),
    #[error("invalid rot_rate: {0} (must be finite and >= 0)")]
    /// The context-rot rate is not finite or is negative.
    InvalidRotRate(f64),
    #[error("invalid write/memory parameters: {0}")]
    /// A memory write or compaction parameter is out of range; the message names it.
    InvalidWriteParams(&'static str),
    #[error("invalid overlap penalty: {0}")]
    /// An [`OverlapPenalty`] failed validation; the message says why.
    InvalidOverlapPenalty(&'static str),
    #[error("overlap penalty references unknown atom '{0}'")]
    /// An overlap penalty names an atom id that is not among the candidates.
    UnknownOverlapAtom(String),
    #[error("invalid or corrupted binary snapshot: {0}")]
    /// A byte snapshot could not be decoded; the message says why.
    InvalidSnapshot(&'static str),
}

/// Source provenance / trust classification of a [`ContextAtom`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum TrustTier {
    /// Trusted context, such as a system root; no surcharge.
    Trusted,
    /// Internal context; no surcharge.
    Internal,
    /// External content, such as web results, priced with the untrusted surcharge.
    ExternalUntrusted,
}

/// Reason an unselected [`ContextAtom`] was excluded from [`CompiledPacket`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum DropReason {
    /// The atom's adjusted gain did not cover its closure's cost at the shadow price.
    BelowShadowPrice,
    /// The atom is selected when context rot is ignored but not once rot decay applies.
    ContextRot,
    /// The atom passed the shadow-price test but did not fit the token budget.
    BudgetExceeded,
    /// The atom was selected by a penalty-free run of the
    /// overlap greedy at the same shadow price but not by the
    /// real run: its exclusion is attributed to the overlap
    /// penalties. The attribution is at the level of the run,
    /// not of an individual penalty: an atom can carry this
    /// label because its closure-mates were penalty-excluded,
    /// or because a dependent the penalty-free run packed
    /// would have dragged it in as an ancestor, without the
    /// atom itself touching any penalty. Only the overlap
    /// compiler assigns this reason.
    Redundant,
}

/// Pairwise submodular information overlap penalty `-penalty * x_a * x_b` (`penalty >= 0`)
/// applied when near-duplicate retrieval chunks `atom_a` and `atom_b` are co-selected.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct OverlapPenalty {
    /// Id of the first atom in the pair.
    pub atom_a: String,
    /// Id of the second atom in the pair.
    pub atom_b: String,
    /// Utility subtracted when both atoms are selected (`>= 0`).
    pub penalty: f64,
}

impl OverlapPenalty {
    /// Construct and validate an [`OverlapPenalty`].
    pub fn new(
        atom_a: impl Into<String>,
        atom_b: impl Into<String>,
        penalty: f64,
    ) -> Result<Self, KantorError> {
        let atom_a = atom_a.into();
        let atom_b = atom_b.into();
        if atom_a.trim().is_empty() || atom_b.trim().is_empty() {
            return Err(KantorError::InvalidOverlapPenalty(
                "atom_a and atom_b must be non-empty",
            ));
        }
        if atom_a == atom_b {
            return Err(KantorError::InvalidOverlapPenalty(
                "atom_a and atom_b must be distinct",
            ));
        }
        if !penalty.is_finite() || penalty < 0.0 {
            return Err(KantorError::InvalidOverlapPenalty(
                "penalty must be finite and >= 0",
            ));
        }
        Ok(Self {
            atom_a,
            atom_b,
            penalty,
        })
    }
}

/// Candidate context / retrieval unit submitted to [`ContextCompiler::compile`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ContextAtom {
    /// Unique, non-empty atom id.
    pub id: String,
    /// Raw token count (`> 0`).
    pub tokens: usize,
    /// Expected utility before the depth-law adjustment (finite, `>= 0`).
    pub expected_gain: f64,
    /// Graph hop distance from the query, the exponent in the depth law.
    pub hop_depth: u32,
    /// Per-hop branching factor `b` in the depth law `gain / b^d` (finite, `> 0`).
    pub branching_factor: f64,
    /// Optional KV-cache prefix group this atom belongs to.
    pub cache_prefix_group: Option<String>,
    /// Whether the atom is a cached prefix, priced at the cache discount.
    pub is_cached_prefix: bool,
    /// Source trust tier; `ExternalUntrusted` atoms pay the untrusted surcharge.
    pub trust_tier: TrustTier,
    /// Ids of atoms that must be selected whenever this atom is.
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
    /// Selected atom ids in emission order.
    pub selected_ids: Vec<String>,
    /// Every unselected atom id with the reason it was dropped.
    pub dropped: BTreeMap<String, DropReason>,
    /// Sum of raw token counts over the selected atoms.
    pub raw_tokens: usize,
    /// Sum of effective (cache-discounted, surcharged) token costs over the selected atoms.
    pub effective_tokens: f64,
    /// Tokens saved by the cache discount on selected cached-prefix atoms.
    pub cache_savings_tokens: f64,
    /// Total depth-law adjusted gain of the selection, with rot decay when enabled.
    pub total_utility: f64,
    /// Shadow price in effect: the configured price, or the searched multiplier when a token budget binds.
    pub implied_lambda: f64,
}

/// Output of [`ContextCompiler::should_write`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct WriteDecision {
    /// Whether `net_value > 0`.
    pub approved: bool,
    /// Discounted present value of the expected future reads.
    pub pv_reads: f64,
    /// Shadow price times the write's token count.
    pub write_cost: f64,
    /// `pv_reads - write_cost`.
    pub net_value: f64,
}

/// Candidate long-term memory entry evaluated by [`ContextCompiler::compact_memory`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct MemoryEntry {
    /// Unique, non-empty entry id.
    pub id: String,
    /// Token count the entry occupies (`> 0`).
    pub tokens: usize,
    /// Expected number of future reads (finite, `>= 0`).
    pub expected_reads: f64,
    /// Utility per read (finite, `>= 0`).
    pub gain_per_read: f64,
    /// Per-read discount rate in `[0, 1]`.
    pub decay_rate: f64,
}

impl MemoryEntry {
    /// Construct and validate a [`MemoryEntry`].
    pub fn new(
        id: impl Into<String>,
        tokens: usize,
        expected_reads: f64,
        gain_per_read: f64,
        decay_rate: f64,
    ) -> Result<Self, KantorError> {
        let id = id.into();
        if id.trim().is_empty() {
            return Err(KantorError::EmptyAtomId);
        }
        if tokens == 0 {
            return Err(KantorError::InvalidAtomTokens { id, tokens });
        }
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
        Ok(Self {
            id,
            tokens,
            expected_reads,
            gain_per_read,
            decay_rate,
        })
    }
}

/// Output of [`ContextCompiler::compact_memory`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CompactionPlan {
    /// Ids of entries kept, in input order.
    pub retained_ids: Vec<String>,
    /// Ids of entries evicted, in input order.
    pub evicted_ids: Vec<String>,
    /// Tokens used by the retained entries.
    pub used_tokens: usize,
    /// Sum of read present values over the retained entries.
    pub total_pv_reads: f64,
    /// Sum of `pv - shadow_price * tokens` over the retained entries.
    pub total_net_value: f64,
    /// The shadow price, raised to the highest value density among entries that did not fit the capacity.
    pub implied_lambda: f64,
}

// ---------------------------------------------------------------------------
// Exact Dinic s-t Max-Flow / Min-Cut Solver for Picard (1976) Project Closure
// ---------------------------------------------------------------------------
#[derive(Clone, Copy)]
struct FlowEdge {
    to: usize,
    rev: usize,
    cap: f64,
}

struct Dinic {
    adj: Vec<Vec<FlowEdge>>,
    level: Vec<i32>,
    ptr: Vec<usize>,
}

impl Dinic {
    fn new(n_verts: usize) -> Self {
        Self {
            adj: vec![Vec::new(); n_verts],
            level: vec![-1; n_verts],
            ptr: vec![0; n_verts],
        }
    }

    fn add_edge(&mut self, from: usize, to: usize, cap: f64) {
        let from_rev = self.adj[to].len();
        let to_rev = self.adj[from].len();
        self.adj[from].push(FlowEdge {
            to,
            rev: from_rev,
            cap,
        });
        self.adj[to].push(FlowEdge {
            to: from,
            rev: to_rev,
            cap: 0.0,
        });
    }

    fn bfs(&mut self, s: usize, t: usize) -> bool {
        self.level.fill(-1);
        self.level[s] = 0;
        let mut q = VecDeque::with_capacity(self.adj.len());
        q.push_back(s);
        while let Some(u) = q.pop_front() {
            let next_lvl = self.level[u] + 1;
            for e in &self.adj[u] {
                if e.cap > FLOW_EPS && self.level[e.to] < 0 {
                    self.level[e.to] = next_lvl;
                    q.push_back(e.to);
                }
            }
        }
        self.level[t] >= 0
    }

    fn dfs(&mut self, u: usize, t: usize, pushed: f64) -> f64 {
        if pushed <= FLOW_EPS || u == t {
            return pushed;
        }
        let n_edges = self.adj[u].len();
        while self.ptr[u] < n_edges {
            let idx = self.ptr[u];
            let e = self.adj[u][idx];
            if e.cap > FLOW_EPS && self.level[e.to] == self.level[u] + 1 {
                let tr = self.dfs(e.to, t, pushed.min(e.cap));
                if tr > FLOW_EPS {
                    self.adj[u][idx].cap -= tr;
                    self.adj[e.to][e.rev].cap += tr;
                    return tr;
                }
            }
            self.ptr[u] += 1;
        }
        0.0
    }

    fn reachable_from(&self, s: usize, n_atoms: usize) -> Vec<bool> {
        let mut vis = vec![false; self.adj.len()];
        let mut q = VecDeque::new();
        vis[s] = true;
        q.push_back(s);
        while let Some(u) = q.pop_front() {
            for e in &self.adj[u] {
                if e.cap > FLOW_EPS && !vis[e.to] {
                    vis[e.to] = true;
                    q.push_back(e.to);
                }
            }
        }
        vis.truncate(n_atoms);
        vis
    }

    fn solve_source_side(&mut self, s: usize, t: usize, n_atoms: usize) -> Vec<bool> {
        while self.bfs(s, t) {
            self.ptr.fill(0);
            loop {
                let pushed = self.dfs(s, t, f64::INFINITY);
                if pushed <= FLOW_EPS {
                    break;
                }
            }
        }
        self.reachable_from(s, n_atoms)
    }
}

#[derive(Debug, Clone)]
struct SelectionRun {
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
    descendants_of: Vec<Vec<usize>>,
    topo_all: Vec<usize>,
    eff_tokens: Vec<f64>,
    adj_gain: Vec<f64>,
}

/// Map an `f64` to a `u64` whose natural order matches the
/// float's total order, for use as a `BinaryHeap` key.
fn ord_key(f: f64) -> u64 {
    let b = f.to_bits();
    if b & (1 << 63) != 0 {
        !b
    } else {
        b | (1 << 63)
    }
}

/// Inverse of [`ord_key`].
fn unkey(b: u64) -> f64 {
    if b & (1 << 63) != 0 {
        f64::from_bits(b & !(1 << 63))
    } else {
        f64::from_bits(!b)
    }
}

fn discounted_pv(expected_reads: f64, gain_per_read: f64, decay_rate: f64) -> f64 {
    if expected_reads == 0.0 || gain_per_read == 0.0 {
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
    }
}

/// Shadow-price and Picard-Lagrangian context compiler.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ContextCompiler {
    shadow_price: f64,
    cache_discount: f64,
    untrusted_surcharge: f64,
    rot_threshold: Option<usize>,
    rot_rate: f64,
}

// Test-only counter of `eval_candidate` calls, used by the
// lazy-vs-naive evaluation-count oracle. Thread-local because
// the test harness runs tests in parallel: each test's
// measurement window must count only its own thread's calls.
#[cfg(test)]
thread_local! {
    static EVAL_COUNT: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

#[cfg(test)]
fn eval_count_reset() {
    EVAL_COUNT.with(|c| c.set(0));
}

#[cfg(test)]
fn eval_count_read() -> usize {
    EVAL_COUNT.with(|c| c.get())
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

    /// Shadow price per effective token.
    #[must_use]
    pub const fn shadow_price(&self) -> f64 {
        self.shadow_price
    }

    /// Cost multiplier for cached-prefix atoms, in `(0, 1]`.
    #[must_use]
    pub const fn cache_discount(&self) -> f64 {
        self.cache_discount
    }

    /// Cost multiplier for `ExternalUntrusted` atoms (`>= 1.0`).
    #[must_use]
    pub const fn untrusted_surcharge(&self) -> f64 {
        self.untrusted_surcharge
    }

    /// Context-rot threshold in raw tokens, if rot is enabled.
    #[must_use]
    pub const fn rot_threshold(&self) -> Option<usize> {
        self.rot_threshold
    }

    /// Context-rot decay rate (`>= 0`).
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

    #[inline]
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
            if a.id.trim().is_empty() {
                return Err(KantorError::EmptyAtomId);
            }
            if a.tokens == 0 {
                return Err(KantorError::InvalidAtomTokens {
                    id: a.id.clone(),
                    tokens: a.tokens,
                });
            }
            if !a.expected_gain.is_finite() || a.expected_gain < 0.0 {
                return Err(KantorError::InvalidExpectedGain {
                    id: a.id.clone(),
                    value: a.expected_gain,
                });
            }
            if !a.branching_factor.is_finite() || a.branching_factor <= 0.0 {
                return Err(KantorError::InvalidBranchingFactor {
                    id: a.id.clone(),
                    value: a.branching_factor,
                });
            }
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

        let mut color = vec![0_u8; n];
        for start in 0..n {
            if color[start] == 0 {
                Self::dfs_check_acyclic(start, &deps, &mut color, atoms)?;
            }
        }

        let mut ancestors = vec![Vec::new(); n];
        let mut descendants_of = vec![Vec::new(); n];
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
            for &anc in &ancestors[i] {
                descendants_of[anc].push(i);
            }
        }

        let all_subset: Vec<usize> = (0..n).collect();
        let topo_all = Self::topo_sort_subset(&all_subset, &deps, n);
        let eff_tokens = atoms
            .iter()
            .map(|a| self.effective_atom_tokens(a))
            .collect();
        let adj_gain = atoms.iter().map(Self::adjusted_atom_gain).collect();

        Ok(PreparedGraph {
            atoms,
            deps,
            ancestors,
            descendants_of,
            topo_all,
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

    /// Exact Picard (1976) maximum-weight dependency-closed subset at multiplier `lambda` (unrotted).
    fn picard_closure(graph: &PreparedGraph<'_>, lambda: f64) -> SelectionRun {
        let n = graph.atoms.len();
        let source = n;
        let sink = n + 1;
        let mut dinic = Dinic::new(n + 2);

        let mut inf_cap = 1.0_f64;
        for u in 0..n {
            inf_cap += graph.adj_gain[u] + lambda * graph.eff_tokens[u];
        }

        let mut any_pos = false;
        for u in 0..n {
            // Slight nudge `-DENSITY_EPS` matches >= lambda_threshold convention on exact ties
            let w = graph.adj_gain[u] - (lambda - DENSITY_EPS) * graph.eff_tokens[u];
            if w > FLOW_EPS {
                any_pos = true;
                dinic.add_edge(source, u, w);
            } else if w < -FLOW_EPS {
                dinic.add_edge(u, sink, -w);
            }
            for &v in &graph.deps[u] {
                dinic.add_edge(u, v, inf_cap);
            }
        }

        if !any_pos {
            return SelectionRun {
                selected: vec![false; n],
                raw_tokens: 0,
                effective_tokens: 0.0,
                total_utility: 0.0,
            };
        }

        let selected = dinic.solve_source_side(source, sink, n);
        let mut raw = 0_usize;
        let mut eff = 0.0;
        let mut util = 0.0;
        for (u, &is_sel) in selected.iter().enumerate() {
            if is_sel {
                raw += graph.atoms[u].tokens;
                eff += graph.eff_tokens[u];
                util += graph.adj_gain[u];
            }
        }
        SelectionRun {
            selected,
            raw_tokens: raw,
            effective_tokens: eff,
            total_utility: util,
        }
    }

    /// Fast incremental greedy closure packer with `O(1)` amortized ancestor maintenance.
    fn fill_incremental_greedy(
        &self,
        graph: &PreparedGraph<'_>,
        seed: SelectionRun,
        lambda_threshold: f64,
        hard_budget: Option<usize>,
        enable_rot: bool,
    ) -> SelectionRun {
        let SelectionRun {
            mut selected,
            mut raw_tokens,
            mut effective_tokens,
            mut total_utility,
        } = seed;
        let n = graph.atoms.len();
        let mut rem_raw = vec![0_usize; n];
        let mut rem_eff = vec![0.0_f64; n];
        let mut rem_gain = vec![0.0_f64; n];

        for i in 0..n {
            if !selected[i] {
                for &anc in &graph.ancestors[i] {
                    if !selected[anc] {
                        rem_raw[i] += graph.atoms[anc].tokens;
                        rem_eff[i] += graph.eff_tokens[anc];
                        rem_gain[i] += graph.adj_gain[anc];
                    }
                }
            }
        }

        loop {
            let m_rot = self.rot_multiplier(raw_tokens, enable_rot);
            let mut best_target: Option<(usize, f64, usize, f64, f64)> = None;

            for i in 0..n {
                if selected[i] || rem_eff[i] <= 0.0 {
                    continue;
                }
                let c_raw = rem_raw[i];
                if let Some(budget) = hard_budget {
                    if raw_tokens + c_raw > budget {
                        continue;
                    }
                }
                let c_eff = rem_eff[i];
                let c_gain = rem_gain[i] * m_rot;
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

            // Mark newly selected ancestors and decrement all of their unselected descendants in O(deg).
            for &anc in &graph.ancestors[winner] {
                if !selected[anc] {
                    selected[anc] = true;
                    let tok_a = graph.atoms[anc].tokens;
                    let eff_a = graph.eff_tokens[anc];
                    let gain_a = graph.adj_gain[anc];
                    for &desc in &graph.descendants_of[anc] {
                        if !selected[desc] {
                            rem_raw[desc] = rem_raw[desc].saturating_sub(tok_a);
                            rem_eff[desc] = (rem_eff[desc] - eff_a).max(0.0);
                            rem_gain[desc] = (rem_gain[desc] - gain_a).max(0.0);
                        }
                    }
                }
            }
            raw_tokens += c_raw;
            effective_tokens += c_eff;
            total_utility += c_gain;
        }

        SelectionRun {
            selected,
            raw_tokens,
            effective_tokens,
            total_utility,
        }
    }

    /// Solve selection combining exact Picard s-t min-cut on the unrotted prefix with incremental residual packing.
    fn solve_selection(
        &self,
        graph: &PreparedGraph<'_>,
        base_lambda: f64,
        hard_budget: Option<usize>,
        enable_rot: bool,
    ) -> (SelectionRun, f64) {
        let n = graph.atoms.len();
        let unrotted_cap: Option<usize> = match (hard_budget, self.rot_threshold, enable_rot) {
            (Some(b), Some(t_rot), true) if self.rot_rate > 0.0 => Some(b.min(t_rot)),
            (Some(b), _, _) => Some(b),
            (None, Some(t_rot), true) if self.rot_rate > 0.0 => Some(t_rot),
            _ => None,
        };

        let base_run = Self::picard_closure(graph, base_lambda);
        let base_raw = base_run.raw_tokens;

        let (core_run, mut implied_lambda) = match unrotted_cap {
            None => (base_run, base_lambda),
            Some(cap) if base_raw <= cap => (base_run, base_lambda),
            Some(cap) => {
                // Parametric Picard min-cut bisection to find tightest lambda* >= base_lambda fitting <= cap.
                let mut max_single_rho = base_lambda;
                for i in 0..n {
                    let r = graph.adj_gain[i] / graph.eff_tokens[i];
                    if r > max_single_rho {
                        max_single_rho = r;
                    }
                }
                let mut lo = base_lambda;
                let mut hi = max_single_rho + 1.0;
                let mut best_fit = SelectionRun {
                    selected: vec![false; n],
                    raw_tokens: 0,
                    effective_tokens: 0.0,
                    total_utility: 0.0,
                };
                for _ in 0..PICARD_BISECT_ITERS {
                    let mid = 0.5 * (lo + hi);
                    let probe = Self::picard_closure(graph, mid);
                    if probe.raw_tokens <= cap {
                        hi = mid;
                        best_fit = probe;
                    } else {
                        lo = mid;
                    }
                }
                (best_fit, hi)
            }
        };

        // Pack any remaining budget / post-rot-threshold slack incrementally.
        let run =
            self.fill_incremental_greedy(graph, core_run, base_lambda, hard_budget, enable_rot);

        // If hard_budget did not actually bind (e.g. only rot_threshold capped the Picard core),
        // implied_lambda stays at base_lambda.
        if hard_budget.is_none() {
            implied_lambda = base_lambda;
        } else if let Some(b) = hard_budget {
            if base_raw <= b && (!enable_rot || self.rot_threshold.is_none()) {
                implied_lambda = base_lambda;
            }
        }

        // Recompute exact sequential total_utility in final emission order when rot is active
        // so utility reflects cached-prefix-first emission order.
        if enable_rot && self.rot_rate > 0.0 && self.rot_threshold.is_some() {
            let ordered_indices = Self::order_selected_indices(graph, &run.selected);
            let mut cum_raw = 0_usize;
            let mut seq_util = 0.0;
            for idx in ordered_indices {
                let m_rot = self.rot_multiplier(cum_raw, true);
                seq_util += graph.adj_gain[idx] * m_rot;
                cum_raw += graph.atoms[idx].tokens;
            }
            return (
                SelectionRun {
                    selected: run.selected,
                    raw_tokens: run.raw_tokens,
                    effective_tokens: run.effective_tokens,
                    total_utility: seq_util,
                },
                implied_lambda,
            );
        }

        (run, implied_lambda)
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

    fn order_selected_indices(graph: &PreparedGraph<'_>, selected: &[bool]) -> Vec<usize> {
        let n = graph.atoms.len();
        let mut group_order: Vec<Option<&str>> = Vec::new();
        let mut group_members: HashMap<Option<&str>, Vec<usize>> = HashMap::new();
        let mut uncached_members: Vec<usize> = Vec::new();

        for (idx, atom) in graph.atoms.iter().enumerate() {
            if !selected[idx] {
                continue;
            }
            if atom.is_cached_prefix {
                let key = atom.cache_prefix_group.as_deref();
                if !group_members.contains_key(&key) {
                    group_order.push(key);
                }
                group_members.entry(key).or_default().push(idx);
            } else {
                uncached_members.push(idx);
            }
        }

        let mut out = Vec::new();
        for key in group_order {
            if let Some(members) = group_members.get(&key) {
                out.extend(Self::topo_sort_subset(members, &graph.deps, n));
            }
        }
        out.extend(Self::topo_sort_subset(&uncached_members, &graph.deps, n));

        // Safety check: if an uncached ancestor is depended upon by a cached atom, fall back to global topo
        let mut emitted = vec![false; n];
        let mut valid_prefix_split = true;
        'outer: for &u in &out {
            for &d in &graph.deps[u] {
                if selected[d] && !emitted[d] {
                    valid_prefix_split = false;
                    break 'outer;
                }
            }
            emitted[u] = true;
        }
        if !valid_prefix_split {
            return graph
                .topo_all
                .iter()
                .copied()
                .filter(|&u| selected[u])
                .collect();
        }
        out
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
        let (unconstrained, _) = self.solve_selection(&graph, self.shadow_price, None, true);
        let need_unrotted = self.rot_rate > 0.0 && self.rot_threshold.is_some();
        let unrotted_sel = if need_unrotted {
            Self::picard_closure(&graph, self.shadow_price).selected
        } else {
            unconstrained.selected.clone()
        };

        let (final_run, implied_lambda) = match budget_tokens {
            None => (unconstrained.clone(), self.shadow_price),
            Some(budget) if unconstrained.raw_tokens <= budget => {
                (unconstrained.clone(), self.shadow_price)
            }
            Some(budget) => self.solve_selection(&graph, self.shadow_price, Some(budget), true),
        };

        let ordered_indices = Self::order_selected_indices(&graph, &final_run.selected);
        let selected_ids: Vec<String> = ordered_indices
            .into_iter()
            .map(|idx| atoms[idx].id.clone())
            .collect();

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
                } else if unrotted_sel[idx] {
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

    /// Compile multiple independent workloads in a single batch call.
    pub fn compile_batch(
        &self,
        workloads: &[Vec<ContextAtom>],
        budget_tokens: Option<usize>,
    ) -> Result<Vec<CompiledPacket>, KantorError> {
        let mut out = Vec::with_capacity(workloads.len());
        for atoms in workloads {
            out.push(self.compile(atoms, budget_tokens)?);
        }
        Ok(out)
    }

    /// Evaluate candidate `i`'s marginal closure density against
    /// the current selection: the density of adding `i`'s still
    /// unselected ancestors, net of overlap penalties against the
    /// selected set and within the closure itself. Returns
    /// `(rho, closure_raw_tokens, closure_effective_tokens)`, or
    /// `None` when the candidate cannot be taken this round (its
    /// effective closure is empty, or the closure would exceed the
    /// hard budget). Shared by the naive and lazy greedy scans so
    /// both price every candidate with identical arithmetic.
    #[allow(clippy::too_many_arguments)]
    fn eval_candidate(
        graph: &PreparedGraph<'_>,
        overlap_adj: &[Vec<(usize, f64)>],
        selected: &[bool],
        in_closure: &mut [bool],
        i: usize,
        m_rot: f64,
        hard_budget: Option<usize>,
        raw_tokens: usize,
    ) -> Option<(f64, usize, f64)> {
        #[cfg(test)]
        EVAL_COUNT.with(|c| c.set(c.get() + 1));
        let mut c_raw = 0_usize;
        let mut c_eff = 0.0_f64;
        let mut base_gain = 0.0_f64;
        for &anc in &graph.ancestors[i] {
            if !selected[anc] {
                in_closure[anc] = true;
                c_raw = c_raw.saturating_add(graph.atoms[anc].tokens);
                c_eff += graph.eff_tokens[anc];
                base_gain += graph.adj_gain[anc];
            }
        }
        let feasible = c_eff > 0.0 && hard_budget.is_none_or(|budget| raw_tokens + c_raw <= budget);
        if !feasible {
            for &anc in &graph.ancestors[i] {
                in_closure[anc] = false;
            }
            return None;
        }
        let mut ov_loss = 0.0_f64;
        for &anc in &graph.ancestors[i] {
            if in_closure[anc] {
                for &(nbr, pen) in &overlap_adj[anc] {
                    if selected[nbr] || (in_closure[nbr] && anc < nbr) {
                        ov_loss += pen;
                    }
                }
            }
        }
        for &anc in &graph.ancestors[i] {
            in_closure[anc] = false;
        }
        let c_gain = base_gain * m_rot - ov_loss;
        Some((c_gain / c_eff, c_raw, c_eff))
    }

    /// Recompute a finished run's utility from its selected set
    /// (rot-weighted gains minus co-selected overlap penalties)
    /// and package it. Shared by both greedy implementations so
    /// their accounting cannot drift.
    #[allow(clippy::too_many_arguments)]
    fn finish_run(
        &self,
        graph: &PreparedGraph<'_>,
        overlap_adj: &[Vec<(usize, f64)>],
        selected: Vec<bool>,
        raw_tokens: usize,
        effective_tokens: f64,
        enable_rot: bool,
    ) -> SelectionRun {
        let ordered = Self::order_selected_indices(graph, &selected);
        let mut cum_raw = 0_usize;
        let mut util = 0.0_f64;
        for &u in &ordered {
            let m_rot = self.rot_multiplier(cum_raw, enable_rot);
            util += graph.adj_gain[u] * m_rot;
            cum_raw += graph.atoms[u].tokens;
            for &(v, pen) in &overlap_adj[u] {
                if selected[v] && u < v {
                    util -= pen;
                }
            }
        }

        SelectionRun {
            selected,
            raw_tokens,
            effective_tokens,
            total_utility: util,
        }
    }

    /// The naive overlap greedy: a full rescan of every unselected
    /// candidate in every round. Kept as the reference
    /// implementation the lazy compiler is oracle-tested against;
    /// test builds only.
    #[cfg(test)]
    fn run_submodular_greedy_naive(
        &self,
        graph: &PreparedGraph<'_>,
        overlap_adj: &[Vec<(usize, f64)>],
        seed: SelectionRun,
        lambda_threshold: f64,
        hard_budget: Option<usize>,
        enable_rot: bool,
    ) -> SelectionRun {
        let n = graph.atoms.len();
        let mut selected = seed.selected;
        let mut raw_tokens = seed.raw_tokens;
        let mut effective_tokens = seed.effective_tokens;
        let mut in_closure = vec![false; n];

        loop {
            let m_rot = self.rot_multiplier(raw_tokens, enable_rot);
            let mut best_target: Option<(usize, f64, usize, f64)> = None;

            for i in 0..n {
                if selected[i] {
                    continue;
                }
                let Some((rho, c_raw, c_eff)) = Self::eval_candidate(
                    graph,
                    overlap_adj,
                    &selected,
                    &mut in_closure,
                    i,
                    m_rot,
                    hard_budget,
                    raw_tokens,
                ) else {
                    continue;
                };
                if rho + DENSITY_EPS < lambda_threshold {
                    continue;
                }
                match best_target {
                    None => best_target = Some((i, rho, c_raw, c_eff)),
                    Some((_, best_rho, _, _)) => {
                        if rho > best_rho + DENSITY_EPS {
                            best_target = Some((i, rho, c_raw, c_eff));
                        }
                    }
                }
            }

            let Some((winner, _, c_raw, c_eff)) = best_target else {
                break;
            };
            for &anc in &graph.ancestors[winner] {
                selected[anc] = true;
            }
            raw_tokens += c_raw;
            effective_tokens += c_eff;
        }

        self.finish_run(
            graph,
            overlap_adj,
            selected,
            raw_tokens,
            effective_tokens,
            enable_rot,
        )
    }

    #[allow(clippy::too_many_arguments)]
    fn run_submodular_greedy(
        &self,
        graph: &PreparedGraph<'_>,
        overlap_adj: &[Vec<(usize, f64)>],
        seed: SelectionRun,
        lambda_threshold: f64,
        hard_budget: Option<usize>,
        enable_rot: bool,
    ) -> SelectionRun {
        let n = graph.atoms.len();
        let mut selected = seed.selected;
        let mut raw_tokens = seed.raw_tokens;
        let mut effective_tokens = seed.effective_tokens;
        let mut in_closure = vec![false; n];

        // Minoux lazy greedy. Every candidate carries a heap key
        // that upper-bounds its current marginal density:
        //
        // * The static bound is the best single-atom density in the
        //   candidate's closure. A closure's density is an
        //   effective-token-weighted average of its atoms'
        //   densities, and overlap loss and the rot multiplier
        //   (<= 1, non-increasing) only push the true density down,
        //   so no future density can exceed it.
        // * A density freshly evaluated in an earlier round stays a
        //   valid bound while the candidate's closure is unchanged
        //   (the `anc_sel` stamp still matches): with the same
        //   closure, density can only fall as the selected set
        //   grows. When a closure atom is selected, the key reverts
        //   to the static bound *eagerly*, at the moment the winner
        //   is applied: a shrunken closure can be denser than the
        //   stale key, and the heap order (hence the stop rule)
        //   trusts every live key, not only the one at the top.
        //
        // A round pops candidates in bound order and stops as soon
        // as the best freshly evaluated density beats every
        // unevaluated bound by more than the density epsilon, which
        // is exactly the naive scan's winner under its own
        // replacement rule, up to candidates whose densities agree
        // within that epsilon. The equivalence is stated for finite
        // densities: a candidate whose density is NaN (adjusted
        // gain and effective tokens both overflowing to +inf)
        // fails every comparison here and is treated as
        // ineligible, where the old scan accidentally selected it.
        let mut anc_sel: Vec<usize> = graph
            .ancestors
            .iter()
            .map(|ancs| ancs.iter().filter(|&&a| selected[a]).count())
            .collect();
        let bound: Vec<f64> = graph
            .ancestors
            .iter()
            .map(|ancs| {
                ancs.iter().fold(0.0_f64, |b, &a| {
                    let e = graph.eff_tokens[a];
                    let r = if e > 0.0 {
                        graph.adj_gain[a] / e
                    } else if graph.adj_gain[a] > 0.0 {
                        f64::INFINITY
                    } else {
                        0.0
                    };
                    b.max(r)
                })
            })
            .collect();
        let mut key = bound.clone();
        let mut key_stamp = anc_sel.clone();
        let mut key_fresh = vec![false; n];
        let mut version = vec![0_u64; n];
        let mut heap: BinaryHeap<(u64, Reverse<usize>, u64)> = BinaryHeap::new();
        for i in 0..n {
            if !selected[i] {
                heap.push((ord_key(key[i]), Reverse(i), version[i]));
            }
        }
        let mut memo: Vec<Option<f64>> = vec![None; n];

        loop {
            let m_rot = self.rot_multiplier(raw_tokens, enable_rot);
            let mut best: Option<(usize, f64, usize, f64)> = None;
            let mut deferred: Vec<usize> = Vec::new();

            loop {
                // Resolve the heap top to a live entry whose key is
                // still a valid bound, discarding stale entries.
                let top_bound = loop {
                    match heap.peek() {
                        None => break None,
                        Some(&(bits, Reverse(i), v)) => {
                            if v != version[i] || selected[i] {
                                heap.pop();
                                continue;
                            }
                            if key_fresh[i] && key_stamp[i] != anc_sel[i] {
                                key[i] = bound[i];
                                key_fresh[i] = false;
                                version[i] += 1;
                                heap.pop();
                                heap.push((ord_key(key[i]), Reverse(i), version[i]));
                                continue;
                            }
                            break Some(unkey(bits));
                        }
                    }
                };
                let Some(top_bound) = top_bound else { break };
                if let Some((_, best_rho, _, _)) = best {
                    if top_bound <= best_rho + DENSITY_EPS {
                        break;
                    }
                } else if top_bound + DENSITY_EPS < lambda_threshold {
                    break;
                }
                let (_, Reverse(i), _) = heap.pop().expect("heap top resolved above");
                memo[i] = None;
                if let Some((rho, c_raw, c_eff)) = Self::eval_candidate(
                    graph,
                    overlap_adj,
                    &selected,
                    &mut in_closure,
                    i,
                    m_rot,
                    hard_budget,
                    raw_tokens,
                ) {
                    memo[i] = Some(rho);
                    if rho + DENSITY_EPS >= lambda_threshold {
                        let replace = match best {
                            None => true,
                            Some((_, best_rho, _, _)) => rho > best_rho + DENSITY_EPS,
                        };
                        if replace {
                            if let Some((prev, _, _, _)) = best {
                                deferred.push(prev);
                            }
                            best = Some((i, rho, c_raw, c_eff));
                        } else {
                            deferred.push(i);
                        }
                    } else {
                        deferred.push(i);
                    }
                } else {
                    deferred.push(i);
                }
            }

            // Reinsert the round's losers. A fresh density becomes
            // the candidate's key, stamped with the closure state
            // it was evaluated under (the winner is applied after
            // this, so stamps still describe the evaluation state).
            for &i in &deferred {
                if let Some(rho) = memo[i] {
                    key[i] = rho;
                    key_fresh[i] = true;
                    key_stamp[i] = anc_sel[i];
                }
                version[i] += 1;
                heap.push((ord_key(key[i]), Reverse(i), version[i]));
            }

            let Some((winner, _, c_raw, c_eff)) = best else {
                // No winner: every remaining candidate is either
                // evaluated and ineligible under the current
                // selection (which will never change again) or
                // bounded below the threshold for good.
                break;
            };
            for &anc in &graph.ancestors[winner] {
                if !selected[anc] {
                    selected[anc] = true;
                    for &d in &graph.descendants_of[anc] {
                        anc_sel[d] += 1;
                        // The closure of `d` just shrank, so a
                        // fresh density keyed under the old stamp
                        // may now *understate* its density (the
                        // surviving closure can be denser). Revert
                        // it to the static bound eagerly: every
                        // live heap key must be a valid upper bound
                        // at all times, because the round's stop
                        // rule trusts the heap order, not just the
                        // entry it happens to peek.
                        if key_fresh[d] {
                            key[d] = bound[d];
                            key_fresh[d] = false;
                            version[d] += 1;
                            heap.push((ord_key(key[d]), Reverse(d), version[d]));
                        }
                    }
                }
            }
            raw_tokens += c_raw;
            effective_tokens += c_eff;
        }

        self.finish_run(
            graph,
            overlap_adj,
            selected,
            raw_tokens,
            effective_tokens,
            enable_rot,
        )
    }

    /// Compile `atoms` with submodular pairwise information overlap penalties (`OverlapPenalty`)
    /// so near-duplicate retrieval chunks are automatically discounted in favor of diverse context.
    pub fn compile_with_overlaps(
        &self,
        atoms: &[ContextAtom],
        overlaps: &[OverlapPenalty],
        budget_tokens: Option<usize>,
    ) -> Result<CompiledPacket, KantorError> {
        if overlaps.is_empty() {
            return self.compile(atoms, budget_tokens);
        }
        if atoms.is_empty() {
            return Err(KantorError::UnknownOverlapAtom(overlaps[0].atom_a.clone()));
        }

        let graph = self.prepare_graph(atoms)?;
        let n = atoms.len();
        let mut id_map = HashMap::with_capacity(n);
        for (i, a) in atoms.iter().enumerate() {
            id_map.insert(a.id.as_str(), i);
        }

        let mut pair_map: BTreeMap<(usize, usize), f64> = BTreeMap::new();
        for ov in overlaps {
            OverlapPenalty::new(&ov.atom_a, &ov.atom_b, ov.penalty)?;
            let Some(&ia) = id_map.get(ov.atom_a.as_str()) else {
                return Err(KantorError::UnknownOverlapAtom(ov.atom_a.clone()));
            };
            let Some(&ib) = id_map.get(ov.atom_b.as_str()) else {
                return Err(KantorError::UnknownOverlapAtom(ov.atom_b.clone()));
            };
            let key = if ia < ib { (ia, ib) } else { (ib, ia) };
            *pair_map.entry(key).or_insert(0.0) += ov.penalty;
        }

        let mut overlap_adj: Vec<Vec<(usize, f64)>> = vec![Vec::new(); n];
        for ((u, v), pen) in pair_map {
            if pen > 0.0 {
                overlap_adj[u].push((v, pen));
                overlap_adj[v].push((u, pen));
            }
        }

        let empty_seed = SelectionRun {
            selected: vec![false; n],
            raw_tokens: 0,
            effective_tokens: 0.0,
            total_utility: 0.0,
        };
        let unconstrained = self.run_submodular_greedy(
            &graph,
            &overlap_adj,
            empty_seed.clone(),
            self.shadow_price,
            None,
            true,
        );
        let unrotted_sel = if self.rot_rate > 0.0 && self.rot_threshold.is_some() {
            self.run_submodular_greedy(
                &graph,
                &overlap_adj,
                empty_seed.clone(),
                self.shadow_price,
                None,
                false,
            )
            .selected
        } else {
            unconstrained.selected.clone()
        };
        // Counterfactual for drop attribution: the same greedy with
        // the overlap penalties zeroed. An atom selected here but
        // excluded by the real run was dropped *because* of its
        // overlaps, which is Redundant, not BelowShadowPrice.
        let no_overlap_adj: Vec<Vec<(usize, f64)>> = vec![Vec::new(); n];
        let nopen_sel = self
            .run_submodular_greedy(
                &graph,
                &no_overlap_adj,
                empty_seed.clone(),
                self.shadow_price,
                None,
                true,
            )
            .selected;

        let (final_run, implied_lambda) = match budget_tokens {
            None => (unconstrained.clone(), self.shadow_price),
            Some(budget) if unconstrained.raw_tokens <= budget => {
                (unconstrained.clone(), self.shadow_price)
            }
            Some(budget) => {
                let mut max_rho = self.shadow_price;
                for i in 0..n {
                    let r = graph.adj_gain[i] / graph.eff_tokens[i];
                    if r > max_rho {
                        max_rho = r;
                    }
                }
                let mut lo = self.shadow_price;
                let mut hi = max_rho + 1.0;
                let mut best_fit = empty_seed.clone();
                for _ in 0..PICARD_BISECT_ITERS {
                    let mid = 0.5 * (lo + hi);
                    let probe = self.run_submodular_greedy(
                        &graph,
                        &overlap_adj,
                        empty_seed.clone(),
                        mid,
                        None,
                        true,
                    );
                    if probe.raw_tokens <= budget {
                        hi = mid;
                        best_fit = probe;
                    } else {
                        lo = mid;
                    }
                }
                let filled = self.run_submodular_greedy(
                    &graph,
                    &overlap_adj,
                    best_fit,
                    self.shadow_price,
                    Some(budget),
                    true,
                );
                (filled, hi)
            }
        };

        let ordered_indices = Self::order_selected_indices(&graph, &final_run.selected);
        let selected_ids: Vec<String> = ordered_indices
            .into_iter()
            .map(|idx| atoms[idx].id.clone())
            .collect();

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
                } else if unrotted_sel[idx] {
                    DropReason::ContextRot
                } else if let Some(budget) = budget_tokens {
                    let closure_raw: usize =
                        graph.ancestors[idx].iter().map(|&a| atoms[a].tokens).sum();
                    if closure_raw > budget {
                        DropReason::BudgetExceeded
                    } else if nopen_sel[idx] {
                        DropReason::Redundant
                    } else {
                        DropReason::BelowShadowPrice
                    }
                } else if nopen_sel[idx] {
                    DropReason::Redundant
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

        let pv_reads = discounted_pv(expected_reads, gain_per_read, decay_rate);
        let write_cost = self.shadow_price * (write_tokens as f64);
        let net_value = pv_reads - write_cost;
        Ok(WriteDecision {
            approved: net_value > 0.0,
            pv_reads,
            write_cost,
            net_value,
        })
    }

    /// Shadow-priced long-term memory compaction & eviction under an optional token capacity.
    pub fn compact_memory(
        &self,
        entries: &[MemoryEntry],
        capacity_tokens: Option<usize>,
    ) -> Result<CompactionPlan, KantorError> {
        let mut seen = HashMap::with_capacity(entries.len());
        let mut scored: Vec<(usize, f64, f64)> = Vec::with_capacity(entries.len()); // (idx, pv, density)

        for (idx, e) in entries.iter().enumerate() {
            MemoryEntry::new(
                &e.id,
                e.tokens,
                e.expected_reads,
                e.gain_per_read,
                e.decay_rate,
            )?;
            if seen.insert(e.id.as_str(), idx).is_some() {
                return Err(KantorError::DuplicateAtomId(e.id.clone()));
            }
            let pv = discounted_pv(e.expected_reads, e.gain_per_read, e.decay_rate);
            let density = pv / (e.tokens as f64);
            scored.push((idx, pv, density));
        }

        // Rank by PV density DESC, tie-breaking by original index ASC.
        scored.sort_by(|a, b| b.2.total_cmp(&a.2).then_with(|| a.0.cmp(&b.0)));

        let mut keep = vec![false; entries.len()];
        let mut used_tokens = 0_usize;
        let mut total_pv_reads = 0.0;
        let mut total_net_value = 0.0;
        let mut implied_lambda = self.shadow_price;

        for &(idx, pv, density) in &scored {
            if density <= self.shadow_price {
                continue;
            }
            let tok = entries[idx].tokens;
            if let Some(cap) = capacity_tokens {
                if used_tokens + tok > cap {
                    if density > implied_lambda {
                        implied_lambda = density;
                    }
                    continue;
                }
            }
            keep[idx] = true;
            used_tokens += tok;
            total_pv_reads += pv;
            total_net_value += pv - self.shadow_price * (tok as f64);
        }

        let mut retained_ids = Vec::new();
        let mut evicted_ids = Vec::new();
        for (idx, e) in entries.iter().enumerate() {
            if keep[idx] {
                retained_ids.push(e.id.clone());
            } else {
                evicted_ids.push(e.id.clone());
            }
        }

        Ok(CompactionPlan {
            retained_ids,
            evicted_ids,
            used_tokens,
            total_pv_reads,
            total_net_value,
            implied_lambda,
        })
    }

    /// Serialize compiler configuration to deterministic bytes.
    #[must_use]
    pub fn to_bytes(&self) -> Vec<u8> {
        let mut buf = Vec::with_capacity(48);
        buf.extend_from_slice(SNAP_KANTOR);
        buf.extend_from_slice(&self.shadow_price.to_le_bytes());
        buf.extend_from_slice(&self.cache_discount.to_le_bytes());
        buf.extend_from_slice(&self.untrusted_surcharge.to_le_bytes());
        match self.rot_threshold {
            Some(t) => {
                buf.push(1);
                buf.extend_from_slice(&(t as u64).to_le_bytes());
            }
            None => buf.push(0),
        }
        buf.extend_from_slice(&self.rot_rate.to_le_bytes());
        buf
    }

    /// Restore a [`ContextCompiler`] from bytes produced by [`ContextCompiler::to_bytes`].
    pub fn from_bytes(bytes: &[u8]) -> Result<Self, KantorError> {
        if bytes.len() < 29 || &bytes[..4] != SNAP_KANTOR {
            return Err(KantorError::InvalidSnapshot("bad magic header"));
        }
        let rd_f64 = |off: usize| -> f64 {
            let mut a = [0_u8; 8];
            a.copy_from_slice(&bytes[off..off + 8]);
            f64::from_le_bytes(a)
        };
        let shadow_price = rd_f64(4);
        let cache_discount = rd_f64(12);
        let untrusted_surcharge = rd_f64(20);
        let (rot_threshold, pos) = match bytes[28] {
            0 => (None, 29_usize),
            1 => {
                if bytes.len() != 45 {
                    return Err(KantorError::InvalidSnapshot("bad length"));
                }
                let mut a = [0_u8; 8];
                a.copy_from_slice(&bytes[29..37]);
                let v = usize::try_from(u64::from_le_bytes(a))
                    .map_err(|_| KantorError::InvalidSnapshot("usize overflow"))?;
                (Some(v), 37_usize)
            }
            _ => return Err(KantorError::InvalidSnapshot("bad option tag")),
        };
        if bytes.len() != pos + 8 {
            return Err(KantorError::InvalidSnapshot("trailing bytes"));
        }
        let rot_rate = rd_f64(pos);
        Self::new(
            shadow_price,
            cache_discount,
            untrusted_surcharge,
            rot_threshold,
            rot_rate,
        )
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
    fn picard_min_cut_finds_shared_root_multi_leaf_synergy() {
        // Shared root costs 600 tokens with 0 standalone gain.
        // 5 leaves each cost 20 tokens and yield 4.0 gain (shadow_price = 0.02).
        // Single-leaf closure density = 4.0 / 620 = 0.00645 < 0.02 (naive greedy drops everything!).
        // Joint 5-leaf closure density = 20.0 / 700 = 0.02857 > 0.02 (net surplus +6.0!).
        let compiler = ContextCompiler::new(0.02, 0.1, 1.5, None, 0.0).unwrap();
        let mut atoms = vec![ContextAtom::new(
            "shared_schema",
            600,
            0.0,
            0,
            1.0,
            None,
            false,
            TrustTier::Trusted,
            vec![],
        )
        .unwrap()];
        for k in 0..5 {
            atoms.push(
                ContextAtom::new(
                    format!("leaf_{k}"),
                    20,
                    4.0,
                    0,
                    1.0,
                    None,
                    false,
                    TrustTier::Trusted,
                    vec!["shared_schema".into()],
                )
                .unwrap(),
            );
        }

        let pkt = compiler.compile(&atoms, None).unwrap();
        assert_eq!(pkt.selected_ids.len(), 6);
        assert_eq!(pkt.selected_ids[0], "shared_schema");
        assert_eq!(pkt.raw_tokens, 700);
        assert!((pkt.total_utility - 20.0).abs() < 1e-9);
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

        let pkt_rot = compiler.compile(&atoms, None).unwrap();
        assert_eq!(pkt_rot.selected_ids, vec!["a1", "a2"]);
        assert_eq!(pkt_rot.dropped.get("a3"), Some(&DropReason::ContextRot));

        let pkt_budget = compiler.compile(&atoms, Some(220)).unwrap();
        assert_eq!(pkt_budget.selected_ids, vec!["a1"]);
        assert_eq!(
            pkt_budget.dropped.get("a2"),
            Some(&DropReason::BudgetExceeded)
        );
        assert!(pkt_budget.implied_lambda > compiler.shadow_price());

        let rt = ContextCompiler::from_bytes(&compiler.to_bytes()).unwrap();
        assert_eq!(compiler, rt);
    }

    #[test]
    fn readme_v030_snippet() {
        let compiler = ContextCompiler::new(0.02, 0.1, 1.5, None, 0.0).unwrap();
        let atom = |id: &str, gain: f64| {
            ContextAtom::new(
                id,
                100,
                gain,
                0,
                1.0,
                None,
                false,
                TrustTier::Internal,
                vec![],
            )
            .unwrap()
        };
        let atoms = vec![
            atom("chunk_a", 6.0),
            atom("chunk_a_dup", 5.8),
            atom("chunk_b", 4.5),
        ];
        let overlaps = vec![OverlapPenalty::new("chunk_a", "chunk_a_dup", 4.8).unwrap()];
        let pkt = compiler
            .compile_with_overlaps(&atoms, &overlaps, Some(200))
            .unwrap();
        assert!(!pkt.selected_ids.contains(&"chunk_a_dup".to_owned()));
    }

    struct SplitMix(u64);

    impl SplitMix {
        fn next(&mut self) -> u64 {
            self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
            let mut z = self.0;
            z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
            z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
            z ^ (z >> 31)
        }

        fn uniform(&mut self) -> f64 {
            (self.next() >> 11) as f64 / (1_u64 << 53) as f64
        }
    }

    /// The lazy Minoux compiler must return the naive scan's exact
    /// selection on generic instances (continuous gains make
    /// density ties a measure-zero event), across shadow prices,
    /// rot on/off, hard budgets, and seeded fills.
    #[test]
    fn lazy_greedy_matches_naive_scan() {
        let mut rng = SplitMix(0x1A27_C001);
        for case in 0..200 {
            let n = 6 + (rng.next() % 30) as usize;
            let mut atoms = Vec::new();
            for i in 0..n {
                let mut deps: Vec<String> = Vec::new();
                if i > 0 && rng.uniform() < 0.35 {
                    deps.push(format!("a{}", rng.next() % i as u64));
                    if rng.uniform() < 0.15 {
                        let d = format!("a{}", rng.next() % i as u64);
                        if !deps.contains(&d) {
                            deps.push(d);
                        }
                    }
                }
                let tier = match i % 3 {
                    0 => TrustTier::Trusted,
                    1 => TrustTier::Internal,
                    _ => TrustTier::ExternalUntrusted,
                };
                atoms.push(
                    ContextAtom::new(
                        format!("a{i}"),
                        20 + (rng.next() % 380) as usize,
                        0.5 + 25.0 * rng.uniform(),
                        (rng.next() % 3) as u32,
                        1.0 + rng.uniform(),
                        None,
                        false,
                        tier,
                        deps,
                    )
                    .unwrap(),
                );
            }
            let mut overlap_adj: Vec<Vec<(usize, f64)>> = vec![Vec::new(); n];
            for a in 0..n {
                for b in (a + 1)..n {
                    if rng.uniform() < 0.18 {
                        let pen = (0.1 + 0.85 * rng.uniform())
                            * atoms[a].expected_gain.min(atoms[b].expected_gain);
                        overlap_adj[a].push((b, pen));
                        overlap_adj[b].push((a, pen));
                    }
                }
            }
            let shadow = [0.005, 0.02, 0.08][case % 3];
            let rot_rate = if case % 2 == 0 { 0.0 } else { 1.5 };
            let compiler = ContextCompiler::new(shadow, 0.1, 1.6, Some(300), rot_rate).unwrap();
            let graph = compiler.prepare_graph(&atoms).unwrap();
            let total_tokens: usize = atoms.iter().map(|a| a.tokens).sum();
            let budget = total_tokens * 2 / 5;
            let empty = SelectionRun {
                selected: vec![false; n],
                raw_tokens: 0,
                effective_tokens: 0.0,
                total_utility: 0.0,
            };
            let configs: Vec<(f64, Option<usize>, bool)> = vec![
                (shadow, None, true),
                (shadow * 3.0, None, false),
                (0.0, Some(budget), true),
            ];
            for (lambda, hard_budget, enable_rot) in configs {
                let naive = compiler.run_submodular_greedy_naive(
                    &graph,
                    &overlap_adj,
                    empty.clone(),
                    lambda,
                    hard_budget,
                    enable_rot,
                );
                let lazy = compiler.run_submodular_greedy(
                    &graph,
                    &overlap_adj,
                    empty.clone(),
                    lambda,
                    hard_budget,
                    enable_rot,
                );
                assert_eq!(lazy.selected, naive.selected, "case {case} selected");
                assert_eq!(lazy.raw_tokens, naive.raw_tokens, "case {case} raw");
                assert!(
                    (lazy.total_utility - naive.total_utility).abs() < 1e-9,
                    "case {case} utility {} vs {}",
                    lazy.total_utility,
                    naive.total_utility
                );
                // Seeded fill from each run's own result.
                let naive_fill = compiler.run_submodular_greedy_naive(
                    &graph,
                    &overlap_adj,
                    naive.clone(),
                    shadow,
                    Some(budget),
                    true,
                );
                let lazy_fill = compiler.run_submodular_greedy(
                    &graph,
                    &overlap_adj,
                    lazy.clone(),
                    shadow,
                    Some(budget),
                    true,
                );
                assert_eq!(
                    lazy_fill.selected, naive_fill.selected,
                    "case {case} fill selected"
                );
            }
        }
    }

    /// The canonical tie case: exact duplicate chunks under a
    /// heavy mutual penalty. Either copy may win the tie, but
    /// exactly one is packed and the utility is identical.
    #[test]
    fn lazy_greedy_duplicate_tie_packs_one_copy() {
        let mut atoms = vec![ContextAtom::new(
            "src",
            200,
            2.0,
            0,
            1.0,
            None,
            false,
            TrustTier::Trusted,
            vec![],
        )
        .unwrap()];
        for k in 0..6 {
            atoms.push(
                ContextAtom::new(
                    format!("chunk{k}"),
                    200,
                    5.0,
                    0,
                    1.0,
                    None,
                    false,
                    TrustTier::Trusted,
                    vec!["src".to_string()],
                )
                .unwrap(),
            );
        }
        atoms.push(
            ContextAtom::new(
                "filler_hi",
                100,
                3.0,
                0,
                1.0,
                None,
                false,
                TrustTier::Trusted,
                vec![],
            )
            .unwrap(),
        );
        atoms.push(
            ContextAtom::new(
                "filler_lo",
                100,
                0.5,
                0,
                1.0,
                None,
                false,
                TrustTier::Trusted,
                vec![],
            )
            .unwrap(),
        );
        let n = atoms.len();
        let mut overlap_adj: Vec<Vec<(usize, f64)>> = vec![Vec::new(); n];
        for a in 1..7 {
            for b in (a + 1)..7 {
                overlap_adj[a].push((b, 4.5));
                overlap_adj[b].push((a, 4.5));
            }
        }
        let compiler = ContextCompiler::new(0.01, 0.1, 1.6, Some(300), 0.0).unwrap();
        let graph = compiler.prepare_graph(&atoms).unwrap();
        let empty = SelectionRun {
            selected: vec![false; n],
            raw_tokens: 0,
            effective_tokens: 0.0,
            total_utility: 0.0,
        };
        let naive = compiler.run_submodular_greedy_naive(
            &graph,
            &overlap_adj,
            empty.clone(),
            0.01,
            None,
            true,
        );
        let lazy = compiler.run_submodular_greedy(&graph, &overlap_adj, empty, 0.01, None, true);
        for run in [&naive, &lazy] {
            let chunks = (1..7).filter(|&k| run.selected[k]).count();
            assert_eq!(chunks, 1, "exactly one duplicate copy packed");
            assert!(run.selected[0] && run.selected[7] && !run.selected[8]);
            assert!((run.total_utility - 10.0).abs() < 1e-9);
        }
    }

    /// On a bench-shaped corpus (24 clusters of 20 chunks on a
    /// shared source, dense intra-cluster penalties, ~500 atoms),
    /// the lazy compiler must do a small fraction of the naive
    /// scan's candidate evaluations while returning the same
    /// selection. Evaluation counts are machine-independent, so
    /// this pins the algorithmic speedup without a wall clock.
    #[test]
    fn lazy_greedy_evaluation_count_on_bench_corpus() {
        let mut rng = SplitMix(20261201);
        let mut atoms = Vec::new();
        let mut overlap_adj: Vec<Vec<(usize, f64)>> = Vec::new();
        for c in 0..24 {
            let cgain = 5.0 + 20.0 * rng.uniform();
            atoms.push(
                ContextAtom::new(
                    format!("c{c}_src"),
                    200,
                    2.0,
                    0,
                    1.0,
                    None,
                    false,
                    TrustTier::Trusted,
                    vec![],
                )
                .unwrap(),
            );
            overlap_adj.push(Vec::new());
            let mut chunks = Vec::new();
            for j in 0..20 {
                let idx = atoms.len();
                chunks.push(idx);
                atoms.push(
                    ContextAtom::new(
                        format!("c{c}_chunk{j}"),
                        80 + (rng.next() % 320) as usize,
                        cgain * (0.85 + 0.15 * rng.uniform()),
                        0,
                        1.0,
                        None,
                        false,
                        TrustTier::Trusted,
                        vec![format!("c{c}_src")],
                    )
                    .unwrap(),
                );
                overlap_adj.push(Vec::new());
            }
            for x in 0..chunks.len() {
                for y in (x + 1)..chunks.len() {
                    let (a, b) = (chunks[x], chunks[y]);
                    let pen = 0.9 * atoms[a].expected_gain.min(atoms[b].expected_gain) * 0.9;
                    overlap_adj[a].push((b, pen));
                    overlap_adj[b].push((a, pen));
                }
            }
        }
        let n = atoms.len();
        let compiler = ContextCompiler::new(0.001, 0.1, 1.5, None, 0.0).unwrap();
        let graph = compiler.prepare_graph(&atoms).unwrap();
        let total_tokens: usize = atoms.iter().map(|a| a.tokens).sum();
        let budget = total_tokens / 20;
        let empty = SelectionRun {
            selected: vec![false; n],
            raw_tokens: 0,
            effective_tokens: 0.0,
            total_utility: 0.0,
        };
        for (lambda, hard_budget) in [(0.001_f64, None), (0.0, Some(budget))] {
            eval_count_reset();
            let naive = compiler.run_submodular_greedy_naive(
                &graph,
                &overlap_adj,
                empty.clone(),
                lambda,
                hard_budget,
                true,
            );
            let naive_evals = eval_count_read();
            eval_count_reset();
            let lazy = compiler.run_submodular_greedy(
                &graph,
                &overlap_adj,
                empty.clone(),
                lambda,
                hard_budget,
                true,
            );
            let lazy_evals = eval_count_read();
            assert_eq!(lazy.selected, naive.selected);
            println!(
                "lambda={lambda} budget={hard_budget:?}: naive {naive_evals} evals, lazy {lazy_evals} evals"
            );
            // Measured on this corpus: 19.0x unconstrained and
            // 11.0x under the hard budget. The floors sit well
            // under both so the prose figures stay test-backed.
            let floor = if hard_budget.is_some() { 8 } else { 10 };
            assert!(
                lazy_evals * floor < naive_evals,
                "lazy {lazy_evals} vs naive {naive_evals}"
            );
        }
    }

    /// A candidate whose adjusted gain and effective tokens both
    /// overflow to +inf has a NaN density. The lazy compiler
    /// treats it as ineligible (every comparison against NaN is
    /// false), where the pre-0.4.0 scan accidentally selected it.
    /// This pins the scoped behaviour the exactness claim in
    /// `run_submodular_greedy` discloses.
    #[test]
    fn lazy_greedy_nan_density_is_ineligible() {
        let compiler = ContextCompiler::new(0.01, 0.5, 1e308, None, 0.0).unwrap();
        let big = ContextAtom::new(
            "big",
            100,
            1e308,
            1,
            0.5,
            None,
            false,
            TrustTier::ExternalUntrusted,
            vec![],
        )
        .unwrap();
        let small = ContextAtom::new(
            "small",
            100,
            5.0,
            0,
            1.0,
            None,
            false,
            TrustTier::Trusted,
            vec![],
        )
        .unwrap();
        let overlaps = vec![OverlapPenalty::new("big", "small", 1.0).unwrap()];
        let pkt = compiler
            .compile_with_overlaps(&[big, small], &overlaps, None)
            .unwrap();
        assert_eq!(pkt.selected_ids, vec!["small".to_owned()]);
        assert_eq!(pkt.dropped.get("big"), Some(&DropReason::BelowShadowPrice));
        assert!((pkt.total_utility - 5.0).abs() < 1e-12);
    }
}
