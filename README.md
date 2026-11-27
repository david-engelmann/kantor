# kantor

Write–read shadow-price context and knowledge-graph prompt compiler in pure Rust (`kantor`) with Python bindings (`PyO3` + `maturin`).

## Mathematical Model

Each candidate `ContextAtom` $a$ carries token length $a.\text{tokens}$, nominal expected gain $a.\text{expected\_gain}$, graph hop depth $d_a$, branching factor $b_a$, prefix-cache flags, provenance tier (`Trusted`, `Internal`, `ExternalUntrusted`), and structural `dependencies`.

1. **Effective Token Cost & Depth-Law Gain:**
   $$\operatorname{eff\_tokens}(a) = a.\text{tokens} \cdot \begin{cases} \delta_{\text{cache}} & a.\text{is\_cached\_prefix} \\ 1.0 & \text{otherwise} \end{cases} \cdot \begin{cases} \sigma_{\text{untrusted}} & \text{ExternalUntrusted} \\ 1.0 & \text{otherwise} \end{cases}$$
   $$\operatorname{adj\_gain}(a) = \frac{a.\text{expected\_gain}}{b_a^{d_a}}$$

2. **Context-Rot Multiplier at Cumulative Raw Tokens $T$:**
   $$m_{\text{rot}}(T) = \begin{cases} 1.0 & T_{\text{rot}} \text{ is None or } T \le T_{\text{rot}} \\ \exp\!\left(-r \cdot \frac{T - T_{\text{rot}}}{T_{\text{rot}}}\right) & T > T_{\text{rot}} \end{cases}$$

3. **Dependency-Closed Lagrangian Compilation & Prefix-Stable Ordering:**
   - Missing or cyclic dependencies are rejected with typed errors (`ValueError` in Python).
   - At cumulative raw tokens $T$, each unselected atom's minimal unselected ancestor closure $C$ has marginal density $\rho(C) = \frac{\sum_{a \in C} \operatorname{adj\_gain}(a) \cdot m_{\text{rot}}(T)}{\sum_{a \in C} \operatorname{eff\_tokens}(a)}$.
   - Closures are admitted greedily while $\rho(C) \ge \lambda$; when `budget_tokens` binds, `kantor` binary-searches $\lambda^* \ge \lambda$ to find the tightest shadow price fitting within `budget_tokens`.
   - Selected `is_cached_prefix = true` atoms are emitted strictly first (grouped stably by `cache_prefix_group`, then topological order), followed by uncached atoms in topological order.

4. **Write-Side Amortization (`should_write`):**
   $$\operatorname{PV}_{\text{reads}} = \begin{cases} R \cdot g_{\text{read}} & d = 0 \\ g_{\text{read}} \frac{1 - (1 - d)^R}{d} & d > 0 \end{cases}, \qquad \text{approve iff } \operatorname{PV}_{\text{reads}} - \lambda \cdot w_{\text{tokens}} > 0$$

## Usage

### Rust

```rust
use kantor::{ContextAtom, ContextCompiler, TrustTier};

let compiler = ContextCompiler::new(0.01, 0.1, 1.5, Some(3600), 1.2)?;
let atoms = vec![
    ContextAtom::new("sys", 400, 3.0, 0, 1.0, Some("system".into()), true, TrustTier::Trusted, vec![])?,
    ContextAtom::new("hop1", 150, 8.0, 1, 2.5, None, false, TrustTier::Internal, vec!["sys".into()])?,
];
let packet = compiler.compile(&atoms, Some(4000))?;
let write_dec = compiler.should_write(120, 6.0, 1.2, 0.1)?;
```

### Python

```python
from kantor import ContextAtom, ContextCompiler, TrustTier

compiler = ContextCompiler(shadow_price=0.01, cache_discount=0.1, untrusted_surcharge=1.5)
atoms = [
    ContextAtom("sys", tokens=400, expected_gain=3.0, cache_prefix_group="system", is_cached_prefix=True),
    ContextAtom("hop1", tokens=150, expected_gain=8.0, hop_depth=1, branching_factor=2.5,
                trust_tier=TrustTier.Internal, dependencies=["sys"]),
]
packet = compiler.compile(atoms, budget_tokens=4000)
write_dec = compiler.should_write(write_tokens=120, expected_reads=6, gain_per_read=1.2, decay_rate=0.1)
```

## Benchmark (`benchmarks/bench_depth_law.py`)

Measured across 50 synthetic 3-hop knowledge-graph retrieval workloads (cached system/schema prefixes, branching factor $3.2$, and 12 untrusted noisy distractors per workload under a 4,000-token budget):

```text
kantor 3-Hop Knowledge-Graph Compilation Benchmark (50 workloads, budget = 4,000 tokens)
Runtime: 1418.53 ms
----------------------------------------------------------------------------------------
Compiler                 Avg Raw Tok   Avg Eff Cost   Retained Util      Untrusted Rej
----------------------------------------------------------------------------------------
kantor (Lagrangian)           3681.1         2691.1          43.408             100.0%
Naive Top-K (<=4k)            3943.8         4218.0          15.155              84.3%
Full 3-Hop Dump              13401.3        14416.5          43.752               0.0%
----------------------------------------------------------------------------------------
```

## License

MIT License — Copyright (c) 2026 David Engelmann.
