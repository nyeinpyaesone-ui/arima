<?php
declare(strict_types=1);
namespace Arima\ErpApi\Services;
final class FinanceService extends ResourceService {
 public function salesInvoices(array $query = []): mixed { return $this->collection('/api/v1/sales/invoices',$query); }
 public function createSalesInvoice(array $payload,string $key): mixed { return $this->create('/api/v1/sales/invoices',$payload,$key); }
 public function postSalesInvoice(string $id,string $key,array $payload = []): mixed { return $this->transition($this->resourcePath('/api/v1/sales/invoices',$id,'/post'),$payload,$key); }
 public function supplierInvoices(array $query = []): mixed { return $this->collection('/api/v1/finance/supplier-invoices',$query); }
 public function createSupplierInvoice(array $payload,string $key): mixed { return $this->create('/api/v1/finance/supplier-invoices',$payload,$key); }
 public function postSupplierInvoice(string $id,string $key,array $payload = []): mixed { return $this->transition($this->resourcePath('/api/v1/finance/supplier-invoices',$id,'/post'),$payload,$key); }
 public function customerReceipts(array $query = []): mixed { return $this->collection('/api/v1/finance/customer-receipts',$query); }
 public function createCustomerReceipt(array $payload,string $key): mixed { return $this->create('/api/v1/finance/customer-receipts',$payload,$key); }
 public function postCustomerReceipt(string $id,string $key,array $payload = []): mixed { return $this->transition($this->resourcePath('/api/v1/finance/customer-receipts',$id,'/post'),$payload,$key); }
 public function supplierPayments(array $query = []): mixed { return $this->collection('/api/v1/finance/supplier-payments',$query); }
 public function createSupplierPayment(array $payload,string $key): mixed { return $this->create('/api/v1/finance/supplier-payments',$payload,$key); }
 public function postSupplierPayment(string $id,string $key,array $payload = []): mixed { return $this->transition($this->resourcePath('/api/v1/finance/supplier-payments',$id,'/post'),$payload,$key); }
 public function accounts(array $query = []): mixed { return $this->collection('/api/v1/accounting/accounts',$query); }
 public function accountingPeriods(array $query = []): mixed { return $this->collection('/api/v1/accounting/periods',$query); }
 public function bankAccounts(array $query = []): mixed { return $this->collection('/api/v1/treasury/bank-accounts',$query); }
}