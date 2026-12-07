#![warn(missing_docs)]
//! Python bindings for the `kantor` crate, built with PyO3 and imported as the `kantor` package.
//!
//! Each class here wraps the core type of the same name and forwards to it; see the `kantor` crate
//! documentation for the math and the parameter rules.

use std::collections::BTreeMap;

use kantor::{
    CompactionPlan as CoreCompactionPlan, CompiledPacket as CoreCompiledPacket,
    ContextAtom as CoreContextAtom, ContextCompiler as CoreContextCompiler,
    DropReason as CoreDropReason, KantorError, MemoryEntry as CoreMemoryEntry,
    OverlapPenalty as CoreOverlapPenalty, TrustTier as CoreTrustTier,
    WriteDecision as CoreWriteDecision,
};
use pyo3::exceptions::PyValueError;
use pyo3::prelude::*;
use pyo3::types::PyBytes;

fn to_py_err(err: KantorError) -> PyErr {
    PyValueError::new_err(err.to_string())
}

/// Python `TrustTier`: where a context atom came from, mirroring `kantor::TrustTier`.
#[pyclass(
    name = "TrustTier",
    module = "kantor",
    eq,
    eq_int,
    hash,
    frozen,
    from_py_object
)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum PyTrustTier {
    /// Trusted context, such as a system root; no surcharge.
    Trusted = 0,
    /// Internal context; no surcharge.
    Internal = 1,
    /// External content, such as web results, priced with the untrusted surcharge.
    ExternalUntrusted = 2,
}

impl From<PyTrustTier> for CoreTrustTier {
    fn from(value: PyTrustTier) -> Self {
        match value {
            PyTrustTier::Trusted => Self::Trusted,
            PyTrustTier::Internal => Self::Internal,
            PyTrustTier::ExternalUntrusted => Self::ExternalUntrusted,
        }
    }
}

impl From<CoreTrustTier> for PyTrustTier {
    fn from(value: CoreTrustTier) -> Self {
        match value {
            CoreTrustTier::Trusted => Self::Trusted,
            CoreTrustTier::Internal => Self::Internal,
            CoreTrustTier::ExternalUntrusted => Self::ExternalUntrusted,
        }
    }
}

fn extract_trust_tier(obj: &Bound<'_, PyAny>) -> PyResult<CoreTrustTier> {
    if let Ok(tier) = obj.extract::<PyTrustTier>() {
        return Ok(tier.into());
    }
    if let Ok(s) = obj.extract::<String>() {
        return match s.as_str() {
            "trusted" | "Trusted" => Ok(CoreTrustTier::Trusted),
            "internal" | "Internal" => Ok(CoreTrustTier::Internal),
            "external_untrusted" | "ExternalUntrusted" => Ok(CoreTrustTier::ExternalUntrusted),
            other => Err(PyValueError::new_err(format!(
                "invalid trust_tier: '{other}' (expected TrustTier or 'trusted'/'internal'/'external_untrusted')"
            ))),
        };
    }
    Err(PyValueError::new_err(
        "trust_tier must be a TrustTier enum value or string",
    ))
}

/// Python `DropReason`: why an atom was left out of a compiled packet, mirroring
/// `kantor::DropReason`.
#[pyclass(
    name = "DropReason",
    module = "kantor",
    eq,
    eq_int,
    hash,
    frozen,
    from_py_object
)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum PyDropReason {
    /// The atom's adjusted gain did not cover its closure's cost at the shadow price.
    BelowShadowPrice = 0,
    /// The atom is selected when context rot is ignored but not once rot decay applies.
    ContextRot = 1,
    /// The atom passed the shadow-price test but did not fit the token budget.
    BudgetExceeded = 2,
    /// The atom was left out because of overlap penalties; only the overlap compiler assigns this.
    Redundant = 3,
}

impl From<CoreDropReason> for PyDropReason {
    fn from(value: CoreDropReason) -> Self {
        match value {
            CoreDropReason::BelowShadowPrice => Self::BelowShadowPrice,
            CoreDropReason::ContextRot => Self::ContextRot,
            CoreDropReason::BudgetExceeded => Self::BudgetExceeded,
            CoreDropReason::Redundant => Self::Redundant,
        }
    }
}

/// Python `ContextAtom`: one candidate context or retrieval unit, wrapping `kantor::ContextAtom`.
#[pyclass(name = "ContextAtom", module = "kantor", frozen, from_py_object)]
#[derive(Debug, Clone)]
pub struct PyContextAtom {
    pub(crate) inner: CoreContextAtom,
}

#[pymethods]
impl PyContextAtom {
    #[new]
    #[pyo3(signature = (id, tokens, expected_gain, hop_depth=0, branching_factor=1.0, cache_prefix_group=None, is_cached_prefix=false, trust_tier=None, dependencies=None))]
    #[allow(clippy::too_many_arguments)]
    fn new(
        id: String,
        tokens: isize,
        expected_gain: f64,
        hop_depth: i64,
        branching_factor: f64,
        cache_prefix_group: Option<String>,
        is_cached_prefix: bool,
        trust_tier: Option<&Bound<'_, PyAny>>,
        dependencies: Option<Vec<String>>,
    ) -> PyResult<Self> {
        let Ok(utokens) = usize::try_from(tokens) else {
            return Err(PyValueError::new_err(format!(
                "tokens must be positive (got {tokens})"
            )));
        };
        let Ok(uhop) = u32::try_from(hop_depth) else {
            return Err(PyValueError::new_err(format!(
                "hop_depth must be in [0, 2^32 - 1] (got {hop_depth})"
            )));
        };
        let parsed_tier = match trust_tier {
            Some(any) => extract_trust_tier(any)?,
            None => CoreTrustTier::Trusted,
        };
        let deps = dependencies.unwrap_or_default();
        let inner = CoreContextAtom::new(
            id,
            utokens,
            expected_gain,
            uhop,
            branching_factor,
            cache_prefix_group,
            is_cached_prefix,
            parsed_tier,
            deps,
        )
        .map_err(to_py_err)?;
        Ok(Self { inner })
    }

    #[getter]
    fn id(&self) -> &str {
        &self.inner.id
    }

    #[getter]
    fn tokens(&self) -> usize {
        self.inner.tokens
    }

    #[getter]
    fn expected_gain(&self) -> f64 {
        self.inner.expected_gain
    }

    #[getter]
    fn hop_depth(&self) -> u32 {
        self.inner.hop_depth
    }

    #[getter]
    fn branching_factor(&self) -> f64 {
        self.inner.branching_factor
    }

    #[getter]
    fn cache_prefix_group(&self) -> Option<&str> {
        self.inner.cache_prefix_group.as_deref()
    }

    #[getter]
    fn is_cached_prefix(&self) -> bool {
        self.inner.is_cached_prefix
    }

    #[getter]
    fn trust_tier(&self) -> PyTrustTier {
        self.inner.trust_tier.into()
    }

    #[getter]
    fn dependencies(&self) -> Vec<String> {
        self.inner.dependencies.clone()
    }

    fn __repr__(&self) -> String {
        format!(
            "ContextAtom(id={:?}, tokens={}, expected_gain={}, hop_depth={}, is_cached_prefix={})",
            self.inner.id,
            self.inner.tokens,
            self.inner.expected_gain,
            self.inner.hop_depth,
            self.inner.is_cached_prefix
        )
    }
}

/// Python `MemoryEntry`: one candidate long-term memory entry, wrapping `kantor::MemoryEntry`.
#[pyclass(name = "MemoryEntry", module = "kantor", frozen, from_py_object)]
#[derive(Debug, Clone)]
pub struct PyMemoryEntry {
    pub(crate) inner: CoreMemoryEntry,
}

#[pymethods]
impl PyMemoryEntry {
    #[new]
    #[pyo3(signature = (id, tokens, expected_reads, gain_per_read, decay_rate=0.0))]
    fn new(
        id: String,
        tokens: isize,
        expected_reads: f64,
        gain_per_read: f64,
        decay_rate: f64,
    ) -> PyResult<Self> {
        let Ok(utokens) = usize::try_from(tokens) else {
            return Err(PyValueError::new_err(format!(
                "tokens must be positive (got {tokens})"
            )));
        };
        let inner = CoreMemoryEntry::new(id, utokens, expected_reads, gain_per_read, decay_rate)
            .map_err(to_py_err)?;
        Ok(Self { inner })
    }

    #[getter]
    fn id(&self) -> &str {
        &self.inner.id
    }

    #[getter]
    fn tokens(&self) -> usize {
        self.inner.tokens
    }

    #[getter]
    fn expected_reads(&self) -> f64 {
        self.inner.expected_reads
    }

    #[getter]
    fn gain_per_read(&self) -> f64 {
        self.inner.gain_per_read
    }

    #[getter]
    fn decay_rate(&self) -> f64 {
        self.inner.decay_rate
    }

    fn __repr__(&self) -> String {
        format!(
            "MemoryEntry(id={:?}, tokens={}, expected_reads={}, gain_per_read={}, decay_rate={})",
            self.inner.id,
            self.inner.tokens,
            self.inner.expected_reads,
            self.inner.gain_per_read,
            self.inner.decay_rate
        )
    }
}

/// Python `OverlapPenalty`: a penalty applied when two near-duplicate atoms are both selected,
/// wrapping `kantor::OverlapPenalty`.
#[pyclass(name = "OverlapPenalty", module = "kantor", frozen, from_py_object)]
#[derive(Debug, Clone)]
pub struct PyOverlapPenalty {
    pub(crate) inner: CoreOverlapPenalty,
}

#[pymethods]
impl PyOverlapPenalty {
    #[new]
    fn new(atom_a: String, atom_b: String, penalty: f64) -> PyResult<Self> {
        let inner = CoreOverlapPenalty::new(atom_a, atom_b, penalty).map_err(to_py_err)?;
        Ok(Self { inner })
    }

    #[getter]
    fn atom_a(&self) -> &str {
        &self.inner.atom_a
    }

    #[getter]
    fn atom_b(&self) -> &str {
        &self.inner.atom_b
    }

    #[getter]
    fn penalty(&self) -> f64 {
        self.inner.penalty
    }

    fn __repr__(&self) -> String {
        format!(
            "OverlapPenalty(atom_a={:?}, atom_b={:?}, penalty={})",
            self.inner.atom_a, self.inner.atom_b, self.inner.penalty
        )
    }
}

/// Python `CompactionPlan`: the result of `ContextCompiler.compact_memory`, wrapping
/// `kantor::CompactionPlan`.
#[pyclass(name = "CompactionPlan", module = "kantor", frozen, from_py_object)]
#[derive(Debug, Clone)]
pub struct PyCompactionPlan {
    inner: CoreCompactionPlan,
}

#[pymethods]
impl PyCompactionPlan {
    #[getter]
    fn retained_ids(&self) -> Vec<String> {
        self.inner.retained_ids.clone()
    }

    #[getter]
    fn evicted_ids(&self) -> Vec<String> {
        self.inner.evicted_ids.clone()
    }

    #[getter]
    fn used_tokens(&self) -> usize {
        self.inner.used_tokens
    }

    #[getter]
    fn total_pv_reads(&self) -> f64 {
        self.inner.total_pv_reads
    }

    #[getter]
    fn total_net_value(&self) -> f64 {
        self.inner.total_net_value
    }

    #[getter]
    fn implied_lambda(&self) -> f64 {
        self.inner.implied_lambda
    }

    fn __repr__(&self) -> String {
        format!(
            "CompactionPlan(retained={}, evicted={}, used_tokens={}, total_net_value={:.4})",
            self.inner.retained_ids.len(),
            self.inner.evicted_ids.len(),
            self.inner.used_tokens,
            self.inner.total_net_value
        )
    }
}

/// Python `CompiledPacket`: the result of a compile, wrapping `kantor::CompiledPacket`.
#[pyclass(name = "CompiledPacket", module = "kantor", frozen, from_py_object)]
#[derive(Debug, Clone)]
pub struct PyCompiledPacket {
    inner: CoreCompiledPacket,
}

#[pymethods]
impl PyCompiledPacket {
    #[getter]
    fn selected_ids(&self) -> Vec<String> {
        self.inner.selected_ids.clone()
    }

    #[getter]
    fn dropped(&self) -> BTreeMap<String, PyDropReason> {
        self.inner
            .dropped
            .iter()
            .map(|(k, &v)| (k.clone(), v.into()))
            .collect()
    }

    #[getter]
    fn raw_tokens(&self) -> usize {
        self.inner.raw_tokens
    }

    #[getter]
    fn effective_tokens(&self) -> f64 {
        self.inner.effective_tokens
    }

    #[getter]
    fn cache_savings_tokens(&self) -> f64 {
        self.inner.cache_savings_tokens
    }

    #[getter]
    fn total_utility(&self) -> f64 {
        self.inner.total_utility
    }

    #[getter]
    fn implied_lambda(&self) -> f64 {
        self.inner.implied_lambda
    }

    fn __repr__(&self) -> String {
        format!(
            "CompiledPacket(selected={}, dropped={}, raw_tokens={}, effective_tokens={:.1}, total_utility={:.4})",
            self.inner.selected_ids.len(),
            self.inner.dropped.len(),
            self.inner.raw_tokens,
            self.inner.effective_tokens,
            self.inner.total_utility
        )
    }
}

/// Python `WriteDecision`: the result of `ContextCompiler.should_write`, wrapping
/// `kantor::WriteDecision`.
#[pyclass(name = "WriteDecision", module = "kantor", frozen, from_py_object)]
#[derive(Debug, Clone)]
pub struct PyWriteDecision {
    inner: CoreWriteDecision,
}

#[pymethods]
impl PyWriteDecision {
    #[getter]
    fn approved(&self) -> bool {
        self.inner.approved
    }

    #[getter]
    fn should_write(&self) -> bool {
        self.inner.approved
    }

    #[getter]
    fn pv_reads(&self) -> f64 {
        self.inner.pv_reads
    }

    #[getter]
    fn write_cost(&self) -> f64 {
        self.inner.write_cost
    }

    #[getter]
    fn net_value(&self) -> f64 {
        self.inner.net_value
    }

    fn __bool__(&self) -> bool {
        self.inner.approved
    }

    fn __repr__(&self) -> String {
        format!(
            "WriteDecision(approved={}, pv_reads={:.4}, write_cost={:.4}, net_value={:.4})",
            self.inner.approved, self.inner.pv_reads, self.inner.write_cost, self.inner.net_value
        )
    }
}

/// Python `ContextCompiler`: the shadow-price context compiler, wrapping `kantor::ContextCompiler`.
#[pyclass(name = "ContextCompiler", module = "kantor", frozen, from_py_object)]
#[derive(Debug, Clone)]
pub struct PyContextCompiler {
    inner: CoreContextCompiler,
}

fn parse_opt_usize(val: Option<isize>, name: &str) -> PyResult<Option<usize>> {
    match val {
        Some(b) => {
            let Ok(ub) = usize::try_from(b) else {
                return Err(PyValueError::new_err(format!(
                    "{name} must be >= 0 (got {b})"
                )));
            };
            Ok(Some(ub))
        }
        None => Ok(None),
    }
}

#[pymethods]
impl PyContextCompiler {
    #[new]
    #[pyo3(signature = (shadow_price, cache_discount=0.1, untrusted_surcharge=1.5, rot_threshold=None, rot_rate=0.0))]
    fn new(
        shadow_price: f64,
        cache_discount: f64,
        untrusted_surcharge: f64,
        rot_threshold: Option<isize>,
        rot_rate: f64,
    ) -> PyResult<Self> {
        let parsed_rot = parse_opt_usize(rot_threshold, "rot_threshold")?;
        let inner = CoreContextCompiler::new(
            shadow_price,
            cache_discount,
            untrusted_surcharge,
            parsed_rot,
            rot_rate,
        )
        .map_err(to_py_err)?;
        Ok(Self { inner })
    }

    #[getter]
    fn shadow_price(&self) -> f64 {
        self.inner.shadow_price()
    }

    #[getter]
    fn cache_discount(&self) -> f64 {
        self.inner.cache_discount()
    }

    #[getter]
    fn untrusted_surcharge(&self) -> f64 {
        self.inner.untrusted_surcharge()
    }

    #[getter]
    fn rot_threshold(&self) -> Option<usize> {
        self.inner.rot_threshold()
    }

    #[getter]
    fn rot_rate(&self) -> f64 {
        self.inner.rot_rate()
    }

    #[pyo3(signature = (atoms, budget_tokens=None))]
    fn compile(
        &self,
        py: Python<'_>,
        atoms: Vec<PyContextAtom>,
        budget_tokens: Option<isize>,
    ) -> PyResult<PyCompiledPacket> {
        let parsed_budget = parse_opt_usize(budget_tokens, "budget_tokens")?;
        let core_atoms: Vec<CoreContextAtom> = atoms.into_iter().map(|a| a.inner).collect();
        let inner_ref = &self.inner;
        let inner = py
            .detach(|| inner_ref.compile(&core_atoms, parsed_budget))
            .map_err(to_py_err)?;
        Ok(PyCompiledPacket { inner })
    }

    #[pyo3(signature = (workloads, budget_tokens=None))]
    fn compile_batch(
        &self,
        py: Python<'_>,
        workloads: Vec<Vec<PyContextAtom>>,
        budget_tokens: Option<isize>,
    ) -> PyResult<Vec<PyCompiledPacket>> {
        let parsed_budget = parse_opt_usize(budget_tokens, "budget_tokens")?;
        let core_workloads: Vec<Vec<CoreContextAtom>> = workloads
            .into_iter()
            .map(|w| w.into_iter().map(|a| a.inner).collect())
            .collect();
        let inner_ref = &self.inner;
        let out = py
            .detach(|| inner_ref.compile_batch(&core_workloads, parsed_budget))
            .map_err(to_py_err)?;
        Ok(out
            .into_iter()
            .map(|inner| PyCompiledPacket { inner })
            .collect())
    }

    #[pyo3(signature = (atoms, overlaps, budget_tokens=None))]
    fn compile_with_overlaps(
        &self,
        py: Python<'_>,
        atoms: Vec<PyContextAtom>,
        overlaps: Vec<PyOverlapPenalty>,
        budget_tokens: Option<isize>,
    ) -> PyResult<PyCompiledPacket> {
        let parsed_budget = parse_opt_usize(budget_tokens, "budget_tokens")?;
        let core_atoms: Vec<CoreContextAtom> = atoms.into_iter().map(|a| a.inner).collect();
        let core_ov: Vec<CoreOverlapPenalty> = overlaps.into_iter().map(|o| o.inner).collect();
        let inner_ref = &self.inner;
        let inner = py
            .detach(|| inner_ref.compile_with_overlaps(&core_atoms, &core_ov, parsed_budget))
            .map_err(to_py_err)?;
        Ok(PyCompiledPacket { inner })
    }

    #[pyo3(signature = (write_tokens, expected_reads, gain_per_read, decay_rate=0.0))]
    fn should_write(
        &self,
        write_tokens: isize,
        expected_reads: f64,
        gain_per_read: f64,
        decay_rate: f64,
    ) -> PyResult<PyWriteDecision> {
        let Ok(uw) = usize::try_from(write_tokens) else {
            return Err(PyValueError::new_err(format!(
                "write_tokens must be >= 0 (got {write_tokens})"
            )));
        };
        let inner = self
            .inner
            .should_write(uw, expected_reads, gain_per_read, decay_rate)
            .map_err(to_py_err)?;
        Ok(PyWriteDecision { inner })
    }

    #[pyo3(signature = (entries, capacity_tokens=None))]
    fn compact_memory(
        &self,
        py: Python<'_>,
        entries: Vec<PyMemoryEntry>,
        capacity_tokens: Option<isize>,
    ) -> PyResult<PyCompactionPlan> {
        let parsed_cap = parse_opt_usize(capacity_tokens, "capacity_tokens")?;
        let core_entries: Vec<CoreMemoryEntry> = entries.into_iter().map(|e| e.inner).collect();
        let inner_ref = &self.inner;
        let inner = py
            .detach(|| inner_ref.compact_memory(&core_entries, parsed_cap))
            .map_err(to_py_err)?;
        Ok(PyCompactionPlan { inner })
    }

    fn to_bytes<'py>(&self, py: Python<'py>) -> Bound<'py, PyBytes> {
        PyBytes::new(py, &self.inner.to_bytes())
    }

    #[staticmethod]
    fn from_bytes(data: &[u8]) -> PyResult<Self> {
        let inner = CoreContextCompiler::from_bytes(data).map_err(to_py_err)?;
        Ok(Self { inner })
    }

    fn __reduce__<'py>(&self, py: Python<'py>) -> PyResult<(Py<PyAny>, (Bound<'py, PyBytes>,))> {
        let cls = py.get_type::<Self>();
        let from_bytes = cls.getattr("from_bytes")?.unbind();
        Ok((from_bytes, (self.to_bytes(py),)))
    }

    fn __repr__(&self) -> String {
        format!(
            "ContextCompiler(shadow_price={}, cache_discount={}, untrusted_surcharge={})",
            self.inner.shadow_price(),
            self.inner.cache_discount(),
            self.inner.untrusted_surcharge(),
        )
    }
}

#[pymodule]
fn _kantor(m: &Bound<'_, PyModule>) -> PyResult<()> {
    m.add_class::<PyTrustTier>()?;
    m.add_class::<PyDropReason>()?;
    m.add_class::<PyContextAtom>()?;
    m.add_class::<PyMemoryEntry>()?;
    m.add_class::<PyOverlapPenalty>()?;
    m.add_class::<PyCompactionPlan>()?;
    m.add_class::<PyCompiledPacket>()?;
    m.add_class::<PyWriteDecision>()?;
    m.add_class::<PyContextCompiler>()?;
    Ok(())
}
