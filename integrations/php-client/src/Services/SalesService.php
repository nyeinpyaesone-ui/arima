<?php
declare(strict_types=1);
namespace Arima\ErpApi\Services;
final class SalesService extends ResourceService {
 public function customers(array $query = []): mixed { return $this->collection('/api/v1/crm/customers',$query); }
 public function createCustomer(array $payload,string $key): mixed { return $this->create('/api/v1/crm/customers',$payload,$key); }
 public function orders(array $query = []): mixed { return $this->collection('/api/v1/sales/orders',$query); }
 public function createOrder(array $payload,string $key): mixed { return $this->create('/api/v1/sales/orders',$payload,$key); }
 public function confirmOrder(string $id,string $key,array $payload = []): mixed { return $this->transition($this->resourcePath('/api/v1/sales/orders',$id,'/confirm'),$payload,$key); }
 public function shipments(array $query = []): mixed { return $this->collection('/api/v1/fulfillment/shipments',$query); }
 public function createShipment(array $payload,string $key): mixed { return $this->create('/api/v1/fulfillment/shipments',$payload,$key); }
 public function postShipment(string $id,string $key,array $payload = []): mixed { return $this->transition($this->resourcePath('/api/v1/fulfillment/shipments',$id,'/post'),$payload,$key); }
 public function returns(array $query = []): mixed { return $this->collection('/api/v1/sales/returns',$query); }
 public function createReturn(array $payload,string $key): mixed { return $this->create('/api/v1/sales/returns',$payload,$key); }
 public function postReturn(string $id,string $key,array $payload = []): mixed { return $this->transition($this->resourcePath('/api/v1/sales/returns',$id,'/post'),$payload,$key); }
}