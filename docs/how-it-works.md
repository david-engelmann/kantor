# How `kantor` works, with numbers

All algorithms referenced here live in [`crates/kantor/src/lib.rs`](../crates/kantor/src/lib.rs). This guide traces why naive Top-$K$ fails on structured context graphs and walks through each stage of compilation and memory amortization with concrete numbers matching the [quickstart](../crates/kantor/examples/quickstart.rs) and [overlaps_and_memory](../crates/kantor/examples/overlaps_and_memory.rs) examples.

## 1. Effective token cost and depth-law gain

Given compiler settings `(shadow_price, cache_discount, untrusted_surcharge, rot_threshold, rot_rate)`:

- [`ContextCompiler::effective_atom_tokens`](../crates/kantor/src/lib.rs) multiplies `atom.tokens` by `cache_discount` when `atom.is_cached_prefix` is true, and by `untrusted_surcharge` when `atom.trust_tier == TrustTier::ExternalUntrusted`.
- [`ContextCompiler::adjusted_atom_gain`](../crates/kantor/src/lib.rs) discounts raw `expected_gain` across graph hop distance $d$ and branching factor $b \ge 1$ as `expected_gain / b^d`.

In the quickstart (`shadow_price = 0.01`, `cache_discount = 0.1`, `untrusted_surcharge = 1.5`):
- `sys_core` (`500` tokens, cached, `gain = 4.0`, `hop = 0`): `eff_tokens = 50.0`, `adj_gain = 4.0`, standalone net value $4.0 - 0.01 \times 50.0 = +3.50$.
- `entity_hop1` (`150` tokens, internal, `gain = 9.0`, `hop = 1`, `b = 2.5`, depends on `sys_core`): `eff_tokens = 150.0`, `adj_gain = 9.0 / 2.5 = 3.6`, standalone net $3.6 - 0.01 \times 150.0 = +2.10$.
- `web_spam` (`250` tokens, `ExternalUntrusted`, `gain = 2.0`, `hop = 2`, `b = 3.0`): `eff_tokens = 375.0`, `adj_gain = 2.0 / 9.0 = 0.222`, standalone net $0.222 - 0.01 \times 375.0 = -3.528 < 0$.

Notice why closure matters: if a cached schema root had net value `-1.0` on its own while two leaf chunks depending on it each had `+2.0`, standalone greedy pruning would drop the root and lose both leaves, whereas joint closure keeps all three for net `-1.0 + 2.0 + 2.0 = +3.0`.

## 2. Exact Picard Dinic s-t min-cut and Lagrangian budget control

[`ContextCompiler::compile`](../crates/kantor/src/lib.rs) validates the dependency graph via 3-color DFS (rejecting cycles and missing ancestor references), then solves Picard's (1976) maximum-weight closure problem via Dinic $s$-$t$ max-flow / min-cut:

1. Each candidate atom gets node weight $w_a(\lambda) = \text{adj\_gain}(a) - \lambda \cdot \text{eff\_tokens}(a)$.
2. Whenever `budget_tokens` (`Some(B)`) is tighter than the unconstrained optimum's raw tokens, `compile` runs 28 iterations of parametric Lagrangian bisection to find the smallest multiplier $\lambda^* \ge \text{shadow\_price}$ whose optimal closure fits within `B`, followed by an $O(1)$-amortized residual closure pass and exponential context-rot filtering past `rot_threshold`.
3. Accepted atoms are emitted strictly cached prefix groups first in topological order, followed by uncached atoms in topological order so downstream LLM prompt caches stay warm.
4. Excluded atoms are partitioned into `DropReason::BelowShadowPrice`, `DropReason::ContextRot`, and `DropReason::BudgetExceeded`.

## 3. Overlap discounting and counterfactual `Redundant` drops

Retrieved chunks from vector search often paraphrase each other. Passing pairwise `OverlapPenalty(atom_a, atom_b, penalty)` entries to [`ContextCompiler::compile_with_overlaps`](../crates/kantor/src/lib.rs) subtracts `penalty` whenever both endpoints appear in the selected closure. Because pairwise penalties make subset selection non-linear, `compile_with_overlaps` maintains a Minoux lazy-greedy priority queue over closure marginal density and re-evaluates candidates lazily against stale upper bounds. An excluded atom that would have entered the selection at zero overlap penalty is classified as `DropReason::Redundant`.

In `overlaps_and_memory`:
- `refund_policy_v1` (`300` tokens, `gain = 6.0`) and `refund_policy_v2` (`320` tokens, `gain = 5.5`) both fit without overlap penalties (`total_utility = 14.50`).
- Adding `OverlapPenalty("refund_policy_v1", "refund_policy_v2", 5.0)` drops `refund_policy_v2` with `DropReason::Redundant` (`selected = ["refund_policy_v1", "shipping_faq"]`, `utility = 9.00`).

## 4. Memory write gating and compaction

[`ContextCompiler::should_write`](../crates/kantor/src/lib.rs) checks whether writing `write_tokens` into long-term memory is worth its shadow token cost across `expected_reads` future retrievals with per-read decay rate `d`:

$$\operatorname{PV}_{\text{reads}} = \sum_{r=0}^{R-1} g_{\text{read}} (1 - d)^r, \qquad \text{net\_value} = \operatorname{PV}_{\text{reads}} - \lambda \cdot \text{write\_tokens}$$

[`ContextCompiler::compact_memory`](../crates/kantor/src/lib.rs) applies the same formula across existing `MemoryEntry` items, pruning any negative-NPV entries at `shadow_price`, ranking survivors by net NPV per token, and packing up to `capacity_tokens` while updating `implied_lambda` to the value-per-token of the first entry excluded for capacity.
