# ARIMA PHP API client

A Composer library for PHP applications integrating with the canonical ARIMA Rust/Axum API. It is an HTTP client and domain-service adapter only: it does not implement ERP business rules, connect to PostgreSQL, call Supabase tables, or provision tenant memberships.

## Requirements and installation

- PHP 8.5+, Composer 2 and Guzzle 7.
- Install the nested package using a Composer path repository in the consuming application.
- Run composer install, composer validate --strict and composer test from this directory.

## Install

From the consuming application's composer.json, add a path repository:

    {
      "repositories": [{
        "type": "path",
        "url": "./integrations/php-client",
        "options": { "symlink": true }
      }],
      "require": { "arima/erp-api-client": "^0.1.0" }
    }

Then run composer install. For an application outside this checkout, point the path repository at the local checkout. The nested package is not automatically discoverable as a Packagist package from the monorepo root.

## Configure

    use Arima\ErpApi\Client;
    use Arima\ErpApi\Services\FinanceService;
    use GuzzleHttp\Client as GuzzleClient;

    $client = new Client(
        baseUrl: getenv('ARIMA_API_BASE_URL') ?: 'http://127.0.0.1:8080',
        http: new GuzzleClient(),
        accessToken: $userOidcAccessToken,
    );
    $finance = new FinanceService($client);
    $periods = $finance->accountingPeriods(['status' => 'open']);

The client forwards the user's Supabase OIDC access token unchanged. Rust validates the token and resolves tenant membership and permissions. Never pass a Supabase service-role key as a user token.

## Domain services

- ProcurementService: suppliers, purchase orders, approvals, goods receipts and purchase returns.
- SalesService: customers, orders, confirmation, shipments and sales returns.
- FinanceService: sales/supplier invoices, customer receipts, supplier payments, accounts, periods and bank accounts.

Each service maps only to routes documented in docs/integration/API-CONTRACT.md. Responses remain decoded API JSON values. Every mutation requires an 8–200 character idempotency key; mutations are never retried automatically.

## Security and responsibility boundaries

- HTTPS is required except for loopback development hosts.
- Redirects are disabled and bearer tokens are not logged or persisted.
- No client-supplied tenant identifier is used for authorization.
- Decimal monetary and quantity values must be sent as strings; do not use PHP floats for ERP money or stock arithmetic.
- Rust API and PostgreSQL remain authoritative for permissions, business validation, transactions, audit and idempotency.
- No PHP database connection, duplicate posting logic, service-role token, or privileged cross-tenant access is provided.

## Tests

Run composer validate --strict --no-check-publish and composer test. Tests use Guzzle mock handlers and do not require a live ERP or Supabase environment. API integration and tenant-isolation qualification must still run against a disposable staging stack before production use.
