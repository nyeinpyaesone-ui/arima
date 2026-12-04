from concurrent.futures import ThreadPoolExecutor
from uuid import uuid4

from fastapi.testclient import TestClient
from sqlalchemy import text

from app.dependencies import Principal, get_current_principal
from app.main import app


def test_accounting_api_idempotency_posting_and_period_close(
    client: TestClient,
    sync_engine,
) -> None:
    tenant_id, user_id = uuid4(), uuid4()
    with sync_engine.begin() as connection:
        connection.execute(
            text("INSERT INTO tenants (id, name, slug) VALUES (:id, 'Finance API tenant', :slug)"),
            {"id": tenant_id, "slug": f"finance-api-{tenant_id}"},
        )
        connection.execute(
            text(
                """
                INSERT INTO users (id, tenant_id, email, password_hash, display_name)
                VALUES (:id, :tenant_id, :email, 'test-only-hash', 'Finance API User')
                """
            ),
            {"id": user_id, "tenant_id": tenant_id, "email": f"{user_id}@example.test"},
        )

    permissions = frozenset(
        {
            "accounting.accounts.read",
            "accounting.accounts.create",
            "accounting.periods.read",
            "accounting.periods.create",
            "accounting.periods.close",
            "accounting.journals.read",
            "accounting.journals.create",
            "accounting.journals.post",
        }
    )
    principal = Principal(
        user_id=user_id,
        tenant_id=tenant_id,
        issuer="https://identity.example.test",
        subject=f"finance-api-{user_id}",
        permissions=permissions,
    )
    app.dependency_overrides[get_current_principal] = lambda: principal

    try:
        cash_response = client.post(
            "/api/v1/accounting/accounts",
            headers={"Idempotency-Key": "finance-account-cash-001"},
            json={
                "code": "1000",
                "name": "Cash",
                "account_type": "ASSET",
                "normal_balance": "DEBIT",
            },
        )
        assert cash_response.status_code == 201
        cash_id = cash_response.json()["id"]

        equity_response = client.post(
            "/api/v1/accounting/accounts",
            headers={"Idempotency-Key": "finance-account-equity-001"},
            json={
                "code": "3000",
                "name": "Owner Capital",
                "account_type": "EQUITY",
                "normal_balance": "CREDIT",
            },
        )
        assert equity_response.status_code == 201
        equity_id = equity_response.json()["id"]

        account_replay = client.post(
            "/api/v1/accounting/accounts",
            headers={"Idempotency-Key": "finance-account-cash-001"},
            json={
                "code": "1000",
                "name": "Cash",
                "account_type": "ASSET",
                "normal_balance": "DEBIT",
            },
        )
        assert account_replay.status_code == 201
        assert account_replay.json()["id"] == cash_id

        period_response = client.post(
            "/api/v1/accounting/periods",
            headers={"Idempotency-Key": "finance-period-2026-001"},
            json={
                "name": "FY2026",
                "starts_on": "2026-01-01",
                "ends_on": "2026-12-31",
            },
        )
        assert period_response.status_code == 201
        period_id = period_response.json()["id"]

        journal_payload = {
            "journal_number": "JV-2026-0001",
            "period_id": period_id,
            "effective_date": "2026-11-30",
            "description": "Opening capital",
            "currency": "MMK",
            "lines": [
                {
                    "account_id": cash_id,
                    "line_number": 1,
                    "description": "Cash received",
                    "debit": "100000.00",
                    "credit": "0",
                },
                {
                    "account_id": equity_id,
                    "line_number": 2,
                    "description": "Owner capital",
                    "debit": "0",
                    "credit": "100000.00",
                },
            ],
        }
        journal_response = client.post(
            "/api/v1/accounting/journals",
            headers={"Idempotency-Key": "finance-journal-create-001"},
            json=journal_payload,
        )
        assert journal_response.status_code == 201
        journal_id = journal_response.json()["id"]
        assert journal_response.json()["currency"] == "MMK"
        assert journal_response.json()["total_debit"] == "100000.00"
        assert journal_response.json()["total_credit"] == "100000.00"

        journal_replay = client.post(
            "/api/v1/accounting/journals",
            headers={"Idempotency-Key": "finance-journal-create-001"},
            json=journal_payload,
        )
        assert journal_replay.status_code == 201
        assert journal_replay.json()["id"] == journal_id

        conflicting_replay = client.post(
            "/api/v1/accounting/journals",
            headers={"Idempotency-Key": "finance-journal-create-001"},
            json={**journal_payload, "description": "Changed payload"},
        )
        assert conflicting_replay.status_code == 409

        unbalanced_payload = {
            **journal_payload,
            "journal_number": "JV-2026-0002",
            "lines": [
                {**journal_payload["lines"][0], "debit": "100", "credit": "0"},
                {**journal_payload["lines"][1], "debit": "0", "credit": "99"},
            ],
        }
        unbalanced_response = client.post(
            "/api/v1/accounting/journals",
            headers={"Idempotency-Key": "finance-journal-unbalanced"},
            json=unbalanced_payload,
        )
        assert unbalanced_response.status_code == 422

        post_response = client.post(
            f"/api/v1/accounting/journals/{journal_id}/post",
            headers={"Idempotency-Key": "finance-journal-post-001"},
        )
        assert post_response.status_code == 200
        assert post_response.json()["status"] == "POSTED"

        post_replay = client.post(
            f"/api/v1/accounting/journals/{journal_id}/post",
            headers={"Idempotency-Key": "finance-journal-post-001"},
        )
        assert post_replay.status_code == 200
        assert post_replay.json()["id"] == journal_id

        journal_detail = client.get(f"/api/v1/accounting/journals/{journal_id}")
        assert journal_detail.status_code == 200
        assert journal_detail.json()["status"] == "POSTED"
        assert len(journal_detail.json()["lines"]) == 2

        close_response = client.post(
            f"/api/v1/accounting/periods/{period_id}/close",
            headers={"Idempotency-Key": "finance-period-close-001"},
        )
        assert close_response.status_code == 200
        assert close_response.json()["status"] == "CLOSED"

        period_list = client.get("/api/v1/accounting/periods")
        assert period_list.status_code == 200
        assert period_list.json()[0]["status"] == "CLOSED"
    finally:
        app.dependency_overrides.clear()


def test_accounting_api_denies_missing_permission(
    client: TestClient,
    sync_engine,
) -> None:
    tenant_id, user_id = uuid4(), uuid4()
    with sync_engine.begin() as connection:
        connection.execute(
            text("INSERT INTO tenants (id, name, slug) VALUES (:id, 'Denied tenant', :slug)"),
            {"id": tenant_id, "slug": f"denied-{tenant_id}"},
        )
        connection.execute(
            text(
                """
                INSERT INTO users (id, tenant_id, email, password_hash, display_name)
                VALUES (:id, :tenant_id, :email, 'test-only-hash', 'No Finance Access')
                """
            ),
            {"id": user_id, "tenant_id": tenant_id, "email": f"{user_id}@example.test"},
        )
    app.dependency_overrides[get_current_principal] = lambda: Principal(
        user_id=user_id,
        tenant_id=tenant_id,
        issuer="https://identity.example.test",
        subject=f"denied-{user_id}",
        permissions=frozenset(),
    )
    try:
        response = client.get("/api/v1/accounting/accounts")
        assert response.status_code == 403
    finally:
        app.dependency_overrides.clear()


def test_concurrent_idempotent_journal_create_produces_one_entry(
    client: TestClient,
    sync_engine,
) -> None:
    tenant_id, user_id = uuid4(), uuid4()
    with sync_engine.begin() as connection:
        connection.execute(
            text("INSERT INTO tenants (id, name, slug) VALUES (:id, 'Concurrent tenant', :slug)"),
            {"id": tenant_id, "slug": f"concurrent-{tenant_id}"},
        )
        connection.execute(
            text(
                """
                INSERT INTO users (id, tenant_id, email, password_hash, display_name)
                VALUES (:id, :tenant_id, :email, 'test-only-hash', 'Concurrent User')
                """
            ),
            {"id": user_id, "tenant_id": tenant_id, "email": f"{user_id}@example.test"},
        )

    permissions = frozenset(
        {
            "accounting.accounts.create",
            "accounting.periods.create",
            "accounting.journals.create",
        }
    )
    principal = Principal(
        user_id=user_id,
        tenant_id=tenant_id,
        issuer="https://identity.example.test",
        subject=f"concurrent-{user_id}",
        permissions=permissions,
    )
    app.dependency_overrides[get_current_principal] = lambda: principal

    try:
        cash = client.post(
            "/api/v1/accounting/accounts",
            headers={"Idempotency-Key": "concurrent-cash-account"},
            json={
                "code": "1000",
                "name": "Cash",
                "account_type": "ASSET",
                "normal_balance": "DEBIT",
            },
        )
        equity = client.post(
            "/api/v1/accounting/accounts",
            headers={"Idempotency-Key": "concurrent-equity-account"},
            json={
                "code": "3000",
                "name": "Equity",
                "account_type": "EQUITY",
                "normal_balance": "CREDIT",
            },
        )
        period = client.post(
            "/api/v1/accounting/periods",
            headers={"Idempotency-Key": "concurrent-period-create"},
            json={
                "name": "FY2026",
                "starts_on": "2026-01-01",
                "ends_on": "2026-12-31",
            },
        )
        assert cash.status_code == equity.status_code == period.status_code == 201

        payload = {
            "journal_number": "JV-CONCURRENT-001",
            "period_id": period.json()["id"],
            "effective_date": "2026-11-30",
            "description": "Concurrent idempotency test",
            "currency": "MMK",
            "lines": [
                {"account_id": cash.json()["id"], "line_number": 1, "debit": "50", "credit": "0"},
                {"account_id": equity.json()["id"], "line_number": 2, "debit": "0", "credit": "50"},
            ],
        }
        def submit():
            return client.post(
                "/api/v1/accounting/journals",
                headers={"Idempotency-Key": "concurrent-journal-create"},
                json=payload,
            )

        with ThreadPoolExecutor(max_workers=2) as executor:
            responses = list(executor.map(lambda _: submit(), range(2)))

        assert all(response.status_code == 201 for response in responses)
        assert responses[0].json()["id"] == responses[1].json()["id"]

        with sync_engine.connect() as connection:
            count = connection.scalar(
                text(
                    """
                    SELECT count(*) FROM journal_entries
                    WHERE tenant_id = :tenant_id AND journal_number = 'JV-CONCURRENT-001'
                    """
                ),
                {"tenant_id": tenant_id},
            )
        assert count == 1
    finally:
        app.dependency_overrides.clear()
