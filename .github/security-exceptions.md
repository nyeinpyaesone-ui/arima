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
| Compensating control | `cargo-audit` ignores only this advisory ID (`--ignore RUSTSEC-2026-0459`) in `.github/workflows/security-scans.yml`; the Trivy image scans use a scoped ignore file only for the base-image findings recorded in the section below (no SQLite-related ignores), and the built images do not contain `libsqlite3-sys`. Enabling any `sqlx` SQLite feature, or adding a SQLite-dependent crate, requires removing this exception first. |
| Approval | Pending repository-owner review on PR #103 (2026-12-16); do not merge without that sign-off |

None as of 2026-12-15 before the record above.

## Active exceptions — Trivy base-image findings (added 2026-12-21, PR #129)

The `debian:bookworm-slim` runtime base (digest `sha256:8fc23199a66929a35c183c2592c022cd5a99f07fd512fc0e1b9cee4b7329fe2c`, debian 12.15) carries seven advisories for which Debian has published no fix (`affected`, `fix_deferred`, or `will_not_fix`). They affect the `arima-rust-api` and `arima-outbox-worker` images and are ignored via a scoped `--ignorefile .github/trivy-exceptions.txt` passed **only** to the container vulnerability scan job in `.github/workflows/security-scans.yml`. The core-qualification fixable-CRITICAL Trivy gate and the release-gate scans are unchanged. The base was bumped to the current digest in the same PR, which cleared 18 of the 28 findings; these seven have no vendor fix to apply.

Common record fields for all seven exceptions below (each per-CVE record adds only its finding-specific fields):

| Field | Record |
|---|---|
| Scanner | Trivy v0.77.0, `HIGH,CRITICAL` gate (`security-scans.yml`) |
| Affected artifact | `arima-rust-api` + `arima-outbox-worker` runtime stage, `debian:bookworm-slim@sha256:8fc23199…` (debian 12.15) |
| Owner | Repository owner (`nyeinpyaesone-ui`) |
| Expiry | 2027-06-30 — must be reviewed before expiry; expired entries fail review and must not linger. Any runtime-base change re-triggers this review |
| Compensating control | Both images run non-root (uid/gid 10001, CI-verified invariant) with a minimal install: no package manager, systemd, or interactive shell at runtime (PID 1 is the API/worker binary). All seven findings are local-only vectors, unreachable from the network-exposed API surface. Base image is digest-pinned |
| Approval | Repository owner approved 2026-12-21 ("execute" instruction on the PR #129 thread); scanner configuration change ships in the same commit as this record |

### CVE-2023-45853 — `zlib1g` (Trivy, CRITICAL)

| Field | Record |
|---|---|
| Advisory / finding | CVE-2023-45853 / zlib integer overflow and resultant heap-based buffer overflow (minizip/unzip vector), `Trivy` |
| Severity | CRITICAL — Debian status `will_not_fix` |
| Justification | The vulnerable code path is zlib's contrib/minizip unzip API, which the runtime images do not include or invoke; `zlib1g` is linked by base libraries only. Debian has explicitly declined to fix; no vendor remediation exists to apply |

### CVE-2025-69720 — `libtinfo6`, `ncurses-base` (Trivy, HIGH)

| Field | Record |
|---|---|
| Advisory / finding | CVE-2025-69720 / ncurses buffer overflow, `Trivy` |
| Severity | HIGH — Debian status `affected` (no fix published) |
| Justification | The images run no ncurses-based terminal-UI applications; the vulnerable library surface is not exercised at runtime |

### CVE-2026-16742 — `libsystemd0`, `libudev1` (Trivy, HIGH)

| Field | Record |
|---|---|
| Advisory / finding | CVE-2026-16742 / systemd-homed local privilege escalation, `Trivy` |
| Severity | HIGH — Debian status `fix_deferred` |
| Justification | systemd/systemd-homed is not installed or executed in either image (PID 1 is the API/worker binary); the vulnerable component cannot run |

### CVE-2026-41992 — `gzip` (Trivy, HIGH)

| Field | Record |
|---|---|
| Advisory / finding | CVE-2026-41992 / gzip information disclosure via global buffer, `Trivy` |
| Severity | HIGH — no Debian fix published |
| Justification | `gzip` is not invoked at runtime in either image |

### CVE-2026-54369 — `libacl1` (Trivy, HIGH)

| Field | Record |
|---|---|
| Advisory / finding | CVE-2026-54369 / ACL symlink-traversal privilege escalation via libacl, `Trivy` |
| Severity | HIGH — no Debian fix published |
| Justification | Exploitation requires local ACL manipulation by an attacker with container access; the images are non-root with no local-access surface |

### CVE-2026-91094 — `dpkg` (Trivy, HIGH)

| Field | Record |
|---|---|
| Advisory / finding | CVE-2026-91094 / dpkg arbitrary file modification or deletion, `Trivy` |
| Severity | HIGH — Debian status `fix_deferred` |
| Justification | `dpkg` executes only during image build, never at runtime; the runtime container is non-root |

### CVE-2026-9538 — `perl-base` (Trivy, HIGH)

| Field | Record |
|---|---|
| Advisory / finding | CVE-2026-9538 / perl-Archive-Tar denial of service, `Trivy` |
| Severity | HIGH — Debian status `fix_deferred` |
| Justification | Perl is not used by the runtime services in either image |

## Active exceptions — Trivy base-image findings (added 2026-12-29)

The same digest-pinned `debian:bookworm-slim` runtime base (digest `sha256:8fc23199a66929a35c183c2592c022cd5a99f07fd512fc0e1b9cee4b7329fe2c`, debian 12.15) carries one further advisory for which Debian has published no fix (`vulnerable` in every release, including the security update). It was surfaced by the container vulnerability scan on PR #169 (the only open dependabot PR touching `rust-api/Cargo.lock`) and confirmed failing on `main` push scans on 2026-12-23 and 2026-12-27 — it is a pre-existing base-image finding, not caused by PR #169. It affects the `arima-rust-api` and `arima-outbox-worker` images and is ignored via the same scoped `--ignorefile .github/trivy-exceptions.txt` passed **only** to the container vulnerability scan job in `.github/workflows/security-scans.yml`. The core-qualification fixable-CRITICAL Trivy gate and the release-gate scans are unchanged.

Common record fields for the exception below (per-CVE record adds only its finding-specific fields):

| Field | Record |
|---|---|
| Scanner | Trivy v0.77.0, `HIGH,CRITICAL` gate (`security-scans.yml`) |
| Affected artifact | `arima-rust-api` + `arima-outbox-worker` runtime stage, `debian:bookworm-slim@sha256:8fc23199…` (debian 12.15) |
| Owner | Repository owner |
| Expiry | 2027-06-30 — must be reviewed before expiry; expired entries fail review and must not linger. Any runtime-base change re-triggers this review |
| Compensating control | Both images run non-root (uid/gid 10001, CI-verified invariant) with a minimal install: no package manager, systemd, or interactive shell at runtime (PID 1 is the API/worker binary). The finding is a local-only, high-complexity vector requiring CP1255-encoded input (see the per-CVE record); CISA SSVC records exploitation none and not automatable. Base image is digest-pinned |
| Approval | Repository owner approved 2026-12-29 ("continue" instruction on the PR #175 discussion, after review of the record summary and its CI evidence: container scan passing via this exception, qualification green); record authored 2026-12-29, approval recorded in the follow-up commit on the same branch |

### CVE-2026-146838 — `libc-bin`, `libc6` (Trivy, HIGH)

| Field | Record |
|---|---|
| Advisory / finding | CVE-2026-146838 / glibc `wcrtomb`/`wcsrtombs` buffer overflow when the output buffer is sized from MB_CUR_MAX for the CP1255 charset — used only by the `yi_US` locale — `Trivy` |
| Severity | HIGH (CVSS 3.1: 7.4, AV:L/AC:H) — NVD status `Awaiting Analysis`; CISA SSVC: exploitation none, automatable no |
| Justification | The overflow requires local, high-complexity CP1255-encoded input through `wcrtomb`/`wcsrtombs`; CP1255 is used only by the `yi_US` locale, which the runtime images neither generate nor use (services run under C.UTF-8/POSIX and never handle CP1255 input). No vendor remediation exists: Debian bookworm is vulnerable in every release including the 2.36-9+deb12u15 security update (Debian bug #1157142); trixie is marked `<no-dsa>` (Minor issue); the fix (glibc 2.43-10) exists only in unstable — inapplicable to the pinned bookworm-slim base. Re-review if Debian ships a fixed bookworm glibc, the NVD status changes from `Awaiting Analysis`, or the runtime base changes |
