# Security scan exception policy

CI runs pinned `cargo audit` against `rust-api/Cargo.lock` and pinned Trivy image scans
against both Rust images. Any HIGH or CRITICAL finding fails the scan job/release gate by
default. There are no silent ignores or baselined vulnerabilities.

## Required exception record

An exception is allowed only when all of the following are recorded in this file and the
change is reviewed by the repository owner/security reviewer:

| Field | Requirement |
|---|---|
| Advisory / finding | CVE/GHSA/advisory ID and scanner (`cargo-audit` or `Trivy`) |
| Affected artifact | Crate/lockfile or image name and digest/version |
| Severity | HIGH or CRITICAL |
| Owner | Accountable maintainer or team |
| Expiry | UTC date; must be reviewed before expiry and removed/renewed explicitly |
| Justification | Why the finding is not exploitable or why remediation is blocked |
| Compensating control | Concrete mitigation or deployment restriction |
| Approval | Reviewer and review date/link |

The corresponding explicit scanner configuration change (for example an advisory ID flag or
Trivy ignore file) must reference the exception record in its review description. Exceptions
must be re-evaluated on expiry; expired entries fail review and must not linger.

## Active exceptions

### RUSTSEC-2026-0459 — `libsqlite3-sys` 0.30.1 (cargo-audit)

| Field | Record |
|---|---|
| Advisory / finding | RUSTSEC-2026-0459 / CVE-2026-119375, `cargo-audit` |
| Affected artifact | `rust-api/Cargo.lock`: `libsqlite3-sys` 0.30.1, reachable only through the optional `sqlx-sqlite` 0.9.1 package |
| Severity | Medium (CVSS 6.8), below the HIGH/CRITICAL gate |
| Owner | Repository owner (`nyeinpyaesone-ui`) |
| Expiry | 2027-03-31 |
| Justification | `rust-api` depends on `sqlx` with `default-features = false` and only `runtime-tokio`, `tls-rustls-ring-webpki`, `postgres`, `uuid` and `json`. `cargo tree --manifest-path rust-api/Cargo.toml -i libsqlite3-sys` resolves nothing, so neither `sqlx-sqlite` nor its bundled SQLite is compiled or linked, and no process opens a SQLite database file. Cargo.lock records optional dependency edges regardless of feature selection. No compatible patched release exists: `libsqlite3-sys` 0.39+ requires `rusqlite` 0.41, while `sqlx-sqlite` 0.9.1 (the latest `sqlx` release) pins `libsqlite3-sys` 0.30.x. |
| Compensating control | `cargo-audit` ignores only this advisory ID (`--ignore RUSTSEC-2026-0459`) in `.github/workflows/security-scans.yml`; the Trivy image scans keep no ignore file, and the built images do not contain `libsqlite3-sys`. Enabling any `sqlx` SQLite feature, or adding a SQLite-dependent crate, requires removing this exception first. |
| Approval | Pending repository-owner review on PR #103 (2026-12-16); do not merge without that sign-off |

None as of 2026-12-15 before the record above.
