<?php

declare(strict_types=1);

namespace Arima\ErpApi\Tests;

use Arima\ErpApi\Client;
use Arima\ErpApi\Services\FinanceService;
use Arima\ErpApi\Services\ProcurementService;
use Arima\ErpApi\Services\SalesService;
use GuzzleHttp\Client as GuzzleClient;
use GuzzleHttp\Handler\MockHandler;
use GuzzleHttp\HandlerStack;
use GuzzleHttp\Middleware;
use GuzzleHttp\Psr7\Response;
use PHPUnit\Framework\TestCase;

final class ServiceTest extends TestCase
{
    private function client(array $responses): array
    {
        $history = [];
        $stack = HandlerStack::create(new MockHandler($responses));
        $stack->push(Middleware::history($history));

        return [
            new Client('https://erp.example.test', new GuzzleClient(['handler' => $stack]), 'user-oidc-token'),
            $history,
        ];
    }

    public function test_procurement_routes_and_idempotency_are_preserved(): void
    {
        [$client, $history] = $this->client([
            new Response(200, [], '{"items":[]}'),
            new Response(201, [], '{"id":"po"}'),
            new Response(200, [], '{}'),
        ]);
        $service = new ProcurementService($client);

        self::assertSame(['items' => []], $service->purchaseOrders(['limit' => 10]));
        $service->createPurchaseOrder(['supplier_id' => 's-1'], 'purchase-order-create-01');
        $service->approvePurchaseOrder('po/1', 'purchase-order-approve-01');

        self::assertSame('/api/v1/procurement/purchase-orders', $history[0]['request']->getUri()->getPath());
        self::assertSame('limit=10', $history[0]['request']->getUri()->getQuery());
        self::assertSame('purchase-order-create-01', $history[1]['request']->getHeaderLine('Idempotency-Key'));
        self::assertSame('/api/v1/procurement/purchase-orders/po%2F1/approve', $history[2]['request']->getUri()->getPath());
    }

    public function test_sales_and_finance_forward_user_token_and_use_contract_routes(): void
    {
        [$client, $history] = $this->client([
            new Response(201, [], '{}'),
            new Response(201, [], '{}'),
        ]);
        (new SalesService($client))->createOrder(['customer_id' => 'c-1'], 'sales-order-create-01');
        (new FinanceService($client))->createCustomerReceipt(['amount' => '12.50'], 'receipt-create-0001');

        self::assertSame('Bearer user-oidc-token', $history[0]['request']->getHeaderLine('Authorization'));
        self::assertSame('/api/v1/sales/orders', $history[0]['request']->getUri()->getPath());
        self::assertSame('/api/v1/finance/customer-receipts', $history[1]['request']->getUri()->getPath());
        self::assertSame('receipt-create-0001', $history[1]['request']->getHeaderLine('Idempotency-Key'));
    }
}
