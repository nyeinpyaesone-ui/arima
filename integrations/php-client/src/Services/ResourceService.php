<?php
declare(strict_types=1);
namespace Arima\ErpApi\Services;
use Arima\ErpApi\Client;
/** Shared transport boundary; contains no ERP rules or persistence logic. */
abstract class ResourceService {
    public function __construct(protected readonly Client $client) {}
    protected function collection(string $path, array $query = []): mixed { return $this->client->get($path, $query); }
    protected function item(string $path): mixed { return $this->client->get($path); }
    protected function create(string $path, array $payload, string $key): mixed { return $this->client->post($path, $payload, $key); }
    protected function transition(string $path, array $payload, string $key): mixed { return $this->create($path, $payload, $key); }
    protected function resourcePath(string $collection, string $id, string $suffix = ''): string { return $collection.'/'.rawurlencode($id).$suffix; }
}