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

        already_posted_new_key = client.post(
            f"/api/v1/accounting/journals/{journal_id}/post",
            headers={"Idempotency-Key": "finance-journal-post-new-key"},
        )
        assert already_posted_new_key.status_code == 409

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


def _seed_finance_principal(sync_engine, suffix: str) -> Principal:
    tenant_id, user_id = uuid4(), uuid4()
    with sync_engine.begin() as connection:
        connection.execute(
            text("INSERT INTO tenants (id, name, slug) VALUES (:id, :name, :slug)"),
            {
                "id": tenant_id,
                "name": f"Finance {suffix}",
                "slug": f"finance-{suffix}-{tenant_id}",
            },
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
    return Principal(
        user_id=user_id,
        tenant_id=tenant_id,
        issuer="https://identity.example.test",
        subject=f"finance-{suffix}-{user_id}",
        permissions=frozenset(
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
        ),
    )


def _seed_finance_accounts_and_period(
    client: TestClient, prefix: str
) -> tuple[str, str, str]:
    cash = client.post(
        "/api/v1/accounting/accounts",
        headers={"Idempotency-Key": f"{prefix}-cash-account"},
        json={
            "code": "1000",
            "name": "Cash",
            "account_type": "ASSET",
            "normal_balance": "DEBIT",
        },
    )
    equity = client.post(
        "/api/v1/accounting/accounts",
        headers={"Idempotency-Key": f"{prefix}-equity-account"},
        json={
            "code": "3000",
            "name": "Equity",
            "account_type": "EQUITY",
            "normal_balance": "CREDIT",
        },
    )
    period = client.post(
        "/api/v1/accounting/periods",
        headers={"Idempotency-Key": f"{prefix}-period"},
        json={
            "name": "FY2026",
            "starts_on": "2026-01-01",
            "ends_on": "2026-12-31",
        },
    )
    assert cash.status_code == equity.status_code == period.status_code == 201
    return cash.json()["id"], equity.json()["id"], period.json()["id"]


def _journal_payload(
    period_id: str,
    cash_id: str,
    equity_id: str,
    *,
    journal_number: str,
    debit: str = "50.0000",
    credit: str = "50.0000",
) -> dict:
    return {
        "journal_number": journal_number,
        "period_id": period_id,
        "effective_date": "2026-11-30",
        "description": "Finance invariant test",
        "currency": "MMK",
        "lines": [
            {
                "account_id": cash_id,
                "line_number": 1,
                "debit": debit,
                "credit": "0",
            },
            {
                "account_id": equity_id,
                "line_number": 2,
                "debit": "0",
                "credit": credit,
            },
        ],
    }


def test_concurrent_distinct_key_journal_posting_posts_once(
    client: TestClient,
    sync_engine,
) -> None:
    principal = _seed_finance_principal(sync_engine, "concurrent-post")
    app.dependency_overrides[get_current_principal] = lambda: principal
    try:
        cash_id, equity_id, period_id = _seed_finance_accounts_and_period(
            client, "concurrent-post"
        )
        journal = client.post(
            "/api/v1/accounting/journals",
            headers={"Idempotency-Key": "concurrent-post-journal"},
            json=_journal_payload(
                period_id,
                cash_id,
                equity_id,
                journal_number="JV-CONCURRENT-POST-001",
            ),
        )
        assert journal.status_code == 201
        journal_id = journal.json()["id"]

        def post_once(index: int):
            return client.post(
                f"/api/v1/accounting/journals/{journal_id}/post",
                headers={"Idempotency-Key": f"concurrent-post-key-{index:02d}"},
            )

        with ThreadPoolExecutor(max_workers=2) as executor:
            responses = list(executor.map(post_once, (1, 2)))

        assert sorted(response.status_code for response in responses) == [200, 409]
        assert sum(response.status_code == 200 for response in responses) == 1
        successful = next(response for response in responses if response.status_code == 200)
        assert successful.json()["status"] == "POSTED"

        with sync_engine.connect() as connection:
            journal_status = connection.scalar(
                text(
                    """
                    SELECT status FROM journal_entries
                    WHERE tenant_id = :tenant_id AND id = :journal_id
                    """
                ),
                {
                    "tenant_id": principal.tenant_id,
                    "journal_id": journal_id,
                },
            )
            audit_count = connection.scalar(
                text(
                    """
                    SELECT count(*) FROM audit_events
                    WHERE tenant_id = :tenant_id
                      AND action = 'journal.posted'
                      AND entity_type = 'journal_entry'
                      AND entity_id = :journal_id
                    """
                ),
                {
                    "tenant_id": principal.tenant_id,
                    "journal_id": journal_id,
                },
            )
            idempotency_count = connection.scalar(
                text(
                    """
                    SELECT count(*) FROM idempotency_keys
                    WHERE tenant_id = :tenant_id
                      AND key IN ('concurrent-post-key-01', 'concurrent-post-key-02')
                    """
                ),
                {"tenant_id": principal.tenant_id},
            )
        assert journal_status == "POSTED"
        assert audit_count == 1
        assert idempotency_count == 1
    finally:
        app.dependency_overrides.clear()


def test_period_close_rejects_drafts_and_closed_period_rejects_posting(
    client: TestClient,
    sync_engine,
) -> None:
    principal = _seed_finance_principal(sync_engine, "closed-post")
    app.dependency_overrides[get_current_principal] = lambda: principal
    try:
        cash_id, equity_id, period_id = _seed_finance_accounts_and_period(
            client, "closed-post"
        )
        journal = client.post(
            "/api/v1/accounting/journals",
            headers={"Idempotency-Key": "closed-post-journal"},
            json=_journal_payload(
                period_id,
                cash_id,
                equity_id,
                journal_number="JV-CLOSED-POST-001",
            ),
        )
        assert journal.status_code == 201
        journal_id = journal.json()["id"]

        close_with_draft = client.post(
            f"/api/v1/accounting/periods/{period_id}/close",
            headers={"Idempotency-Key": "closed-post-close-with-draft"},
        )
        assert close_with_draft.status_code == 409
        assert "draft" in close_with_draft.json()["detail"]

        with sync_engine.begin() as connection:
            connection.execute(
                text(
                    """
                    UPDATE accounting_periods
                    SET status = 'CLOSED'
                    WHERE tenant_id = :tenant_id AND id = :period_id
                    """
                ),
                {"tenant_id": principal.tenant_id, "period_id": period_id},
            )

        post_after_close = client.post(
            f"/api/v1/accounting/journals/{journal_id}/post",
            headers={"Idempotency-Key": "closed-post-after-close"},
        )
        assert post_after_close.status_code == 409
        assert "not open" in post_after_close.json()["detail"]

        with sync_engine.connect() as connection:
            journal_status = connection.scalar(
                text(
                    """
                    SELECT status FROM journal_entries
                    WHERE tenant_id = :tenant_id AND id = :journal_id
                    """
                ),
                {"tenant_id": principal.tenant_id, "journal_id": journal_id},
            )
            posted_audits = connection.scalar(
                text(
                    """
                    SELECT count(*) FROM audit_events
                    WHERE tenant_id = :tenant_id
                      AND action = 'journal.posted'
                      AND entity_id = :journal_id
                    """
                ),
                {"tenant_id": principal.tenant_id, "journal_id": journal_id},
            )
        assert journal_status == "DRAFT"
        assert posted_audits == 0
    finally:
        app.dependency_overrides.clear()


def test_journal_amounts_preserve_exact_numeric_precision(
    client: TestClient,
    sync_engine,
) -> None:
    principal = _seed_finance_principal(sync_engine, "decimal")
    app.dependency_overrides[get_current_principal] = lambda: principal
    try:
        cash_id, equity_id, period_id = _seed_finance_accounts_and_period(
            client, "decimal"
        )
        journal = client.post(
            "/api/v1/accounting/journals",
            headers={"Idempotency-Key": "decimal-journal-create"},
            json={
                "journal_number": "JV-DECIMAL-001",
                "period_id": period_id,
                "effective_date": "2026-11-30",
                "description": "Exact decimal precision",
                "currency": "MMK",
                "lines": [
                    {
                        "account_id": cash_id,
                        "line_number": 1,
                        "debit": "123.4567",
                        "credit": "0",
                    },
                    {
                        "account_id": equity_id,
                        "line_number": 2,
                        "debit": "0",
                        "credit": "100.0001",
                    },
                    {
                        "account_id": equity_id,
                        "line_number": 3,
                        "debit": "0",
                        "credit": "23.4566",
                    },
                ],
            },
        )
        assert journal.status_code == 201
        assert journal.json()["total_debit"] == "123.4567"
        assert journal.json()["total_credit"] == "123.4567"
        journal_id = journal.json()["id"]

        detail = client.get(f"/api/v1/accounting/journals/{journal_id}")
        assert detail.status_code == 200
        assert [line["debit"] for line in detail.json()["lines"]] == [
            "123.4567",
            "0.0000",
            "0.0000",
        ]
        assert [line["credit"] for line in detail.json()["lines"]] == [
            "0.0000",
            "100.0001",
            "23.4566",
        ]

        with sync_engine.connect() as connection:
            stored = connection.execute(
                text(
                    """
                    SELECT line_number, debit::text AS debit, credit::text AS credit
                    FROM journal_lines
                    WHERE tenant_id = :tenant_id AND journal_id = :journal_id
                    ORDER BY line_number
                    """
                ),
                {"tenant_id": principal.tenant_id, "journal_id": journal_id},
            ).all()
        assert [(row.line_number, row.debit, row.credit) for row in stored] == [
            (1, "123.4567", "0.0000"),
            (2, "0.0000", "100.0001"),
            (3, "0.0000", "23.4566"),
        ]

        too_precise = client.post(
            "/api/v1/accounting/journals",
            headers={"Idempotency-Key": "decimal-journal-too-precise"},
            json=_journal_payload(
                period_id,
                cash_id,
                equity_id,
                journal_number="JV-DECIMAL-002",
                debit="1.00001",
                credit="1.00001",
            ),
        )
        assert too_precise.status_code == 422
    finally:
        app.dependency_overrides.clear()
