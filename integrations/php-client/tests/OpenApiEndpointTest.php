<?php

declare(strict_types=1);

namespace Arima\ErpApi\Tests;

use Arima\ErpApi\Client;
use GuzzleHttp\Client as GuzzleClient;
use GuzzleHttp\Handler\MockHandler;
use GuzzleHttp\HandlerStack;
use GuzzleHttp\Middleware;
use GuzzleHttp\Psr7\Response;
use PHPUnit\Framework\Attributes\DataProvider;
use PHPUnit\Framework\TestCase;
use RuntimeException;

final class OpenApiEndpointTest extends TestCase
{
    /**
     * Exercise every documented client-facing operation with the generic
     * request builder. Endpoint-specific schemas are covered by the Rust API
     * contract tests; this suite proves the PHP client preserves each method,
     * path, bearer token and mutation idempotency header.
     */
    #[DataProvider('openApiOperations')]
    public function test_documented_endpoint_preserves_method_path_and_contract_headers(
        string $method,
        string $path,
    ): void {
        $concretePath = (string) preg_replace(
            '/\{[^}]+\}/',
            '11111111-1111-4111-8111-111111111111',
            $path,
        );
        $isMutation = !in_array($method, ['GET', 'HEAD', 'OPTIONS'], true);
        $history = [];
        $client = $this->client([new Response(200, ['Content-Type' => 'application/json'], '{}')], $history);

        $result = $client->request(
            $method,
            $concretePath,
            $isMutation ? ['probe' => 'value'] : null,
            $isMutation ? 'endpoint-'.substr(hash('sha256', $method.' '.$path), 0, 32) : null,
        );

        self::assertSame([], $result);
        self::assertCount(1, $history);
        self::assertSame($method, $history[0]['request']->getMethod());
        self::assertSame($concretePath, $history[0]['request']->getUri()->getPath());
        self::assertSame('application/json', $history[0]['request']->getHeaderLine('Accept'));
        self::assertSame('Bearer signed-user-token', $history[0]['request']->getHeaderLine('Authorization'));

        if ($isMutation) {
            self::assertSame(
                'endpoint-'.substr(hash('sha256', $method.' '.$path), 0, 32),
                $history[0]['request']->getHeaderLine('Idempotency-Key'),
            );
            self::assertSame('{"probe":"value"}', (string) $history[0]['request']->getBody());
        } else {
            self::assertSame('', $history[0]['request']->getHeaderLine('Idempotency-Key'));
            self::assertSame('', (string) $history[0]['request']->getBody());
        }
    }

    /**
     * @return array<string, array{string, string}>
     */
    public static function openApiOperations(): array
    {
        $specPath = dirname(__DIR__, 3).'/api/openapi.yaml';
        $lines = @file($specPath, FILE_IGNORE_NEW_LINES);
        if ($lines === false) {
            throw new RuntimeException("Cannot read API contract at {$specPath}.");
        }

        $operations = [];
        $currentPath = null;
        foreach ($lines as $line) {
            if (preg_match('/^\S/', $line) === 1) {
                $currentPath = null;
                continue;
            }

            if (preg_match('/^  (\/\S*):\s*$/', $line, $matches) === 1) {
                $currentPath = $matches[1];
                continue;
            }

            if (
                $currentPath !== null
                && self::isClientEndpoint($currentPath)
                && preg_match('/^    (get|post|put|patch|delete):\s*$/', $line, $matches) === 1
            ) {
                $method = strtoupper($matches[1]);
                $operations[$method.' '.$currentPath] = [$method, $currentPath];
            }
        }

        if ($operations === []) {
            throw new RuntimeException('No client-facing operations found in api/openapi.yaml.');
        }

        return $operations;
    }

    private static function isClientEndpoint(string $path): bool
    {
        return str_starts_with($path, '/api/v1/')
            || in_array($path, ['/', '/metrics', '/health/live', '/health/startup', '/health/ready'], true);
    }

    private function client(array $responses, array &$history): Client
    {
        $stack = HandlerStack::create(new MockHandler($responses));
        $stack->push(Middleware::history($history));

        return new Client(
            'https://erp.example.test',
            new GuzzleClient(['handler' => $stack]),
            'signed-user-token',
        );
    }
}
