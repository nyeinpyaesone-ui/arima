# Security Policy

## Supported versions

| Version | Supported          |
| ------- | ------------------ |
| 0.1.x   | :white_check_mark: |
| < 0.1   | :x:                |

## Reporting a vulnerability

**Please do not report security vulnerabilities through public GitHub issues.**

Report them privately via GitHub's
[repository security advisory](https://docs.github.com/en/code-security/security-advisories)
flow (the *Security* tab → *Report a vulnerability*).

Include, where you can:

- a description of the vulnerability and its impact,
- steps to reproduce or a proof of concept,
- affected versions/commit range,
- any suggested remediation.

We aim to acknowledge reports promptly, keep you informed through triage, and
credit reporters in the advisory unless you prefer anonymity. We ask for
coordinated disclosure: please give maintainers a reasonable opportunity to
ship a fix before publishing details.

## Existing security controls

This repository enforces several security controls in CI and at commit time:

- secret scanning on every staged diff (pre-commit gitleaks) and across full
  history in CI (`secret-scan.yml`),
- least-privilege workflow permissions, digest-pinned actions, no
  `pull_request_target`,
- tenant isolation with forced RLS and fail-closed authorization,
- dependency monitoring via Dependabot and container image scanning (Trivy),
- documented scan exceptions in
  [`.github/security-exceptions.md`](.github/security-exceptions.md).