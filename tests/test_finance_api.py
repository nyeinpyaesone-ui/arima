from datetime import date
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
