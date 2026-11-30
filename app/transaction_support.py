"""Shared transactional helpers for idempotency and audit events."""

import hashlib
import json
from uuid import UUID, uuid4

from fastapi import HTTPException
from pydantic import BaseModel
from sqlalchemy import select
from sqlalchemy.dialects.postgresql import insert as pg_insert
from sqlalchemy.exc import DBAPIError

from app.models import AuditEvent, IdempotencyKey


def request_hash(payload: BaseModel | dict[str, str]) -> str:
    data = payload.model_dump(mode="json") if isinstance(payload, BaseModel) else payload
    encoded = json.dumps(data, sort_keys=True, separators=(",", ":")).encode()
    return hashlib.sha256(encoded).hexdigest()


async def claim_idempotency(
    session,
    tenant_id: UUID,
    key: str,
    payload_hash: str,
) -> tuple[IdempotencyKey, dict | None, int | None]:
    await session.execute(
        pg_insert(IdempotencyKey)
        .values(
            id=uuid4(),
            tenant_id=tenant_id,
            key=key,
            request_hash=payload_hash,
        )
        .on_conflict_do_nothing(
            index_elements=[IdempotencyKey.tenant_id, IdempotencyKey.key]
        )
    )
    record = await session.scalar(
        select(IdempotencyKey)
        .where(IdempotencyKey.tenant_id == tenant_id, IdempotencyKey.key == key)
        .with_for_update()
    )
    if record is None:
        raise HTTPException(status_code=503, detail="idempotency store unavailable")
    if record.request_hash != payload_hash:
        raise HTTPException(status_code=409, detail="Idempotency-Key was used for a different request")
    if record.response_body is not None:
        return record, record.response_body, record.response_status or 200
    if record.response_status is not None:
        raise HTTPException(status_code=409, detail="Idempotency record is incomplete")
    return record, None, None


def complete_idempotency(record: IdempotencyKey, status_code: int, body: dict) -> None:
    record.response_status = status_code
    record.response_body = body


def add_audit_event(
    session,
    tenant_id: UUID,
    actor_user_id: UUID | None,
    action: str,
    entity_type: str,
    entity_id: UUID,
    event_data: dict,
) -> None:
    session.add(
        AuditEvent(
            tenant_id=tenant_id,
            actor_user_id=actor_user_id,
            action=action,
            entity_type=entity_type,
            entity_id=str(entity_id),
            event_data=event_data,
        )
    )


def is_constraint_error(exc: DBAPIError) -> bool:
    original = exc.orig
    code = getattr(original, "sqlstate", None) or getattr(original, "pgcode", None)
    return bool(code and (code.startswith("23") or code == "P0001"))


def database_unavailable() -> HTTPException:
    return HTTPException(status_code=503, detail="database unavailable")
