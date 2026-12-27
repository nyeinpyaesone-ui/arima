# Phase 9 monitoring template — populate after deploy (phase 8 complete)

## Uptime checks
- Target: $BASE_URL/health/ready (from phase 8 smoke test)
- Alert channel: $ALERT_CHANNEL (owner-supplied, see `.ship/handoffs/7-provision.yml` — phase-7 owner inputs)
- Test: trigger a test alert to verify firing

## Error monitoring
- Sentry/logs: $SENTRY_DSN (if configured)
- Check: no unhandled spikes in 24h window

## Ops metrics
- Queue depth: outbox worker pending/failed/leased counts
- Processing: outbox delivery success/failure rate
- Latency: /health/ready response time p95
- Cost: staging cluster compute spend

## DORA-style signals (private feedback, NOT targets)
Record in .ship/state.yml.signals:
  - deploy_frequency: <deploys per week>
  - change_fail_rate: <failed deploys / total deploys>
  - recovery_time: <mean time to recover from failed deploy>

## Incident cadence
- Each incident/regression → ROADMAP.md "Next" item (prioritized)
- Each lesson → CONSTITUTION.md "## Learned rules" one-line `-` bullet
- Dated monitoring/<date>.md or monitoring/latest.md
