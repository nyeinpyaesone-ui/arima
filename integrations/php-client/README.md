# ARIMA PHP API client

A small Composer library for PHP applications that integrate with the canonical
ARIMA Rust/Axum API. It is an HTTP client only: it does not implement ERP
business rules, connect to PostgreSQL, call Supabase tables, or provision
tenant memberships.

## Requirements

- PHP 8.5+
- Composer 2
- Guzzle 7

## Install

From this directory:

```bash
composer install
```

For an application consuming this package from a Git repository, configure a
VCS repository in the consuming application's Composer configuration and
require `arima/erp-api-client`. The package is not published to Packagist.

## Configure

```php
use Arima\ErpApi\Client;
use GuzzleHttp\Client as GuzzleClient;

$api = new Client(
    baseUrl: getenv('ARIMA_API_BASE_URL') ?: 'http://127.0.0.1:10000',
    http: new GuzzleClient(),
    accessToken: $userAccessToken,
);
```

Use the user's Supabase OIDC access token. The client forwards it unchanged as
a bearer token; it does not decode or trust tenant claims. Rust verifies the
signature, issuer, audience, expiry, subject and tenant claim, then resolves
local tenant membership and permissions. Do not use a Supabase service-role
key as a user token.

## Requests

```php
$identity = $api->me(); // GET /api/v1/me
$suppliers = $api->get('/procurement/suppliers', ['limit' => 50]);

$created = $api->post(
    '/procurement/suppliers',
    ['name' => 'Example Supplier'],
    'supplier-create-0001',
);
```

Identity is currently exposed at `/api/v1/me`; ERP business routes such as
`/procurement/suppliers`, `/sales/orders`, and `/finance/receivables` are
mounted at the API origin exactly as documented. The client deliberately
preserves those paths. See
[`docs/integration/API-CONTRACT.md`](../../docs/integration/API-CONTRACT.md).

## Safety behavior

- HTTPS is required except for loopback development hosts.
- Redirects are disabled so bearer tokens are not forwarded to another origin.
- Every non-read request requires an 8–200 character `Idempotency-Key`.
- No automatic retries are performed. A caller may retry a mutation only with
  the same key and exactly the same logical payload, subject to the API's
  idempotency contract.
- Requests have bounded total and connection timeouts.
- Non-2xx responses throw `ApiException` with status, raw body and headers.
  Transport failures throw `TransportException`.
- Tokens are held only in the client instance's memory. Do not log request
  headers or persist access tokens in source control.

## Test

```bash
composer validate --strict
composer update --no-interaction --prefer-dist
composer test
```

Tests use Guzzle's mock handler; they do not require a live ERP or Supabase
environment. API integration and tenant-isolation qualification must still be
run against a disposable ARIMA staging stack before production use.
