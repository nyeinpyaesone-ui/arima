<?php
declare(strict_types=1);
namespace Arima\ErpApi\Services;
final class ProcurementService extends ResourceService {
 public function suppliers(array $query = []): mixed { return $this->collection('/api/v1/procurement/suppliers',$query); }
 public function createSupplier(array $payload,string $key): mixed { return $this->create('/api/v1/procurement/suppliers',$payload,$key); }
 public function purchaseOrders(array $query = []): mixed { return $this->collection('/api/v1/procurement/purchase-orders',$query); }
 public function purchaseOrder(string $id): mixed { return $this->item($this->resourcePath('/api/v1/procurement/purchase-orders',$id)); }
 public function createPurchaseOrder(array $payload,string $key): mixed { return $this->create('/api/v1/procurement/purchase-orders',$payload,$key); }
 public function approvePurchaseOrder(string $id,string $key,array $payload = []): mixed { return $this->transition($this->resourcePath('/api/v1/procurement/purchase-orders',$id,'/approve'),$payload,$key); }
 public function goodsReceipts(array $query = []): mixed { return $this->collection('/api/v1/procurement/goods-receipts',$query); }
 public function createGoodsReceipt(array $payload,string $key): mixed { return $this->create('/api/v1/procurement/goods-receipts',$payload,$key); }
 public function returns(array $query = []): mixed { return $this->collection('/api/v1/procurement/returns',$query); }
 public function createReturn(array $payload,string $key): mixed { return $this->create('/api/v1/procurement/returns',$payload,$key); }
 public function postReturn(string $id,string $key,array $payload = []): mixed { return $this->transition($this->resourcePath('/api/v1/procurement/returns',$id,'/post'),$payload,$key); }
}