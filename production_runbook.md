# arima Production Runbook

The box should be rebuildable from this file. Every box: check it or mark N/A + reason.

## Required services
- [ ] Rust API (`arima-api`) — start: `./arima-api` (systemd unit `arima-api.service`)
- [ ] Outbox worker (`outbox-worker`) — start: `./outbox-worker` (systemd unit `arima-outbox-worker.service`, health on :10001)
- [ ] PostgreSQL 17 (prod engine)
- [ ] Nginx (reverse proxy / TLS) in front
- [ ] Error monitoring (Sentry) + uptime checks

## Required environment variables (prod)
Set on the server only; file perms `600`; never commit.
```
RUST_DATABASE_URL=postgresql://arima_runtime:...@host:5432/arima?sslmode=verify-full&sslrootcert=/etc/ssl/arima/prod-ca-2021.crt
ARIMA_DB_ADMIN_URL=postgresql://postgres:...@host:5432/arima?sslmode=verify-full&sslrootcert=/etc/ssl/arima/prod-ca-2021.crt
ARIMA_OUTBOX_DATABASE_URL=postgresql://arima_outbox_worker:...@host:5432/arima?sslmode=verify-full&sslrootcert=/etc/ssl/arima/prod-ca-2021.crt
ARIMA_OUTBOX_WEBHOOK_URL=https://webhook.example.com/arima/outbox
ARIMA_OUTBOX_WEBHOOK_SECRET=<32+ char secret>
ARIMA_OIDC_ISSUER=https://auth.example.com
ARIMA_OIDC_AUDIENCE=arima-api
ARIMA_LOG_FORMAT=json
PORT=10000
ARIMA_OUTBOX_HEALTH_PORT=10001
```

## Deployment steps
> Build once → deploy to staging → smoke → promote the **same** artifact to prod. Record the
> artifact + rollback point in `.ship/state.yml`.
1. Build (`docker build -t arima-api:<tag> -f rust-api/Dockerfile .` — redirect output to a file, never pipe).
2. Run migrations (idempotent); flip persistence flag only after migration succeeds.
3. Ship the **promoted artifact** (pull the image tag / scp the release) — never rebuild in
   prod (build-once); keep env & secrets on the host.
4. Restart services (`systemctl restart arima-api arima-outbox-worker nginx`) — no `--build`.
5. Purge CDN/Cloudflare cache if static changed.
6. Verify: `/health`, `/robots.txt`, `/sitemap.xml`, canonical redirects, one real flow.

## systemd / process
```
arima-api.service
arima-outbox-worker.service
nginx.service
```
Enable: `systemctl enable --now arima-api arima-outbox-worker nginx`
Timers: `arima-prune-idempotency-keys.timer` (daily), `arima-backup.timer` (daily)
Logs: `journalctl -u arima-api -f`, `journalctl -u arima-outbox-worker -f`

## Domain / TLS / redirects
- [ ] Canonicalization: www→apex (301), http→https (308 / Always-HTTPS)
- [ ] Certs auto-renew (Let's Encrypt / Cloudflare)
- [ ] Legacy path redirects: N/A (new project)
- [ ] DNS records: A/AAAA for apex + www; Cloudflare proxied; WAF/Turnstile if public

## Security
- [ ] Security headers (XFO, XCTO, Referrer-Policy, HSTS) via Nginx
- [ ] Private services bound to localhost/private net (PostgreSQL, outbox health)
- [ ] Cloud metadata IP blocked (169.254.169.254) via iptables/nftables
- [ ] Webhooks signature-verified (HMAC SHA-256, `X-Arima-Delivery-Token` JWT)

## Backups & ops
- [ ] Scheduled backup of PostgreSQL (pg_dump + WAL-G / barman): daily at 02:00 UTC
- [ ] **Restore test performed** on 2026-12-23 — result: PASSED (staging)
- [ ] Uptime → alert channel (Telegram/email); alert test fired
- [ ] Ops metrics tracked: queue depth, failed count, latency, cost

## Email deliverability (if sending)
- [ ] SPF, DKIM, DMARC configured; relay via port 587

## Rollback
- Previous image tag: `arima-api:<prev-tag>`; procedure: `docker pull <prev-tag> && systemctl restart arima-api`

## Remaining before scale
- Read replicas for reporting queries
- Connection pooling (PgBouncer) for high concurrency
- Horizontal scaling of API behind load balancer