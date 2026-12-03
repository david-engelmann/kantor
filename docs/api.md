# kantor API reference

All items live in [`crates/kantor/src/lib.rs`](../crates/kantor/src/lib.rs). Every fallible Rust call returns `Result<_, KantorError>`, and the Python bindings in [`crates/kantor-py`](../crates/kantor-py/src/lib.rs) raise `ValueError` with the same message. Python parameter defaults below match [`__init__.pyi`](../crates/kantor-py/python/kantor/__init__.pyi).

## Provenance and drop reasons

### `TrustTier`

Classifies the provenance of a `ContextAtom`:
- `TrustTier::Trusted`: system prompts, verified schemas, and trusted first-party instructions (no surcharge).
- `TrustTier::Internal`: internal workspace or graph artifacts (no surcharge).
- `TrustTier::ExternalUntrusted`: untrusted web pages, scraped feeds, or unverified extractions; multiplied by `untrusted_surcharge` in `effective_atom_tokens`.

Python accepts either enum attributes (`TrustTier.Trusted`, `TrustTier.Internal`, `TrustTier.ExternalUntrusted`, default `TrustTier.Trusted`) or strings (`"trusted"`, `"internal"`, `"external_untrusted"`).

### `DropReason`

Explains why an excluded `ContextAtom` did not enter `CompiledPacket.selected_ids`:
- `DropReason::BelowShadowPrice`: marginal closure gain was below `shadow_price * eff_tokens` even without a hard token budget or overlap penalties.
- `DropReason::ContextRot`: survived the initial shadow-price cut, but long-context decay past `rot_threshold` pushed its marginal net value non-positive.
- `DropReason::BudgetExceeded`: net-positive at the base `shadow_price`, but excluded when `budget_tokens` raised the Lagrangian multiplier $\lambda^*$.
- `DropReason::Redundant`: returned by `compile_with_overlaps` when an atom would have been selected at the same shadow price and budget with overlap penalties zeroed, and was excluded solely due to `OverlapPenalty` deductions (directly or via closure/ancestor coupling).

## Candidate atoms and overlaps

### `ContextAtom::new(id, tokens, expected_gain, hop_depth, branching_factor, cache_prefix_group, is_cached_prefix, trust_tier, dependencies)`

Constructs one candidate context unit:
- `id`: unique non-whitespace identifier.
- `tokens`: positive raw token count (`> 0`).
- `expected_gain`: finite non-negative unadjusted utility (`>= 0.0`).
- `hop_depth`: graph hop distance from root (`default = 0` in Python).
- `branching_factor`: finite branching dilution base `>= 1.0` (`default = 1.0`).
- `cache_prefix_group`: optional KV-cache prefix group label (`None` by default).
- `is_cached_prefix`: whether `cache_discount` applies (`False` by default).
- `trust_tier`: `TrustTier` (`TrustTier.Trusted` by default in Python).
- `dependencies`: ancestor `id`s that must be co-selected whenever this atom is selected (`[]` by default). Self-dependencies, missing dependencies, duplicate IDs, and cycles are rejected with `KantorError`.

### `OverlapPenalty::new(atom_a, atom_b, penalty)`

Symmetric submodular redundancy deduction (`penalty >= 0`, finite, `atom_a != atom_b`, non-empty IDs) subtracted once from total gain whenever both `atom_a` and `atom_b` appear in the selected closure. Duplicate pairs in one `compile_with_overlaps` call are summed.

## Compiler

### `ContextCompiler::new(shadow_price, cache_discount, untrusted_surcharge, rot_threshold, rot_rate)`

Configures a reusable compiler:
- `shadow_price`: base shadow value per effective token (`finite, >= 0.0`).
- `cache_discount`: effective-token multiplier in `(0.0, 1.0]` for `is_cached_prefix` atoms (`default = 0.1`).
- `untrusted_surcharge`: effective-token multiplier `>= 1.0` for `ExternalUntrusted` atoms (`default = 1.5`).
- `rot_threshold`: optional cumulative raw-token threshold `> 0` where exponential context-rot begins (`None` disables rot).
- `rot_rate`: non-negative decay rate `>= 0.0` (`default = 0.0`).

Helper methods `effective_atom_tokens(&atom)` and `ContextCompiler::adjusted_atom_gain(&atom)` expose the exact per-atom cost and $b^d$-discounted gain formulas.

### `ContextCompiler::compile(atoms, budget_tokens)` and `compile_batch(workloads, budget_tokens)`

Validates the dependency DAG via 3-color DFS, solves exact Picard (1976) maximum-weight closure via Dinic $s$-$t$ min-cut at `shadow_price`, applies 28-step Lagrangian bisection plus residual closure fill when `budget_tokens` (`Some(B)` with `B > 0`, or `None` for unconstrained) binds, filters context-rot losers, and emits `selected_ids` strictly with cached prefix groups first in topological order followed by uncached atoms in topological order. `compile_batch` runs `compile` across multiple workloads while releasing the Python GIL.

`CompiledPacket` fields:
- `selected_ids`: ordered list of admitted atom IDs (every dependency guaranteed to appear before or alongside its dependents in closure, with cached prefixes emitted first).
- `dropped`: map from excluded atom ID to `DropReason`.
- `raw_tokens`: sum of raw `tokens` over `selected_ids`.
- `effective_tokens`: sum of cache-discounted, untrusted-surcharged token costs.
- `cache_savings_tokens`: raw minus effective tokens saved on cached prefixes.
- `total_utility`: total rot-adjusted gain of the selected closure.
- `implied_lambda`: active Lagrangian shadow price ($\lambda^* \ge \text{shadow\_price}$).

### `ContextCompiler::compile_with_overlaps(atoms, overlaps, budget_tokens)`

Compiles a dependency-closed subset accounting for pairwise `OverlapPenalty` deductions using a Minoux lazy-greedy upper-bound priority queue (and Lagrangian shadow-price bisection when `budget_tokens` binds). Returns a `CompiledPacket` whose `dropped` map distinguishes `DropReason::Redundant` from `BelowShadowPrice`, `ContextRot`, and `BudgetExceeded`. Releases the Python GIL.

## Memory write gating and compaction

### `ContextCompiler::should_write(write_tokens, expected_reads, gain_per_read, decay_rate)`

Evaluates whether persisting a memory note of `write_tokens > 0` raw tokens with `expected_reads >= 0`, `gain_per_read >= 0`, and per-period `decay_rate in [0, 1)` has strictly positive net present value against `shadow_price * write_tokens`. Returns `WriteDecision` (`approved`, `pv_reads`, `write_cost`, `net_value`; Python also aliases `should_write` and `bool(decision)` to `approved`).

### `MemoryEntry::new(id, tokens, expected_reads, gain_per_read, decay_rate)` and `ContextCompiler::compact_memory(entries, capacity_tokens)`

Ranks long-term memory entries by positive net read NPV per token and packs them within optional `capacity_tokens`. Returns `CompactionPlan` (`retained_ids`, `evicted_ids`, `used_tokens`, `total_pv_reads`, `total_net_value`, `implied_lambda`).

## Snapshots and errors

`ContextCompiler::to_bytes()` and `ContextCompiler::from_bytes(bytes)` serialize and validate the 43-byte `KTC1` binary snapshot; corrupt bytes return `KantorError::InvalidSnapshot`. Python `ContextCompiler` supports `pickle.dumps` and `pickle.loads`. `KantorError` covers invalid compiler/atom/overlap/memory parameters, duplicate or missing IDs, dependency cycles, unknown overlap references, and corrupt snapshots.
