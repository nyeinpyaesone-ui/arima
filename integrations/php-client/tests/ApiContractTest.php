<?php

declare(strict_types=1);

namespace Arima\ErpApi\Tests;

use Arima\ErpApi\ApiException;
use Arima\ErpApi\Client;
use Arima\ErpApi\TransportException;
use GuzzleHttp\Client as GuzzleClient;
use GuzzleHttp\Exception\ConnectException;
use GuzzleHttp\Handler\MockHandler;
use GuzzleHttp\HandlerStack;
use GuzzleHttp\Middleware;
use GuzzleHttp\Psr7\Request;
use GuzzleHttp\Psr7\Response;
use InvalidArgumentException;
use JsonException;
use PHPUnit\Framework\TestCase;
use UnexpectedValueException;

final class ApiContractTest extends TestCase
{
    public function test_error_envelope_and_request_correlation_headers_are_preserved(): void
    {
        $history = [];
        $envelope = [
            'type' => 'about:blank',
            'title' => 'Conflict',
            'status' => 409,
            'code' => 'CONFLICT',
            'detail' => 'Duplicate supplier code.',
            'trace_id' => 'req-409-conflict',
        ];
        $client = $this->client(
            [
                new Response(
                    409,
                    [
                        'Content-Type' => 'application/problem+json',
                        'X-Request-Id' => 'req-409-conflict',
                    ],
                    json_encode($envelope, JSON_THROW_ON_ERROR),
                ),
            ],
            $history,
            token: 'signed-user-token',
        );

        try {
            $client->get('/api/v1/procurement/suppliers');
            self::fail('Expected API exception.');
        } catch (ApiException $exception) {
            self::assertSame(409, $exception->statusCode);
            self::assertSame($envelope, $exception->json());
            self::assertSame(['req-409-conflict'], $this->responseHeader($exception->responseHeaders, 'X-Request-Id'));
            self::assertStringContainsString('"code":"CONFLICT"', $exception->responseBody);
        }

        self::assertCount(1, $history);
        self::assertSame('Bearer signed-user-token', $history[0]['request']->getHeaderLine('Authorization'));
    }

    public function test_non_json_and_empty_error_bodies_are_preserved_with_null_json(): void
    {
        $client = $this->client([
            new Response(502, ['Content-Type' => 'text/html'], '<html>bad gateway</html>'),
            new Response(503, [], ''),
        ]);

        foreach (
            [
                [502, '<html>bad gateway</html>'],
                [503, ''],
            ] as [$status, $body]
        ) {
            try {
                $client->get('/api/v1/me');
                self::fail('Expected API exception.');
            } catch (ApiException $exception) {
                self::assertSame($status, $exception->statusCode);
                self::assertSame($body, $exception->responseBody);
                self::assertNull($exception->json());
            }
        }
    }

    public function test_success_bodies_must_be_empty_or_json(): void
    {
        $history = [];
        $client = $this->client(
            [
                new Response(204),
                new Response(200, ['Content-Type' => 'text/html'], '<html>not json</html>'),
            ],
            $history,
        );

        self::assertNull($client->request('GET', '/api/v1/me'));

        try {
            $client->get('/api/v1/me');
            self::fail('Expected non-JSON success response to fail.');
        } catch (UnexpectedValueException $exception) {
            self::assertSame('ARIMA API returned a non-JSON response.', $exception->getMessage());
            self::assertInstanceOf(JsonException::class, $exception->getPrevious());
        }

        self::assertCount(2, $history);
    }

    public function test_transport_failures_are_typed_without_exposing_credentials(): void
    {
        $history = [];
        $stack = HandlerStack::create(new MockHandler([
            new ConnectException(
                'Connection refused with Authorization: Bearer secret-token-value',
                new Request('GET', 'https://erp.example.test/api/v1/me'),
            ),
        ]));
        $stack->push(Middleware::history($history));
        $client = new Client(
            'https://erp.example.test',
            new GuzzleClient(['handler' => $stack]),
            'secret-token-value',
        );

        try {
            $client->me();
            self::fail('Expected transport exception.');
        } catch (TransportException $exception) {
            self::assertSame('ARIMA API transport failed.', $exception->getMessage());
            self::assertStringNotContainsString('secret-token-value', $exception->getMessage());
            self::assertInstanceOf(ConnectException::class, $exception->getPrevious());
        }

        self::assertCount(1, $history);
    }

    public function test_timeouts_redirect_blocking_and_auth_overrides_are_forwarded(): void
    {
        $history = [];
        $stack = HandlerStack::create(new MockHandler([
            new Response(302, ['Location' => 'https://other.example.test/steal'], ''),
        ]));
        $stack->push(Middleware::history($history));
        $http = new GuzzleClient([
            'handler' => $stack,
            'headers' => ['Authorization' => 'Bearer inherited-token'],
            'auth' => ['stale-user', 'stale-password'],
        ]);
        $client = new Client('https://erp.example.test', $http, 'fresh-token', 5.5, 2.5);

        try {
            $client->get('/api/v1/me');
            self::fail('Expected redirect response to be rejected instead of followed.');
        } catch (ApiException $exception) {
            self::assertSame(302, $exception->statusCode);
        }

        self::assertCount(1, $history);
        $options = $history[0]['options'];
        self::assertSame(5.5, $options['timeout']);
        self::assertSame(2.5, $options['connect_timeout']);
        self::assertFalse($options['allow_redirects']);
        self::assertFalse($options['http_errors']);
        self::assertNull($options['auth']);
        self::assertSame('application/json', $history[0]['request']->getHeaderLine('Accept'));
        self::assertSame('Bearer fresh-token', $history[0]['request']->getHeaderLine('Authorization'));
    }

    public function test_failed_calls_are_not_retried_automatically(): void
    {
        $history = [];
        $client = $this->client(
            [
                new Response(503, [], '{"code":"SERVICE_UNAVAILABLE"}'),
                new Response(200, [], '{"ok":true}'),
            ],
            $history,
        );

        try {
            $client->get('/api/v1/me');
            self::fail('Expected service-unavailable response to fail.');
        } catch (ApiException $exception) {
            self::assertSame(503, $exception->statusCode);
            self::assertSame(['code' => 'SERVICE_UNAVAILABLE'], $exception->json());
        }

        self::assertCount(1, $history);
    }

    public function test_all_mutation_methods_require_a_bounded_single_line_idempotency_key(): void
    {
        $history = [];
        $client = $this->client(
            [
                new Response(200, [], '{}'),
                new Response(204),
            ],
            $history,
        );

        $client->request('PATCH', '/api/v1/procurement/suppliers/1', ['name' => 'Updated'], 'patch-key-12345');
        $client->request('DELETE', '/api/v1/procurement/suppliers/1', null, 'delete-key-12345');

        self::assertSame('PATCH', $history[0]['request']->getMethod());
        self::assertSame('patch-key-12345', $history[0]['request']->getHeaderLine('Idempotency-Key'));
        self::assertSame('{"name":"Updated"}', (string) $history[0]['request']->getBody());
        self::assertSame('DELETE', $history[1]['request']->getMethod());
        self::assertSame('delete-key-12345', $history[1]['request']->getHeaderLine('Idempotency-Key'));
        self::assertSame('', (string) $history[1]['request']->getBody());

        foreach (['1234567', str_repeat('a', 201), "valid-key-123\r\nX-Injected: yes"] as $invalidKey) {
            try {
                $client->request('POST', '/api/v1/sales/orders', [], $invalidKey);
                self::fail('Expected invalid idempotency key to be rejected.');
            } catch (InvalidArgumentException $exception) {
                self::assertSame(
                    'Mutations require an Idempotency-Key of 8 to 200 characters.',
                    $exception->getMessage(),
                );
            }
        }

        try {
            $client->request('GET', '/api/v1/me', null, 'get-key-12345678');
            self::fail('Expected read request with an idempotency key to be rejected.');
        } catch (InvalidArgumentException $exception) {
            self::assertSame(
                'Idempotency-Key is only accepted for mutation requests.',
                $exception->getMessage(),
            );
        }

        self::assertCount(2, $history);
    }

    public function test_query_parameters_are_encoded_without_rewriting_the_path(): void
    {
        $history = [];
        $client = $this->client([new Response(200, [], '{}')], $history);

        $client->get('/api/v1/procurement/purchase-orders', [
            'limit' => 20,
            'search' => 'a b/c',
            'omitted' => null,
        ]);

        $uri = $history[0]['request']->getUri();
        parse_str($uri->getQuery(), $query);
        self::assertSame('/api/v1/procurement/purchase-orders', $uri->getPath());
        self::assertSame(['limit' => '20', 'search' => 'a b/c'], $query);
    }

    public function test_health_and_identity_helpers_use_exact_contract_paths(): void
    {
        $history = [];
        $client = $this->client(
            [
                new Response(200, [], '{"status":"alive"}'),
                new Response(200, [], '{"status":"ready"}'),
                new Response(200, [], '{"user_id":"u"}'),
                new Response(200, [], '{"status":"started"}'),
            ],
            $history,
        );

        self::assertSame(['status' => 'alive'], $client->live());
        self::assertSame(['status' => 'ready'], $client->ready());
        self::assertSame(['user_id' => 'u'], $client->me());
        self::assertSame(['status' => 'started'], $client->request('GET', '/health/startup'));

        self::assertSame(
            ['/health/live', '/health/ready', '/api/v1/me', '/health/startup'],
            array_map(
                static fn (array $entry): string => $entry['request']->getUri()->getPath(),
                $history,
            ),
        );
        foreach ($history as $entry) {
            self::assertSame('', $entry['request']->getHeaderLine('Authorization'));
        }
    }

    public function test_base_urls_and_paths_enforce_origin_and_path_boundaries(): void
    {
        foreach (['http://localhost:8080', 'http://127.0.0.1:8080', 'http://[::1]:8080'] as $baseUrl) {
            self::assertInstanceOf(Client::class, new Client($baseUrl, new GuzzleClient()));
        }

        foreach (
            [
                '',
                'not-a-url',
                'ftp://erp.example.test',
                'https://user:pass@erp.example.test',
                'https://erp.example.test/api',
                'https://erp.example.test?tenant=other',
                'https://erp.example.test#fragment',
            ] as $baseUrl
        ) {
            try {
                new Client($baseUrl, new GuzzleClient());
                self::fail('Expected invalid base URL to be rejected.');
            } catch (InvalidArgumentException) {
                self::assertTrue(true);
            }
        }

        $history = [];
        $client = $this->client([new Response(200, [], '{}')], $history);
        foreach (
            [
                'api/v1/me',
                'https://evil.example.test/api/v1/me',
                '//evil.example.test/api/v1/me',
                '/api/v1/procurement/suppliers?tenant=other',
                '/api/v1\\admin',
                "/api/v1/me\r\nX-Injected: yes",
                '/api/v1/../admin',
                '/api/v1/%2e%2e/admin',
            ] as $path
        ) {
            try {
                $client->get($path);
                self::fail('Expected invalid API path to be rejected.');
            } catch (InvalidArgumentException) {
                self::assertTrue(true);
            }
        }

        self::assertCount(0, $history);
    }

    public function test_invalid_tokens_and_timeouts_are_rejected_before_requests(): void
    {
        $http = new GuzzleClient();

        foreach (['', '   ', "token\r\nX-Injected: yes", "token\n"] as $token) {
            try {
                new Client('https://erp.example.test', $http, $token);
                self::fail('Expected invalid access token to be rejected.');
            } catch (InvalidArgumentException) {
                self::assertTrue(true);
            }
        }

        foreach ([[0.0, 1.0], [-1.0, 1.0], [1.0, 0.0], [1.0, 2.0]] as [$total, $connect]) {
            try {
                new Client('https://erp.example.test', $http, null, $total, $connect);
                self::fail('Expected invalid timeout configuration to be rejected.');
            } catch (InvalidArgumentException) {
                self::assertTrue(true);
            }
        }

        $client = new Client('https://erp.example.test', $http, 'good-token');
        try {
            $client->setAccessToken("token\r\nInjected: yes");
            self::fail('Expected invalid replacement token to be rejected.');
        } catch (InvalidArgumentException) {
            self::assertTrue(true);
        }
    }

    public function test_standard_error_envelopes_use_http_status_as_exception_code(): void
    {
        $cases = [
            [400, 'INVALID_REQUEST', 'req-400'],
            [401, 'UNAUTHENTICATED', 'req-401'],
            [403, 'PERMISSION_DENIED', 'req-403'],
            [404, 'NOT_FOUND', 'req-404'],
            [409, 'CONFLICT', 'req-409'],
            [422, 'VALIDATION_FAILED', 'req-422'],
            [500, 'INTERNAL_ERROR', 'req-500'],
            [503, 'SERVICE_UNAVAILABLE', 'req-503'],
        ];
        $responses = [];
        foreach ($cases as [$status, $code, $traceId]) {
            $responses[] = new Response(
                $status,
                ['X-Request-Id' => $traceId],
                json_encode(
                    [
                        'type' => 'about:blank',
                        'title' => $code,
                        'status' => $status,
                        'code' => $code,
                        'trace_id' => $traceId,
                    ],
                    JSON_THROW_ON_ERROR,
                ),
            );
        }
        $client = $this->client($responses);

        foreach ($cases as [$status, $code, $traceId]) {
            try {
                $client->get('/api/v1/me');
                self::fail('Expected API exception.');
            } catch (ApiException $exception) {
                self::assertSame($status, $exception->statusCode);
                self::assertSame($status, $exception->getCode());
                self::assertSame($code, $exception->json()['code']);
                self::assertSame($traceId, $exception->json()['trace_id']);
                self::assertSame([$traceId], $this->responseHeader($exception->responseHeaders, 'X-Request-Id'));
            }
        }
    }

    public function test_idempotency_keys_at_length_boundaries_are_accepted(): void
    {
        $history = [];
        $client = $this->client(
            [
                new Response(201, [], '{}'),
                new Response(201, [], '{}'),
            ],
            $history,
        );
        $minimumKey = '12345678';
        $maximumKey = str_repeat('a', 200);

        $client->post('/api/v1/sales/orders', ['probe' => 'min'], $minimumKey);
        $client->post('/api/v1/sales/orders', ['probe' => 'max'], $maximumKey);

        self::assertSame($minimumKey, $history[0]['request']->getHeaderLine('Idempotency-Key'));
        self::assertSame($maximumKey, $history[1]['request']->getHeaderLine('Idempotency-Key'));
    }

    public function test_nested_payloads_preserve_decimal_strings_and_json_types(): void
    {
        $history = [];
        $client = $this->client([new Response(201, [], '{}')], $history);
        $payload = [
            'reference' => 'INV-001',
            'currency' => 'USD',
            'lines' => [
                ['quantity' => '1.250', 'unit_price' => '19.99', 'tax_rate' => '0.0000'],
            ],
            'memo' => null,
            'draft' => true,
        ];

        $client->post('/api/v1/sales/invoices', $payload, 'invoice-create-01');

        self::assertSame(
            '{"reference":"INV-001","currency":"USD","lines":[{"quantity":"1.250","unit_price":"19.99","tax_rate":"0.0000"}],"memo":null,"draft":true}',
            (string) $history[0]['request']->getBody(),
        );
    }

    public function test_transport_failure_is_not_retried(): void
    {
        $history = [];
        $stack = HandlerStack::create(new MockHandler([
            new ConnectException(
                'Connection refused',
                new Request('GET', 'https://erp.example.test/api/v1/me'),
            ),
            new Response(200, [], '{}'),
        ]));
        $stack->push(Middleware::history($history));
        $client = new Client('https://erp.example.test', new GuzzleClient(['handler' => $stack]), 'token');

        try {
            $client->get('/api/v1/me');
            self::fail('Expected transport exception.');
        } catch (TransportException $exception) {
            self::assertSame('ARIMA API transport failed.', $exception->getMessage());
        }

        self::assertCount(1, $history);
    }

    public function test_set_access_token_replaces_token_and_rejects_invalid_replacement(): void
    {
        $history = [];
        $client = $this->client(
            [
                new Response(200, [], '{}'),
                new Response(200, [], '{}'),
            ],
            $history,
        );

        $client->setAccessToken('replacement-token');
        $client->get('/api/v1/me');

        try {
            $client->setAccessToken("bad-token\r\nInjected: yes");
            self::fail('Expected invalid replacement token to be rejected.');
        } catch (InvalidArgumentException) {
            self::assertTrue(true);
        }

        $client->get('/api/v1/me');

        self::assertSame('Bearer replacement-token', $history[0]['request']->getHeaderLine('Authorization'));
        self::assertSame('Bearer replacement-token', $history[1]['request']->getHeaderLine('Authorization'));
    }

    public function test_trailing_slashes_in_base_url_are_normalized(): void
    {
        $history = [];
        $client = $this->client(
            [new Response(200, [], '{}')],
            $history,
            'https://erp.example.test///',
        );

        $client->get('/api/v1/me');

        self::assertSame('https://erp.example.test/api/v1/me', (string) $history[0]['request']->getUri());
    }

    public function test_head_and_options_are_read_methods_without_idempotency(): void
    {
        $history = [];
        $client = $this->client(
            [
                new Response(200),
                new Response(200),
            ],
            $history,
        );

        $client->request('HEAD', '/health/live');
        $client->request('OPTIONS', '/api/v1/me');

        self::assertSame('HEAD', $history[0]['request']->getMethod());
        self::assertSame('OPTIONS', $history[1]['request']->getMethod());
        foreach ($history as $entry) {
            self::assertSame('', $entry['request']->getHeaderLine('Idempotency-Key'));
            self::assertSame('', (string) $entry['request']->getBody());
        }
    }

    public function test_invalid_http_methods_are_rejected_before_network(): void
    {
        $history = [];
        $client = $this->client([new Response(200, [], '{}')], $history);

        foreach (['', 'GET POST', 'P@TCH', '123'] as $method) {
            try {
                $client->request($method, '/api/v1/me');
                self::fail('Expected invalid HTTP method to be rejected.');
            } catch (InvalidArgumentException $exception) {
                self::assertSame('Invalid HTTP method.', $exception->getMessage());
            }
        }

        self::assertCount(0, $history);
    }

    /**
     * @return list<string>|null
     */
    private function responseHeader(array $headers, string $name): ?array
    {
        foreach ($headers as $headerName => $values) {
            if (strcasecmp((string) $headerName, $name) === 0) {
                return array_values(array_map('strval', (array) $values));
            }
        }

        return null;
    }

    private function client(
        array $responses,
        array &$history = [],
        string $baseUrl = 'https://erp.example.test',
        ?string $token = null,
    ): Client {
        $stack = HandlerStack::create(new MockHandler($responses));
        $stack->push(Middleware::history($history));

        return new Client($baseUrl, new GuzzleClient(['handler' => $stack]), $token);
    }
}
