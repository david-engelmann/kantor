# Security Policy

## Scope & Guarantees

`kantor` is a pure-Rust deterministic prompt and graph context compiler:
- `#![forbid(unsafe_code)]` enforced in `crates/kantor`.
- Explicit provenance pricing (`TrustTier::ExternalUntrusted` surcharge) to defend prompt budgets against noisy external distractors.
- Strict 3-color DFS cycle detection and missing-dependency rejection prior to compilation.

## Supported Versions

| Version | Supported |
| :--- | :---: |
| `0.1.x` | Yes |

## Reporting a Vulnerability

Please report security or soundness issues privately via GitHub Security Advisories on [`david-engelmann/kantor`](https://github.com/david-engelmann/kantor/security/advisories).
