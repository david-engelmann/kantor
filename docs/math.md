# kantor: Mathematical Specification

> Looking for the plain-English overview? See [../README.md](../README.md) or [how-it-works.md](./how-it-works.md).

1. **Effective Token Cost & Depth-Law Gain:**
   $$\operatorname{eff\_tokens}(a) = a.\text{tokens} \cdot \begin{cases} \delta_{\text{cache}} & a.\text{is\_cached\_prefix} \\ 1.0 & \text{otherwise} \end{cases} \cdot \begin{cases} \sigma_{\text{untrusted}} & \text{ExternalUntrusted} \\ 1.0 & \text{otherwise} \end{cases}$$
   $$\operatorname{adj\_gain}(a) = \frac{a.\text{expected\_gain}}{b_a^{d_a}}$$
2. **Context-Rot Decay at Cumulative Raw Tokens $T$:**
   $$m_{\text{rot}}(T) = \begin{cases} 1.0 & T_{\text{rot}} \text{ is None or } T \le T_{\text{rot}} \\ \exp\!\left(-r \cdot \frac{T - T_{\text{rot}}}{T_{\text{rot}}}\right) & T > T_{\text{rot}} \end{cases}$$
3. **Exact Picard Maximum-Weight Closure & Lagrangian Selection:**
   Maximizing $\sum_{a \in C} (\operatorname{adj\_gain}(a) - \lambda \cdot \operatorname{eff\_tokens}(a))$ over all dependency-closed subsets $C \subseteq V$ reduces via Picard (1976) to exact polynomial-time $s$-$t$ min-cut (Dinic's algorithm), capturing shared-root synergy across multi-leaf subgraphs. When `budget_tokens` binds, `kantor` pairs 28-step parametric Lagrangian bisection for $\lambda^* \ge \lambda$ with $O(1)$-amortized descendant residual fill and context-rot filtering, classifying excluded items into `DropReason::{BelowShadowPrice, ContextRot, BudgetExceeded}` (plus `DropReason::Redundant` under `compile_with_overlaps`).
4. **Write-Side Amortization (`should_write`):**
   $$\operatorname{PV}_{\text{reads}} = \begin{cases} R \cdot g_{\text{read}} & d = 0 \\ g_{\text{read}} \frac{1 - (1 - d)^R}{d} & d > 0 \end{cases}, \qquad \text{approve iff } \operatorname{PV}_{\text{reads}} - \lambda \cdot w_{\text{tokens}} > 0$$

---
