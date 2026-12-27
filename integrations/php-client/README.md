# ARIMA PHP API client

A small Composer library for PHP applications that integrate with the canonical
ARIMA Rust/Axum API. It is an HTTP client only: it does not implement ERP
business rules, connect to PostgreSQL, call provider tables, or provision
tenant memberships.

## Requirements

- PHP 8.5+
- Composer 2
- Guzzle 7

## Install

From the monorepo root, install the nested package with a Composer path
repository in the consuming application's `composer.json`:

```json
{
  "repositories": [
    {
      "type": "path",
      "url": "./integrations/php-client",
      "options": { "symlink": true }
    }
  ],
  "require": {
    "arima/erp-api-client": "^0.1.0"
  }
}
```

Then run `composer install` from the consuming application's root. If the
application is outside this checkout, point the path repository at the
corresponding local checkout directory. The package is not published to
Packagist; a VCS repository at the monorepo root cannot discover this nested
manifest automatically.

## Configure

```php
use Arima\ErpApi\Client;
use GuzzleHttp\Client as GuzzleClient;

$api = new Client(
    baseUrl: getenv('ARIMA_API_BASE_URL') ?: 'http://127.0.0.1:8080',
    http: new GuzzleClient(),
    accessToken: $userAccessToken,
);
```

Use the user's OIDC access token. The client forwards it unchanged as
a bearer token; it does not decode or trust tenant claims. Rust verifies the
signature, issuer, audience, expiry, subject and tenant claim, then resolves
local tenant membership and permissions. Do not use a provider service-role
key as a user token.

## Requests

```php
$identity = $api->me(); // GET /api/v1/me
$suppliers = $api->get('/api/v1/procurement/suppliers', ['limit' => 50]);

$created = $api->post(
    '/api/v1/procurement/suppliers',
    ['code' => 'SUP-001', 'name' => 'Example Supplier'],
    'supplier-create-0001',
);
```

Identity is currently exposed at `/api/v1/me`; ERP business routes such as
`/api/v1/procurement/suppliers`, `/api/v1/sales/orders`, and
`/api/v1/finance/receivables` are mounted beneath `/api/v1`. The client
preserves those paths exactly. See
[`docs/software/integration/API-CONTRACT.md`](../../docs/software/integration/API-CONTRACT.md).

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
composer install --no-interaction --prefer-dist
composer validate --strict
composer test
```

Tests use Guzzle's mock handler; they do not require a live ERP or identity-provider
environment. `OpenApiEndpointTest` exercises every client-facing operation in
`api/openapi.yaml` and checks method, path, bearer-token and mutation-header
preservation. API integration and tenant-isolation qualification must still be
run against a disposable ARIMA staging stack before production use.
