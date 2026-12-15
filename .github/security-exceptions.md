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

None as of 2026-12-15.
