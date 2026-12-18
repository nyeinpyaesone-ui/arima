from concurrent.futures import ThreadPoolExecutor
from uuid import uuid4

from fastapi.testclient import TestClient
from sqlalchemy import text

from app.dependencies import Principal, get_current_principal
from app.main import app


def _seed_inventory_identity(sync_engine, suffix: str):
    tenant_id, user_id = uuid4(), uuid4()
    with sync_engine.begin() as connection:
        connection.execute(
            text("INSERT INTO tenants (id, name, slug) VALUES (:id, :name, :slug)"),
            {"id": tenant_id, "name": f"Inventory {suffix}", "slug": f"inventory-{suffix}-{tenant_id}"},
        )
        connection.execute(
            text(
                """
                INSERT INTO users (id, tenant_id, email, password_hash, display_name)
                VALUES (:id, :tenant_id, :email, 'test-only-hash', 'Inventory User')
                """
            ),
            {"id": user_id, "tenant_id": tenant_id, "email": f"{user_id}@example.test"},
        )
    return tenant_id, user_id


def _inventory_principal(tenant_id, user_id):
    return Principal(
        user_id=user_id,
        tenant_id=tenant_id,
        issuer="https://identity.example.test",
        subject=f"inventory-{user_id}",
        permissions=frozenset(
            {
                "inventory.warehouses.read",
                "inventory.warehouses.create",
                "inventory.items.read",
                "inventory.items.create",
                "inventory.stock.read",
                "inventory.stock.receive",
                "inventory.stock.issue",
                "inventory.stock.reserve",
                "inventory.stock.release",
                "inventory.stock.consume",
            }
        ),
    )


def test_inventory_receipt_reservation_issue_release_and_consume(
    client: TestClient,
    sync_engine,
) -> None:
    tenant_id, user_id = _seed_inventory_identity(sync_engine, "flow")
    app.dependency_overrides[get_current_principal] = lambda: _inventory_principal(
        tenant_id, user_id
    )
    try:
        warehouse_response = client.post(
            "/api/v1/inventory/warehouses",
            headers={"Idempotency-Key": "inventory-warehouse-001"},
            json={"code": "MAIN", "name": "Main Warehouse", "location": "Floor 1"},
        )
        assert warehouse_response.status_code == 201
        warehouse_id = warehouse_response.json()["id"]

        item_response = client.post(
            "/api/v1/inventory/items",
            headers={"Idempotency-Key": "inventory-item-001"},
            json={
                "sku": "SKU-100",
                "name": "Widget",
                "base_uom": "ea",
                "reorder_point": "20",
                "safety_stock": "10",
            },
        )
        assert item_response.status_code == 201
        item_id = item_response.json()["id"]
        assert item_response.json()["base_uom"] == "EA"

        receipt = client.post(
            "/api/v1/inventory/stock/receipts",
            headers={"Idempotency-Key": "inventory-receipt-001"},
            json={
                "warehouse_id": warehouse_id,
                "item_id": item_id,
                "quantity": "100",
                "unit_cost": "2.50",
                "source_type": "GOODS_RECEIPT",
                "source_id": "GRN-001",
            },
        )
        assert receipt.status_code == 201
        assert receipt.json()["balance"]["quantity_on_hand"] == "100.0000"

        receipt_replay = client.post(
            "/api/v1/inventory/stock/receipts",
            headers={"Idempotency-Key": "inventory-receipt-001"},
            json={
                "warehouse_id": warehouse_id,
                "item_id": item_id,
                "quantity": "100",
                "unit_cost": "2.50",
                "source_type": "GOODS_RECEIPT",
                "source_id": "GRN-001",
            },
        )
        assert receipt_replay.status_code == 201
        assert receipt_replay.json()["movement_id"] == receipt.json()["movement_id"]

        release_reservation = client.post(
            "/api/v1/inventory/stock/reservations",
            headers={"Idempotency-Key": "inventory-reserve-release-001"},
            json={
                "warehouse_id": warehouse_id,
                "item_id": item_id,
                "reference_type": "SALES_ORDER",
                "reference_id": "SO-1001-L1",
                "quantity": "20",
            },
        )
        assert release_reservation.status_code == 201
        release_id = release_reservation.json()["id"]
        released = client.post(
            f"/api/v1/inventory/stock/reservations/{release_id}/release",
            headers={"Idempotency-Key": "inventory-release-001"},
        )
        assert released.status_code == 200
        assert released.json()["status"] == "RELEASED"

        reservation = client.post(
            "/api/v1/inventory/stock/reservations",
            headers={"Idempotency-Key": "inventory-reserve-consume-001"},
            json={
                "warehouse_id": warehouse_id,
                "item_id": item_id,
                "reference_type": "SALES_ORDER",
                "reference_id": "SO-1002-L1",
                "quantity": "40",
            },
        )
        assert reservation.status_code == 201
        reservation_id = reservation.json()["id"]

        over_issue = client.post(
            "/api/v1/inventory/stock/issues",
            headers={"Idempotency-Key": "inventory-issue-too-much"},
            json={"warehouse_id": warehouse_id, "item_id": item_id, "quantity": "70"},
        )
        assert over_issue.status_code == 409

        issue = client.post(
            "/api/v1/inventory/stock/issues",
            headers={"Idempotency-Key": "inventory-issue-available"},
            json={"warehouse_id": warehouse_id, "item_id": item_id, "quantity": "60"},
        )
        assert issue.status_code == 201
        assert issue.json()["balance"]["quantity_on_hand"] == "40.0000"
        assert issue.json()["balance"]["quantity_reserved"] == "40.0000"

        consumed = client.post(
            f"/api/v1/inventory/stock/reservations/{reservation_id}/consume",
            headers={"Idempotency-Key": "inventory-consume-001"},
        )
        assert consumed.status_code == 200
        assert consumed.json()["status"] == "CONSUMED"
        assert consumed.json()["balance"]["quantity_on_hand"] == "0.0000"
        assert consumed.json()["balance"]["quantity_reserved"] == "0.0000"

        balances = client.get("/api/v1/inventory/stock/balances")
        assert balances.status_code == 200
        assert balances.json()[0]["quantity_available"] == "0.0000"

        movements = client.get("/api/v1/inventory/stock/movements")
        assert movements.status_code == 200
        assert len(movements.json()) == 3
    finally:
        app.dependency_overrides.clear()


def test_concurrent_stock_issues_cannot_oversell(
    client: TestClient,
    sync_engine,
) -> None:
    tenant_id, user_id = _seed_inventory_identity(sync_engine, "concurrent")
    app.dependency_overrides[get_current_principal] = lambda: _inventory_principal(
        tenant_id, user_id
    )
    try:
        warehouse = client.post(
            "/api/v1/inventory/warehouses",
            headers={"Idempotency-Key": "inventory-concurrent-warehouse"},
            json={"code": "MAIN", "name": "Main Warehouse"},
        )
        item = client.post(
            "/api/v1/inventory/items",
            headers={"Idempotency-Key": "inventory-concurrent-item"},
            json={"sku": "SKU-200", "name": "Concurrent Widget", "base_uom": "EA"},
        )
        assert warehouse.status_code == item.status_code == 201
        warehouse_id = warehouse.json()["id"]
        item_id = item.json()["id"]

        receipt = client.post(
            "/api/v1/inventory/stock/receipts",
            headers={"Idempotency-Key": "inventory-concurrent-receipt"},
            json={"warehouse_id": warehouse_id, "item_id": item_id, "quantity": "100"},
        )
        assert receipt.status_code == 201

        def issue_once(index: int):
            return client.post(
                "/api/v1/inventory/stock/issues",
                headers={"Idempotency-Key": f"inventory-concurrent-issue-{index:02d}"},
                json={"warehouse_id": warehouse_id, "item_id": item_id, "quantity": "70"},
            )

        with ThreadPoolExecutor(max_workers=2) as executor:
            responses = list(executor.map(issue_once, (1, 2)))

        assert sorted(response.status_code for response in responses) == [201, 409]
        balances = client.get("/api/v1/inventory/stock/balances")
        assert balances.status_code == 200
        assert balances.json()[0]["quantity_on_hand"] == "30.0000"
        assert balances.json()[0]["quantity_reserved"] == "0.0000"
    finally:
        app.dependency_overrides.clear()


def test_inventory_api_cross_tenant_isolation(
    client: TestClient,
    sync_engine,
) -> None:
    tenant_a, user_a = _seed_inventory_identity(sync_engine, "isolation-a")
    tenant_b, user_b = _seed_inventory_identity(sync_engine, "isolation-b")
    current = {"principal": _inventory_principal(tenant_a, user_a)}
    app.dependency_overrides[get_current_principal] = lambda: current["principal"]
    try:
        warehouse = client.post(
            "/api/v1/inventory/warehouses",
            headers={"Idempotency-Key": "inventory-isolation-warehouse"},
            json={"code": "MAIN", "name": "Tenant A warehouse"},
        )
        item = client.post(
            "/api/v1/inventory/items",
            headers={"Idempotency-Key": "inventory-isolation-item"},
            json={"sku": "SKU-ISO", "name": "Tenant A item", "base_uom": "EA"},
        )
        assert warehouse.status_code == item.status_code == 201
        warehouse_id = warehouse.json()["id"]
        item_id = item.json()["id"]
        receipt = client.post(
            "/api/v1/inventory/stock/receipts",
            headers={"Idempotency-Key": "inventory-isolation-receipt"},
            json={"warehouse_id": warehouse_id, "item_id": item_id, "quantity": "100"},
        )
        reservation = client.post(
            "/api/v1/inventory/stock/reservations",
            headers={"Idempotency-Key": "inventory-isolation-reservation"},
            json={
                "warehouse_id": warehouse_id,
                "item_id": item_id,
                "reference_type": "SALES_ORDER",
                "reference_id": "SO-ISO-1",
                "quantity": "25",
            },
        )
        assert receipt.status_code == reservation.status_code == 201
        reservation_id = reservation.json()["id"]

        current["principal"] = _inventory_principal(tenant_b, user_b)
        assert client.get("/api/v1/inventory/warehouses").json() == []
        assert client.get("/api/v1/inventory/items").json() == []
        assert client.get("/api/v1/inventory/stock/balances").json() == []
        assert client.get("/api/v1/inventory/stock/movements").json() == []
        for path, payload, key in (
            (
                "/api/v1/inventory/stock/receipts",
                {"warehouse_id": warehouse_id, "item_id": item_id, "quantity": "5"},
                "inventory-isolation-b-receipt",
            ),
            (
                "/api/v1/inventory/stock/issues",
                {"warehouse_id": warehouse_id, "item_id": item_id, "quantity": "5"},
                "inventory-isolation-b-issue",
            ),
            (
                "/api/v1/inventory/stock/reservations",
                {
                    "warehouse_id": warehouse_id,
                    "item_id": item_id,
                    "reference_type": "SALES_ORDER",
                    "reference_id": "SO-ISO-B",
                    "quantity": "5",
                },
                "inventory-isolation-b-reserve",
            ),
        ):
            response = client.post(
                path,
                headers={"Idempotency-Key": key},
                json=payload,
            )
            assert response.status_code == 404
        release_foreign = client.post(
            f"/api/v1/inventory/stock/reservations/{reservation_id}/release",
            headers={"Idempotency-Key": "inventory-isolation-b-release"},
        )
        assert release_foreign.status_code == 404

        current["principal"] = _inventory_principal(tenant_a, user_a)
        balances = client.get("/api/v1/inventory/stock/balances")
        assert balances.status_code == 200
        assert balances.json()[0]["quantity_on_hand"] == "100.0000"
        assert balances.json()[0]["quantity_reserved"] == "25.0000"
        movements = client.get("/api/v1/inventory/stock/movements")
        assert len(movements.json()) == 1
    finally:
        app.dependency_overrides.clear()
