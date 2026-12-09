<?php

declare(strict_types=1);

namespace Arima\ErpApi;

use GuzzleHttp\ClientInterface;
use GuzzleHttp\Exception\GuzzleException;
use InvalidArgumentException;
use JsonException;
use UnexpectedValueException;

final class Client
{
    private readonly string $baseUrl;
    private ?string $accessToken;

    public function __construct(
        string $baseUrl,
        private readonly ClientInterface $http,
        ?string $accessToken = null,
        private readonly float $timeoutSeconds = 10.0,
        private readonly float $connectTimeoutSeconds = 3.0,
    ) {
        $this->baseUrl = self::validateBaseUrl($baseUrl);
        if (
            $timeoutSeconds <= 0
            || $connectTimeoutSeconds <= 0
            || $connectTimeoutSeconds > $timeoutSeconds
        ) {
            throw new InvalidArgumentException(
                'Timeouts must be positive and connect timeout cannot exceed total timeout.',
            );
        }
        $this->setAccessToken($accessToken);
    }

    public function setAccessToken(?string $accessToken): void
    {
        if (
            $accessToken !== null
            && (trim($accessToken) === '' || preg_match('/[\r\n]/', $accessToken))
        ) {
            throw new InvalidArgumentException('Access token must be a non-empty single-line value.');
        }

        $this->accessToken = $accessToken === null ? null : trim($accessToken);
    }

    public function clearAccessToken(): void
    {
        $this->accessToken = null;
    }

    public function live(): mixed
    {
        return $this->request('GET', '/health/live');
    }

    public function ready(): mixed
    {
        return $this->request('GET', '/health/ready');
    }

    public function me(): mixed
    {
        return $this->request('GET', '/api/v1/me');
    }

    public function get(string $path, array $query = []): mixed
    {
        return $this->request('GET', $path, query: $query);
    }

    public function post(string $path, array $payload, string $idempotencyKey): mixed
    {
        return $this->request('POST', $path, $payload, $idempotencyKey);
    }

    /**
     * Send one API request. Mutations are never retried automatically.
     *
     * @param array<string, mixed>|null $payload
     * @param array<string, scalar|null> $query
     */
    public function request(
        string $method,
        string $path,
        ?array $payload = null,
        ?string $idempotencyKey = null,
        array $query = [],
    ): mixed {
        $method = strtoupper(trim($method));
        if (!preg_match('/^[A-Z]+$/', $method)) {
            throw new InvalidArgumentException('Invalid HTTP method.');
        }

        $path = self::validatePath($path);
        $isMutation = !in_array($method, ['GET', 'HEAD', 'OPTIONS'], true);
        $headers = ['Accept' => 'application/json'];

        // Explicitly override client-level defaults so a cleared token cannot
        // inherit another caller's Authorization header.
        $headers['Authorization'] = $this->accessToken === null
            ? ''
            : 'Bearer '.$this->accessToken;

        if ($isMutation) {
            $idempotencyKey = trim((string) $idempotencyKey);
            $length = strlen($idempotencyKey);
            if (
                $length < 8
                || $length > 200
                || preg_match('/[\r\n]/', $idempotencyKey)
            ) {
                throw new InvalidArgumentException(
                    'Mutations require an Idempotency-Key of 8 to 200 characters.',
                );
            }
            $headers['Idempotency-Key'] = $idempotencyKey;
        } elseif ($idempotencyKey !== null) {
            throw new InvalidArgumentException('Idempotency-Key is only accepted for mutation requests.');
        }

        $options = [
            'headers' => $headers,
            'http_errors' => false,
            'allow_redirects' => false,
            // Never inherit Guzzle's configured Basic/Digest auth credentials.
            'auth' => null,
            'timeout' => $this->timeoutSeconds,
            'connect_timeout' => $this->connectTimeoutSeconds,
        ];

        if ($payload !== null) {
            $options['json'] = $payload;
        }
        if ($query !== []) {
            $options['query'] = $query;
        }

        try {
            $response = $this->http->request($method, $this->baseUrl.$path, $options);
        } catch (GuzzleException $exception) {
            // Do not include request options or headers: they may contain credentials.
            throw new TransportException('ARIMA API transport failed.', previous: $exception);
        }

        $body = (string) $response->getBody();
        if ($response->getStatusCode() < 200 || $response->getStatusCode() >= 300) {
            throw new ApiException(
                $response->getStatusCode(),
                $body,
                $response->getHeaders(),
            );
        }

        if ($body === '') {
            return null;
        }

        try {
            return json_decode($body, true, 512, JSON_THROW_ON_ERROR);
        } catch (JsonException $exception) {
            throw new UnexpectedValueException(
                'ARIMA API returned a non-JSON response.',
                previous: $exception,
            );
        }
    }

    private static function validateBaseUrl(string $baseUrl): string
    {
        $baseUrl = rtrim(trim($baseUrl), '/');
        $parts = parse_url($baseUrl);

        if (
            $parts === false
            || !isset($parts['scheme'], $parts['host'])
            || array_intersect(['user', 'pass', 'query', 'fragment'], array_keys($parts)) !== []
            || (isset($parts['path']) && $parts['path'] !== '')
            || !in_array($parts['scheme'], ['https', 'http'], true)
        ) {
            throw new InvalidArgumentException(
                'Base URL must be an absolute HTTP(S) origin without credentials, path, query, or fragment.',
            );
        }

        if ($parts['scheme'] !== 'https') {
            $host = strtolower($parts['host']);
            if (!in_array($host, ['localhost', '127.0.0.1', '[::1]', '::1'], true)) {
                throw new InvalidArgumentException('Plain HTTP is allowed only for loopback development URLs.');
            }
        }

        return $baseUrl;
    }

    private static function validatePath(string $path): string
    {
        $parts = parse_url($path);
        if (
            $parts === false
            || !isset($parts['path'])
            || !str_starts_with($parts['path'], '/')
            || str_starts_with($parts['path'], '//')
            || array_intersect(
                ['scheme', 'host', 'user', 'pass', 'query', 'fragment'],
                array_keys($parts),
            ) !== []
            || preg_match('/[\r\n\\\\]/', $path)
        ) {
            throw new InvalidArgumentException(
                'API path must be an absolute path without query, fragment, host, or backslashes.',
            );
        }

        foreach (explode('/', $parts['path']) as $segment) {
            $decodedSegment = rawurldecode($segment);
            if ($decodedSegment === '.' || $decodedSegment === '..') {
                throw new InvalidArgumentException('API path cannot contain dot segments.');
            }
        }

        return $parts['path'];
    }
}
