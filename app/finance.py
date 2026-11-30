"""Tenant-scoped accounting API with transactional audit and idempotency."""

import hashlib
import json
from datetime import UTC, datetime
from decimal import Decimal
from typing import Annotated, Literal
from uuid import UUID, uuid4

from fastapi import APIRouter, Depends, Header, HTTPException
from fastapi.responses import JSONResponse
from pydantic import BaseModel, ConfigDict, Field, field_validator, model_validator
from sqlalchemy import func, select, text
from sqlalchemy.exc import DBAPIError, SQLAlchemyError
from sqlalchemy.dialects.postgresql import insert as pg_insert

from app.database import AsyncSessionLocal
from app.dependencies import Principal, require_permission
from app.models import (
    Account,
    AccountingPeriod,
    AuditEvent,
    IdempotencyKey,
    JournalEntry,
    JournalLine,
)
from app.tenant_context import set_tenant_context_async


router = APIRouter(tags=["accounting"])
IdempotencyHeader = Annotated[str, Header(alias="Idempotency-Key", min_length=8, max_length=200)]
AccountsRead = Annotated[Principal, Depends(require_permission("accounting.accounts.read"))]
AccountsCreate = Annotated[Principal, Depends(require_permission("accounting.accounts.create"))]
PeriodsRead = Annotated[Principal, Depends(require_permission("accounting.periods.read"))]
PeriodsCreate = Annotated[Principal, Depends(require_permission("accounting.periods.create"))]
PeriodsClose = Annotated[Principal, Depends(require_permission("accounting.periods.close"))]
JournalsRead = Annotated[Principal, Depends(require_permission("accounting.journals.read"))]
JournalsCreate = Annotated[Principal, Depends(require_permission("accounting.journals.create"))]
JournalsPost = Annotated[Principal, Depends(require_permission("accounting.journals.post"))]


class AccountCreate(BaseModel):
    model_config = ConfigDict(extra="forbid")

    code: str = Field(min_length=1, max_length=40)
    name: str = Field(min_length=1, max_length=160)
    account_type: Literal["ASSET", "LIABILITY", "EQUITY", "REVENUE", "EXPENSE"]
    normal_balance: Literal["DEBIT", "CREDIT"]

    @field_validator("code", "name")
    @classmethod
    def strip_text(cls, value: str) -> str:
        return value.strip()


class PeriodCreate(BaseModel):
    model_config = ConfigDict(extra="forbid")

    name: str = Field(min_length=1, max_length=80)
    starts_on: datetime.date
    ends_on: datetime.date

    @field_validator("name")
    @classmethod
    def strip_name(cls, value: str) -> str:
        return value.strip()

    @model_validator(mode="after")
    def validate_dates(self):
        if self.starts_on > self.ends_on:
            raise ValueError("starts_on must be on or before ends_on")
        return self


class JournalLineCreate(BaseModel):
    model_config = ConfigDict(extra="forbid")

    account_id: UUID
    line_number: int = Field(gt=0)
    description: str = Field(default="", max_length=255)
    debit: Decimal = Decimal("0")
    credit: Decimal = Decimal("0")

    @field_validator("debit", "credit")
    @classmethod
    def validate_amount_precision(cls, value: Decimal) -> Decimal:
        if not value.is_finite() or value < 0:
            raise ValueError("amounts must be finite and non-negative")
        if value.as_tuple().exponent < -4:
            raise ValueError("amounts support at most four decimal places")
        if value >= Decimal("10000000000000000"):
            raise ValueError("amount exceeds the supported precision")
        return value

    @model_validator(mode="after")
    def validate_one_sided_amount(self):
        if (self.debit > 0) == (self.credit > 0):
            raise ValueError("exactly one of debit or credit must be greater than zero")
        return self


class JournalCreate(BaseModel):
    model_config = ConfigDict(extra="forbid")

    journal_number: str = Field(min_length=1, max_length=40)
    period_id: UUID
    effective_date: datetime.date
    description: str = Field(min_length=1, max_length=255)
    currency: str = "MMK"
    lines: list[JournalLineCreate] = Field(min_length=2, max_length=500)

    @field_validator("journal_number", "description")
    @classmethod
    def strip_text(cls, value: str) -> str:
        return value.strip()

    @field_validator("currency")
    @classmethod
    def validate_currency(cls, value: str) -> str:
        normalized = value.upper()
        if len(normalized) != 3 or not normalized.isalpha():
            raise ValueError("currency must be a three-letter ISO currency code")
        return normalized

    @model_validator(mode="after")
    def validate_balanced_lines(self):
        line_numbers = [line.line_number for line in self.lines]
        if len(line_numbers) != len(set(line_numbers)):
            raise ValueError("line_number values must be unique")
        total_debit = sum((line.debit for line in self.lines), Decimal(0))
        total_credit = sum((line.credit for line in self.lines), Decimal(0))
        if total_debit <= 0 or total_debit != total_credit:
            raise ValueError("journal debits and credits must be equal and greater than zero")
        return self


def _request_hash(payload: BaseModel | dict[str, str]) -> str:
    if isinstance(payload, BaseModel):
        data = payload.model_dump(mode="json")
    else:
        data = payload
    encoded = json.dumps(data, sort_keys=True, separators=(",", ":")).encode()
    return hashlib.sha256(encoded).hexdigest()


async def _claim_idempotency(
    session,
    principal: Principal,
    key: str,
    request_hash: str,
) -> tuple[IdempotencyKey, dict | None, int | None]:
    await session.execute(
        pg_insert(IdempotencyKey)
        .values(
            id=uuid4(),
            tenant_id=principal.tenant_id,
            key=key,
            request_hash=request_hash,
        )
        .on_conflict_do_nothing(index_elements=["tenant_id", "key"])
    )
    record = await session.scalar(
        select(IdempotencyKey)
        .where(
            IdempotencyKey.tenant_id == principal.tenant_id,
            IdempotencyKey.key == key,
        )
        .with_for_update()
    )
    if record is None:
        raise HTTPException(status_code=503, detail="idempotency store unavailable")
    if record.request_hash != request_hash:
        raise HTTPException(status_code=409, detail="Idempotency-Key was used for a different request")
    if record.response_body is not None:
        return record, record.response_body, record.response_status or 200
    if record.response_status is not None:
        raise HTTPException(status_code=409, detail="Idempotency record is incomplete")
    return record, None, None


def _complete_idempotency(
    record: IdempotencyKey,
    status_code: int,
    body: dict,
) -> None:
    record.response_status = status_code
    record.response_body = body


def _audit(
    session,
    principal: Principal,
    action: str,
    entity_type: str,
    entity_id: UUID,
    event_data: dict,
) -> None:
    session.add(
        AuditEvent(
            tenant_id=principal.tenant_id,
            actor_user_id=principal.user_id,
            action=action,
            entity_type=entity_type,
            entity_id=str(entity_id),
            event_data=event_data,
        )
    )


def _constraint_error(exc: DBAPIError) -> bool:
    original = exc.orig
    code = getattr(original, "sqlstate", None) or getattr(original, "pgcode", None)
    return bool(code and (code.startswith("23") or code == "P0001"))


def _database_unavailable() -> HTTPException:
    return HTTPException(status_code=503, detail="accounting database unavailable")


@router.post("/accounts", status_code=201)
async def create_account(
    payload: AccountCreate,
    idempotency_key: IdempotencyHeader,
    principal: AccountsCreate,
):
    if AsyncSessionLocal is None:
        raise _database_unavailable()
    body = None
    response_status = 201
    try:
        async with AsyncSessionLocal() as session, session.begin():
            await set_tenant_context_async(session, principal.tenant_id)
            record, cached_body, cached_status = await _claim_idempotency(
                session, principal, idempotency_key, _request_hash(payload)
            )
            if cached_body is not None:
                body, response_status = cached_body, cached_status or 200
            else:
                account = Account(
                    tenant_id=principal.tenant_id,
                    code=payload.code,
                    name=payload.name,
                    account_type=payload.account_type,
                    normal_balance=payload.normal_balance,
                )
                session.add(account)
                await session.flush()
                body = {
                    "id": str(account.id),
                    "code": account.code,
                    "name": account.name,
                    "account_type": account.account_type,
                    "normal_balance": account.normal_balance,
                    "is_active": account.is_active,
                }
                _audit(
                    session,
                    principal,
                    "account.created",
                    "account",
                    account.id,
                    {"code": account.code, "account_type": account.account_type},
                )
                _complete_idempotency(record, 201, body)
    except DBAPIError as exc:
        if _constraint_error(exc):
            raise HTTPException(status_code=409, detail="account conflicts with existing data") from exc
        raise _database_unavailable() from exc
    except SQLAlchemyError as exc:
        raise _database_unavailable() from exc
    return JSONResponse(status_code=response_status, content=body)


@router.get("/accounts")
async def list_accounts(principal: AccountsRead):
    if AsyncSessionLocal is None:
        raise _database_unavailable()
    try:
        async with AsyncSessionLocal() as session, session.begin():
            await set_tenant_context_async(session, principal.tenant_id)
            accounts = (
                await session.scalars(
                    select(Account)
                    .where(Account.tenant_id == principal.tenant_id)
                    .order_by(Account.code)
                )
            ).all()
            return [
                {
                    "id": str(account.id),
                    "code": account.code,
                    "name": account.name,
                    "account_type": account.account_type,
                    "normal_balance": account.normal_balance,
                    "is_active": account.is_active,
                }
                for account in accounts
            ]
    except SQLAlchemyError as exc:
        raise _database_unavailable() from exc


@router.post("/periods", status_code=201)
async def create_period(
    payload: PeriodCreate,
    idempotency_key: IdempotencyHeader,
    principal: PeriodsCreate,
):
    if AsyncSessionLocal is None:
        raise _database_unavailable()
    body = None
    response_status = 201
    try:
        async with AsyncSessionLocal() as session, session.begin():
            await set_tenant_context_async(session, principal.tenant_id)
            record, cached_body, cached_status = await _claim_idempotency(
                session, principal, idempotency_key, _request_hash(payload)
            )
            if cached_body is not None:
                body, response_status = cached_body, cached_status or 200
            else:
                await session.execute(
                    text("SELECT pg_advisory_xact_lock(hashtextextended(:tenant_key, 0))"),
                    {"tenant_key": str(principal.tenant_id)},
                )
                overlap = await session.scalar(
                    select(AccountingPeriod.id)
                    .where(
                        AccountingPeriod.tenant_id == principal.tenant_id,
                        AccountingPeriod.starts_on <= payload.ends_on,
                        AccountingPeriod.ends_on >= payload.starts_on,
                    )
                    .limit(1)
                )
                if overlap is not None:
                    raise HTTPException(status_code=409, detail="accounting period overlaps an existing period")
                period = AccountingPeriod(
                    tenant_id=principal.tenant_id,
                    name=payload.name,
                    starts_on=payload.starts_on,
                    ends_on=payload.ends_on,
                    status="OPEN",
                )
                session.add(period)
                await session.flush()
                body = {
                    "id": str(period.id),
                    "name": period.name,
                    "starts_on": period.starts_on.isoformat(),
                    "ends_on": period.ends_on.isoformat(),
                    "status": period.status,
                }
                _audit(
                    session,
                    principal,
                    "accounting_period.created",
                    "accounting_period",
                    period.id,
                    {"name": period.name, "starts_on": body["starts_on"], "ends_on": body["ends_on"]},
                )
                _complete_idempotency(record, 201, body)
    except HTTPException:
        raise
    except DBAPIError as exc:
        if _constraint_error(exc):
            raise HTTPException(status_code=409, detail="accounting period conflicts with existing data") from exc
        raise _database_unavailable() from exc
    except SQLAlchemyError as exc:
        raise _database_unavailable() from exc
    return JSONResponse(status_code=response_status, content=body)


@router.get("/periods")
async def list_periods(principal: PeriodsRead):
    if AsyncSessionLocal is None:
        raise _database_unavailable()
    try:
        async with AsyncSessionLocal() as session, session.begin():
            await set_tenant_context_async(session, principal.tenant_id)
            periods = (
                await session.scalars(
                    select(AccountingPeriod)
                    .where(AccountingPeriod.tenant_id == principal.tenant_id)
                    .order_by(AccountingPeriod.starts_on)
                )
            ).all()
            return [
                {
                    "id": str(period.id),
                    "name": period.name,
                    "starts_on": period.starts_on.isoformat(),
                    "ends_on": period.ends_on.isoformat(),
                    "status": period.status,
                }
                for period in periods
            ]
    except SQLAlchemyError as exc:
        raise _database_unavailable() from exc


@router.post("/periods/{period_id}/close")
async def close_period(
    period_id: UUID,
    idempotency_key: IdempotencyHeader,
    principal: PeriodsClose,
):
    if AsyncSessionLocal is None:
        raise _database_unavailable()
    request_hash = _request_hash({"operation": "close_period", "period_id": str(period_id)})
    body = None
    response_status = 200
    try:
        async with AsyncSessionLocal() as session, session.begin():
            await set_tenant_context_async(session, principal.tenant_id)
            record, cached_body, cached_status = await _claim_idempotency(
                session, principal, idempotency_key, request_hash
            )
            if cached_body is not None:
                body, response_status = cached_body, cached_status or 200
            else:
                period = await session.scalar(
                    select(AccountingPeriod)
                    .where(
                        AccountingPeriod.tenant_id == principal.tenant_id,
                        AccountingPeriod.id == period_id,
                    )
                    .with_for_update()
                )
                if period is None:
                    raise HTTPException(status_code=404, detail="accounting period not found")
                if period.status == "OPEN":
                    draft_count = await session.scalar(
                        select(func.count())
                        .select_from(JournalEntry)
                        .where(
                            JournalEntry.tenant_id == principal.tenant_id,
                            JournalEntry.period_id == period.id,
                            JournalEntry.status == "DRAFT",
                        )
                    )
                    if draft_count:
                        raise HTTPException(
                            status_code=409,
                            detail="accounting period has unposted draft journals",
                        )
                    period.status = "CLOSED"
                    _audit(
                        session,
                        principal,
                        "accounting_period.closed",
                        "accounting_period",
                        period.id,
                        {"name": period.name},
                    )
                body = {"id": str(period.id), "name": period.name, "status": period.status}
                _complete_idempotency(record, 200, body)
    except HTTPException:
        raise
    except DBAPIError as exc:
        if _constraint_error(exc):
            raise HTTPException(status_code=409, detail="accounting period could not be closed") from exc
        raise _database_unavailable() from exc
    except SQLAlchemyError as exc:
        raise _database_unavailable() from exc
    return JSONResponse(status_code=response_status, content=body)


@router.post("/journals", status_code=201)
async def create_journal(
    payload: JournalCreate,
    idempotency_key: IdempotencyHeader,
    principal: JournalsCreate,
):
    if AsyncSessionLocal is None:
        raise _database_unavailable()
    body = None
    response_status = 201
    try:
        async with AsyncSessionLocal() as session, session.begin():
            await set_tenant_context_async(session, principal.tenant_id)
            record, cached_body, cached_status = await _claim_idempotency(
                session, principal, idempotency_key, _request_hash(payload)
            )
            if cached_body is not None:
                body, response_status = cached_body, cached_status or 200
            else:
                period = await session.scalar(
                    select(AccountingPeriod)
                    .where(
                        AccountingPeriod.tenant_id == principal.tenant_id,
                        AccountingPeriod.id == payload.period_id,
                    )
                    .with_for_update()
                )
                if period is None:
                    raise HTTPException(status_code=404, detail="accounting period not found")
                if period.status != "OPEN":
                    raise HTTPException(status_code=409, detail="accounting period is closed")
                if not period.starts_on <= payload.effective_date <= period.ends_on:
                    raise HTTPException(status_code=422, detail="journal date is outside accounting period")

                account_ids = {line.account_id for line in payload.lines}
                active_account_ids = set(
                    (
                        await session.scalars(
                            select(Account.id).where(
                                Account.tenant_id == principal.tenant_id,
                                Account.id.in_(account_ids),
                                Account.is_active.is_(True),
                            )
                        )
                    ).all()
                )
                if active_account_ids != account_ids:
                    raise HTTPException(status_code=422, detail="one or more accounts are missing or inactive")

                journal = JournalEntry(
                    tenant_id=principal.tenant_id,
                    period_id=period.id,
                    created_by=principal.user_id,
                    journal_number=payload.journal_number,
                    effective_date=payload.effective_date,
                    description=payload.description,
                    currency=payload.currency,
                    status="DRAFT",
                )
                session.add(journal)
                await session.flush()
                for line in payload.lines:
                    session.add(
                        JournalLine(
                            tenant_id=principal.tenant_id,
                            journal_id=journal.id,
                            account_id=line.account_id,
                            line_number=line.line_number,
                            description=line.description,
                            debit=line.debit,
                            credit=line.credit,
                        )
                    )
                await session.flush()
                total_debit = sum((line.debit for line in payload.lines), Decimal(0))
                total_credit = sum((line.credit for line in payload.lines), Decimal(0))
                body = {
                    "id": str(journal.id),
                    "journal_number": journal.journal_number,
                    "effective_date": journal.effective_date.isoformat(),
                    "currency": journal.currency,
                    "status": journal.status,
                    "total_debit": str(total_debit),
                    "total_credit": str(total_credit),
                    "line_count": len(payload.lines),
                }
                _audit(
                    session,
                    principal,
                    "journal.created",
                    "journal_entry",
                    journal.id,
                    {
                        "journal_number": journal.journal_number,
                        "currency": journal.currency,
                        "total_debit": str(total_debit),
                        "total_credit": str(total_credit),
                        "line_count": len(payload.lines),
                    },
                )
                _complete_idempotency(record, 201, body)
    except HTTPException:
        raise
    except DBAPIError as exc:
        if _constraint_error(exc):
            raise HTTPException(status_code=409, detail="journal conflicts with an existing accounting record") from exc
        raise _database_unavailable() from exc
    except SQLAlchemyError as exc:
        raise _database_unavailable() from exc
    return JSONResponse(status_code=response_status, content=body)


@router.post("/journals/{journal_id}/post")
async def post_journal(
    journal_id: UUID,
    idempotency_key: IdempotencyHeader,
    principal: JournalsPost,
):
    if AsyncSessionLocal is None:
        raise _database_unavailable()
    request_hash = _request_hash({"operation": "post_journal", "journal_id": str(journal_id)})
    body = None
    response_status = 200
    try:
        async with AsyncSessionLocal() as session, session.begin():
            await set_tenant_context_async(session, principal.tenant_id)
            record, cached_body, cached_status = await _claim_idempotency(
                session, principal, idempotency_key, request_hash
            )
            if cached_body is not None:
                body, response_status = cached_body, cached_status or 200
            else:
                journal = await session.scalar(
                    select(JournalEntry)
                    .where(
                        JournalEntry.tenant_id == principal.tenant_id,
                        JournalEntry.id == journal_id,
                    )
                    .with_for_update()
                )
                if journal is None:
                    raise HTTPException(status_code=404, detail="journal not found")
                if journal.status != "DRAFT":
                    raise HTTPException(status_code=409, detail="only draft journals can be posted")

                period = await session.scalar(
                    select(AccountingPeriod)
                    .where(
                        AccountingPeriod.tenant_id == principal.tenant_id,
                        AccountingPeriod.id == journal.period_id,
                    )
                    .with_for_update()
                )
                if period is None or period.status != "OPEN":
                    raise HTTPException(status_code=409, detail="accounting period is not open")
                if not period.starts_on <= journal.effective_date <= period.ends_on:
                    raise HTTPException(status_code=409, detail="journal date is outside accounting period")

                lines = (
                    await session.scalars(
                        select(JournalLine).where(
                            JournalLine.tenant_id == principal.tenant_id,
                            JournalLine.journal_id == journal.id,
                        )
                    )
                ).all()
                if len(lines) < 2:
                    raise HTTPException(status_code=409, detail="journal must contain at least two lines")
                total_debit = sum((line.debit for line in lines), Decimal(0))
                total_credit = sum((line.credit for line in lines), Decimal(0))
                if total_debit <= 0 or total_debit != total_credit:
                    raise HTTPException(status_code=409, detail="journal is not balanced")
                active_count = await session.scalar(
                    select(func.count())
                    .select_from(Account)
                    .where(
                        Account.tenant_id == principal.tenant_id,
                        Account.id.in_({line.account_id for line in lines}),
                        Account.is_active.is_(True),
                    )
                )
                if active_count != len({line.account_id for line in lines}):
                    raise HTTPException(status_code=409, detail="journal contains an inactive account")

                journal.status = "POSTED"
                journal.posted_at = datetime.now(UTC)
                _audit(
                    session,
                    principal,
                    "journal.posted",
                    "journal_entry",
                    journal.id,
                    {
                        "journal_number": journal.journal_number,
                        "currency": journal.currency,
                        "total_debit": str(total_debit),
                        "total_credit": str(total_credit),
                    },
                )
                body = {
                    "id": str(journal.id),
                    "journal_number": journal.journal_number,
                    "status": journal.status,
                    "posted_at": journal.posted_at.isoformat(),
                    "currency": journal.currency,
                    "total_debit": str(total_debit),
                    "total_credit": str(total_credit),
                }
                _complete_idempotency(record, 200, body)
    except HTTPException:
        raise
    except DBAPIError as exc:
        if _constraint_error(exc):
            raise HTTPException(status_code=409, detail="database rejected journal posting") from exc
        raise _database_unavailable() from exc
    except SQLAlchemyError as exc:
        raise _database_unavailable() from exc
    return JSONResponse(status_code=response_status, content=body)


@router.get("/journals/{journal_id}")
async def get_journal(journal_id: UUID, principal: JournalsRead):
    if AsyncSessionLocal is None:
        raise _database_unavailable()
    try:
        async with AsyncSessionLocal() as session, session.begin():
            await set_tenant_context_async(session, principal.tenant_id)
            journal = await session.scalar(
                select(JournalEntry).where(
                    JournalEntry.tenant_id == principal.tenant_id,
                    JournalEntry.id == journal_id,
                )
            )
            if journal is None:
                raise HTTPException(status_code=404, detail="journal not found")
            lines = (
                await session.scalars(
                    select(JournalLine)
                    .where(
                        JournalLine.tenant_id == principal.tenant_id,
                        JournalLine.journal_id == journal.id,
                    )
                    .order_by(JournalLine.line_number)
                )
            ).all()
            return {
                "id": str(journal.id),
                "journal_number": journal.journal_number,
                "effective_date": journal.effective_date.isoformat(),
                "description": journal.description,
                "currency": journal.currency,
                "status": journal.status,
                "posted_at": journal.posted_at.isoformat() if journal.posted_at else None,
                "lines": [
                    {
                        "line_number": line.line_number,
                        "account_id": str(line.account_id),
                        "description": line.description,
                        "debit": str(line.debit),
                        "credit": str(line.credit),
                    }
                    for line in lines
                ],
            }
    except HTTPException:
        raise
    except SQLAlchemyError as exc:
        raise _database_unavailable() from exc
