# ADR-014: Release, container and staging hardening policy

- Status: Accepted
- Date: 2026-12-15
- Related: ADR-011, `docs/software/operations/KUBERNETES-STAGING-PLAN.md`

## Context

The Rust API and outbox worker images currently use Debian slim runtime bases, run as numeric
UID/GID `10001:10001`, and are built from locked Cargo inputs. Release publishing still tags
`:latest`, marks GitHub releases as latest, does not capture digests in a machine-readable
manifest, and does not run vulnerability scans or emit SBOM/provenance attestations. Staging
manifests intentionally contain zero-digest placeholders; a default-deny NetworkPolicy
manifest is checked in, while approved narrow staging exceptions remain owner-supplied.

## Decision

1. **Runtime base:** keep `debian:bookworm-slim` as a dated v0.1.0 exception instead of moving
   immediately to distroless. It supplies CA certificates and minimal runtime libraries while
   retaining a shell-free numeric runtime contract via `USER 10001:10001`; the images do not
   install a package manager or shell in the application layer beyond the base image's
   contents. Re-evaluate distroless/slim minimalism after staging qualification, no later than
   2027-06-30.
2. **Container contract:** both `rust-api/Dockerfile` and `Dockerfile.outbox-worker` use
   `rust:1.100.1-bookworm` builders with `--locked` builds, copy only required source inputs,
   include OCI image labels (source, version, revision, created, title, description), run as
   `10001:10001`, and must work with a read-only root filesystem and dropped capabilities.
   Health verification uses the process health endpoints (`/health/startup`, `/health/live`,
   `/health/ready` for the API; `/health/live`, `/health/ready` for the worker) from CI/Kubernetes
   probes rather than an in-image package installing curl/health tools.
3. **Release identity:** release workflows publish immutable version tags only; never push
   `:latest` or mark a release as GitHub `latest`. The release job emits a release manifest JSON
   containing the source commit, both registry digests, the Alembic head, exact validation
   evidence (run id/URL and required checks), and SBOM/provenance attestations produced by
   Buildx. Image deployment references must use `@sha256:<digest>`.
4. **Security scans:** CI runs pinned `cargo audit` against `rust-api/Cargo.lock` and pinned
   Trivy scans against both built images, failing on HIGH/CRITICAL vulnerabilities. Exceptions
   require a documented, reviewed policy file entry (`.github/security-exceptions.md`) with
   owner, expiry date and justification; no silent ignores.
5. **Staging preflight:** the checked-in Kustomize manifests remain intentionally
   non-deployable templates with zero-digest placeholders. A dedicated preflight rejects zero
   or missing digests, mutable tags/non-digest refs, missing restricted security settings/probes,
   missing or unsafe CronJob workloads, and a missing default-deny NetworkPolicy; it also
   rejects empty, wildcard or broad NetworkPolicy exception rules. Defining and qualifying the staging CNI,
   PostgreSQL/DNS/webhook destinations, and narrow NetworkPolicy exceptions remains a hard
   deployment prerequisite; no broad `0.0.0.0/0` egress is permitted.
6. **Production boundary:** this policy authorizes repository artifacts and isolated staging
   qualification only. It does not authorize image publishing from untrusted branches, staging
   deployment, production cutover, secret rotation or cluster changes without explicit approval.

## Consequences

- Release notes/manifests become auditable without relying on mutable tags; clients must resolve
  the release manifest or registry digest for deployment.
- Scan failures block CI/release unless a time-bound documented exception exists.
- Staging cannot be applied blindly from the repository; `scripts/operations/staging-deploy-preflight.py`
  must pass against an operator-rendered manifest with real digests and the checked-in
  default-deny NetworkPolicy, while the live cluster requires an approved default-deny policy
  and narrow exceptions.
