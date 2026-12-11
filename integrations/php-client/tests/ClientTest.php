<?php

declare(strict_types=1);

namespace Arima\ErpApi\Tests;

use Arima\ErpApi\ApiException;
use Arima\ErpApi\Client;
use GuzzleHttp\Client as GuzzleClient;
use GuzzleHttp\Handler\MockHandler;
use GuzzleHttp\HandlerStack;
use GuzzleHttp\Middleware;
use GuzzleHttp\Psr7\Response;
use InvalidArgumentException;
use PHPUnit\Framework\TestCase;

final class ClientTest extends TestCase
{
    public function test_get_propagates_bearer_token_and_query_without_rewriting_paths(): void
    {
        $history = [];
        $client = $this->client(
            [new Response(200, ['Content-Type' => 'application/json'], '{"items":[1]}')],
            $history,
            'https://erp.example.test',
            'signed-user-token',
        );

        self::assertSame(['items' => [1]], $client->get('/api/v1/procurement/suppliers', ['limit' => 20]));
        self::assertSame('https://erp.example.test/api/v1/procurement/suppliers?limit=20', (string) $history[0]['request']->getUri());
        self::assertSame('Bearer signed-user-token', $history[0]['request']->getHeaderLine('Authorization'));
        self::assertSame('', $history[0]['request']->getHeaderLine('Idempotency-Key'));
    }

    public function test_me_uses_the_explicit_api_v1_identity_path(): void
    {
        $history = [];
        $client = $this->client([new Response(200, [], '{"user_id":"u"}')], $history);

        self::assertSame(['user_id' => 'u'], $client->me());
        self::assertSame('/api/v1/me', $history[0]['request']->getUri()->getPath());
    }

    public function test_mutations_require_and_send_idempotency_key(): void
    {
        $history = [];
        $client = $this->client([new Response(201, [], '{"id":"created"}')], $history);

        self::assertSame(
            ['id' => 'created'],
            $client->post('/api/v1/procurement/suppliers', ['code' => 'SUP-001', 'name' => 'Example'], 'supplier-create-01'),
        );
        self::assertSame('supplier-create-01', $history[0]['request']->getHeaderLine('Idempotency-Key'));
        self::assertSame('POST', $history[0]['request']->getMethod());
        self::assertSame('{"code":"SUP-001","name":"Example"}', (string) $history[0]['request']->getBody());
    }

    public function test_mutation_without_idempotency_key_is_rejected_before_network_call(): void
    {
        $history = [];
        $client = $this->client([new Response(201, [], '{}')], $history);

        $this->expectException(InvalidArgumentException::class);
        try {
            $client->request('POST', '/api/v1/sales/orders', []);
        } finally {
            self::assertCount(0, $history);
        }
    }

    public function test_non_success_response_raises_typed_api_exception(): void
    {
        $client = $this->client([new Response(403, [], '{"code":"PERMISSION_DENIED"}')]);

        try {
            $client->get('/api/v1/finance/receivables');
            self::fail('Expected API exception.');
        } catch (ApiException $exception) {
            self::assertSame(403, $exception->statusCode);
            self::assertSame(['code' => 'PERMISSION_DENIED'], $exception->json());
        }
    }

    public function test_health_requests_can_be_made_without_a_user_token(): void
    {
        $history = [];
        $client = $this->client([new Response(200, [], '{"status":"alive"}')], $history);

        self::assertSame(['status' => 'alive'], $client->live());
        self::assertSame('', $history[0]['request']->getHeaderLine('Authorization'));
    }

    public function test_clear_access_token_stops_forwarding_credentials(): void
    {
        $history = [];
        $client = $this->client(
            [new Response(200, [], '{}')],
            $history,
            'https://erp.example.test',
            'token-to-clear',
        );
        $client->clearAccessToken();
        $client->get('/api/v1/me');

        self::assertSame('', $history[0]['request']->getHeaderLine('Authorization'));
    }

    public function test_cleared_token_suppresses_inherited_guzzle_authorization(): void
    {
        $history = [];
        $stack = HandlerStack::create(new MockHandler([
            new Response(200, [], '{}'),
            new Response(200, [], '{}'),
        ]));
        $stack->push(Middleware::history($history));
        $http = new GuzzleClient([
            'handler' => $stack,
            'headers' => ['Authorization' => 'Bearer stale-default-token'],
            'auth' => ['stale-user', 'stale-password'],
        ]);
        $client = new Client('https://erp.example.test', $http, 'current-user-token');
        $client->get('/api/v1/me');
        self::assertSame('Bearer current-user-token', $history[0]['request']->getHeaderLine('Authorization'));

        $client->clearAccessToken();
        $client->get('/api/v1/me');
        self::assertSame('', $history[1]['request']->getHeaderLine('Authorization'));
    }

    public function test_plain_http_is_restricted_to_loopback(): void
    {
        $this->expectException(InvalidArgumentException::class);
        new Client('http://erp.example.test', new GuzzleClient());
    }

    public function test_paths_reject_query_and_dot_segments(): void
    {
        $client = $this->client([new Response(200, [], '{}')]);

        try {
            $client->get('/procurement/suppliers?tenant=other');
            self::fail('Query strings must use the query argument.');
        } catch (InvalidArgumentException) {
            self::assertTrue(true);
        }

        $this->expectException(InvalidArgumentException::class);
        $client->get('/api/v1/procurement/%2e%2e/admin');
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
