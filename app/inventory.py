"""Tenant-scoped inventory, stock movement and reservation API."""

from decimal import Decimal
from typing import Annotated, Literal
from uuid import UUID, uuid4

from fastapi import APIRouter, Depends, Header, HTTPException, Query
from fastapi.responses import JSONResponse
from pydantic import BaseModel, ConfigDict, Field, field_validator
from sqlalchemy import select
from sqlalchemy.exc import DBAPIError, SQLAlchemyError

from app.database import AsyncSessionLocal
from app.dependencies import Principal, require_permission
from app.models import (
    InventoryItem,
    StockBalance,
    StockMovement,
    StockReservation,
    Warehouse,
)
from app.tenant_context import set_tenant_context_async
from app.transaction_support import (
    add_audit_event,
    claim_idempotency,
    complete_idempotency,
    database_unavailable,
    is_constraint_error,
    request_hash,
)


router = APIRouter(tags=["inventory"])
IdempotencyHeader = Annotated[str, Header(alias="Idempotency-Key", min_length=8, max_length=200)]
WarehousesRead = Annotated[Principal, Depends(require_permission("inventory.warehouses.read"))]
WarehousesCreate = Annotated[Principal, Depends(require_permission("inventory.warehouses.create"))]
ItemsRead = Annotated[Principal, Depends(require_permission("inventory.items.read"))]
ItemsCreate = Annotated[Principal, Depends(require_permission("inventory.items.create"))]
StockRead = Annotated[Principal, Depends(require_permission("inventory.stock.read"))]
StockReceive = Annotated[Principal, Depends(require_permission("inventory.stock.receive"))]
StockIssue = Annotated[Principal, Depends(require_permission("inventory.stock.issue"))]
StockReserve = Annotated[Principal, Depends(require_permission("inventory.stock.reserve"))]
StockRelease = Annotated[Principal, Depends(require_permission("inventory.stock.release"))]
StockConsume = Annotated[Principal, Depends(require_permission("inventory.stock.consume"))]


def _validate_quantity(value: Decimal, *, allow_zero: bool = False) -> Decimal:
    if not value.is_finite() or value < 0 or (not allow_zero and value == 0):
        raise ValueError("quantity must be finite and positive")
    if value.as_tuple().exponent < -4:
        raise ValueError("quantities support at most four decimal places")
    if value >= Decimal(10000000000000000):
        raise ValueError("quantity exceeds supported precision")
    return value


class WarehouseCreate(BaseModel):
    model_config = ConfigDict(extra="forbid")

    code: str = Field(min_length=1, max_length=40)
    name: str = Field(min_length=1, max_length=160)
    location: str = Field(default="", max_length=255)

    @field_validator("code", "name", "location")
    @classmethod
    def strip_text(cls, value: str) -> str:
        return value.strip()


class InventoryItemCreate(BaseModel):
    model_config = ConfigDict(extra="forbid")

    sku: str = Field(min_length=1, max_length=64)
    name: str = Field(min_length=1, max_length=160)
    base_uom: str = Field(min_length=1, max_length=12)
    reorder_point: Decimal = Decimal(0)
    safety_stock: Decimal = Decimal(0)

    @field_validator("sku", "name")
    @classmethod
    def strip_text(cls, value: str) -> str:
        return value.strip()

    @field_validator("base_uom")
    @classmethod
    def normalize_uom(cls, value: str) -> str:
        return value.strip().upper()

    @field_validator("reorder_point", "safety_stock")
    @classmethod
    def validate_threshold(cls, value: Decimal) -> Decimal:
        return _validate_quantity(value, allow_zero=True)


class StockReceiptCreate(BaseModel):
    model_config = ConfigDict(extra="forbid")

    warehouse_id: UUID
    item_id: UUID
    quantity: Decimal
    unit_cost: Decimal | None = None
    source_type: str = Field(default="MANUAL_RECEIPT", max_length=40)
    source_id: str | None = Field(default=None, max_length=120)

    @field_validator("quantity")
    @classmethod
    def validate_quantity(cls, value: Decimal) -> Decimal:
        return _validate_quantity(value)

    @field_validator("unit_cost")
    @classmethod
    def validate_unit_cost(cls, value: Decimal | None) -> Decimal | None:
        if value is not None:
            return _validate_quantity(value, allow_zero=True)
        return value


class StockIssueCreate(BaseModel):
    model_config = ConfigDict(extra="forbid")

    warehouse_id: UUID
    item_id: UUID
    quantity: Decimal
    source_type: str = Field(default="MANUAL_ISSUE", max_length=40)
    source_id: str | None = Field(default=None, max_length=120)

    @field_validator("quantity")
    @classmethod
    def validate_quantity(cls, value: Decimal) -> Decimal:
        return _validate_quantity(value)


class StockReservationCreate(BaseModel):
    model_config = ConfigDict(extra="forbid")

    warehouse_id: UUID
    item_id: UUID
    reference_type: str = Field(min_length=1, max_length=40)
    reference_id: str = Field(min_length=1, max_length=120)
    quantity: Decimal

    @field_validator("reference_type", "reference_id")
    @classmethod
    def strip_reference(cls, value: str) -> str:
        return value.strip()

    @field_validator("quantity")
    @classmethod
    def validate_quantity(cls, value: Decimal) -> Decimal:
        return _validate_quantity(value)


async def _ensure_active_stock_entities(
    session,
    tenant_id: UUID,
    warehouse_id: UUID,
    item_id: UUID,
) -> None:
    warehouse = await session.scalar(
        select(Warehouse).where(
            Warehouse.tenant_id == tenant_id,
            Warehouse.id == warehouse_id,
            Warehouse.is_active.is_(True),
        )
    )
    item = await session.scalar(
        select(InventoryItem).where(
            InventoryItem.tenant_id == tenant_id,
            InventoryItem.id == item_id,
            InventoryItem.is_active.is_(True),
        )
    )
    if warehouse is None:
        raise HTTPException(status_code=404, detail="active warehouse not found")
    if item is None:
        raise HTTPException(status_code=404, detail="active inventory item not found")


async def _locked_balance(session, tenant_id: UUID, warehouse_id: UUID, item_id: UUID):
    return await session.scalar(
        select(StockBalance)
        .where(
            StockBalance.tenant_id == tenant_id,
            StockBalance.warehouse_id == warehouse_id,
            StockBalance.item_id == item_id,
        )
        .with_for_update()
    )


def _balance_payload(balance: StockBalance) -> dict:
    return {
        "warehouse_id": str(balance.warehouse_id),
        "item_id": str(balance.item_id),
        "quantity_on_hand": str(balance.quantity_on_hand),
        "quantity_reserved": str(balance.quantity_reserved),
        "quantity_available": str(balance.quantity_on_hand - balance.quantity_reserved),
    }


@router.post("/warehouses", status_code=201)
async def create_warehouse(
    payload: WarehouseCreate,
    idempotency_key: IdempotencyHeader,
    principal: WarehousesCreate,
):
    if AsyncSessionLocal is None:
        raise database_unavailable()
    body = None
    try:
        async with AsyncSessionLocal() as session, session.begin():
            await set_tenant_context_async(session, principal.tenant_id)
            record, cached_body, cached_status = await claim_idempotency(
                session, principal.tenant_id, idempotency_key, request_hash(payload)
            )
            if cached_body is not None:
                body = cached_body
                response_status = cached_status or 200
            else:
                warehouse = Warehouse(
                    tenant_id=principal.tenant_id,
                    code=payload.code,
                    name=payload.name,
                    location=payload.location,
                )
                session.add(warehouse)
                await session.flush()
                body = {
                    "id": str(warehouse.id),
                    "code": warehouse.code,
                    "name": warehouse.name,
                    "location": warehouse.location,
                    "is_active": warehouse.is_active,
                }
                add_audit_event(
                    session,
                    principal.tenant_id,
                    principal.user_id,
                    "warehouse.created",
                    "warehouse",
                    warehouse.id,
                    {"code": warehouse.code},
                )
                complete_idempotency(record, 201, body)
                response_status = 201
    except DBAPIError as exc:
        if is_constraint_error(exc):
            raise HTTPException(status_code=409, detail="warehouse code already exists") from exc
        raise database_unavailable() from exc
    except SQLAlchemyError as exc:
        raise database_unavailable() from exc
    return JSONResponse(status_code=response_status, content=body)


@router.get("/warehouses")
async def list_warehouses(principal: WarehousesRead):
    if AsyncSessionLocal is None:
        raise database_unavailable()
    try:
        async with AsyncSessionLocal() as session, session.begin():
            await set_tenant_context_async(session, principal.tenant_id)
            warehouses = (
                await session.scalars(
                    select(Warehouse)
                    .where(Warehouse.tenant_id == principal.tenant_id)
                    .order_by(Warehouse.code)
                )
            ).all()
            return [
                {
                    "id": str(row.id),
                    "code": row.code,
                    "name": row.name,
                    "location": row.location,
                    "is_active": row.is_active,
                }
                for row in warehouses
            ]
    except SQLAlchemyError as exc:
        raise database_unavailable() from exc


@router.post("/items", status_code=201)
async def create_inventory_item(
    payload: InventoryItemCreate,
    idempotency_key: IdempotencyHeader,
    principal: ItemsCreate,
):
    if AsyncSessionLocal is None:
        raise database_unavailable()
    body = None
    try:
        async with AsyncSessionLocal() as session, session.begin():
            await set_tenant_context_async(session, principal.tenant_id)
            record, cached_body, cached_status = await claim_idempotency(
                session, principal.tenant_id, idempotency_key, request_hash(payload)
            )
            if cached_body is not None:
                body = cached_body
                response_status = cached_status or 200
            else:
                item = InventoryItem(
                    tenant_id=principal.tenant_id,
                    sku=payload.sku,
                    name=payload.name,
                    base_uom=payload.base_uom,
                    reorder_point=payload.reorder_point,
                    safety_stock=payload.safety_stock,
                )
                session.add(item)
                await session.flush()
                body = {
                    "id": str(item.id),
                    "sku": item.sku,
                    "name": item.name,
                    "base_uom": item.base_uom,
                    "reorder_point": str(item.reorder_point),
                    "safety_stock": str(item.safety_stock),
                    "is_active": item.is_active,
                }
                add_audit_event(
                    session,
                    principal.tenant_id,
                    principal.user_id,
                    "inventory_item.created",
                    "inventory_item",
                    item.id,
                    {"sku": item.sku, "base_uom": item.base_uom},
                )
                complete_idempotency(record, 201, body)
                response_status = 201
    except DBAPIError as exc:
        if is_constraint_error(exc):
            raise HTTPException(status_code=409, detail="inventory SKU already exists") from exc
        raise database_unavailable() from exc
    except SQLAlchemyError as exc:
        raise database_unavailable() from exc
    return JSONResponse(status_code=response_status, content=body)


@router.get("/items")
async def list_inventory_items(principal: ItemsRead):
    if AsyncSessionLocal is None:
        raise database_unavailable()
    try:
        async with AsyncSessionLocal() as session, session.begin():
            await set_tenant_context_async(session, principal.tenant_id)
            items = (
                await session.scalars(
                    select(InventoryItem)
                    .where(InventoryItem.tenant_id == principal.tenant_id)
                    .order_by(InventoryItem.sku)
                )
            ).all()
            return [
                {
                    "id": str(row.id),
                    "sku": row.sku,
                    "name": row.name,
                    "base_uom": row.base_uom,
                    "reorder_point": str(row.reorder_point),
                    "safety_stock": str(row.safety_stock),
                    "is_active": row.is_active,
                }
                for row in items
            ]
    except SQLAlchemyError as exc:
        raise database_unavailable() from exc


@router.post("/stock/receipts", status_code=201)
async def receive_stock(
    payload: StockReceiptCreate,
    idempotency_key: IdempotencyHeader,
    principal: StockReceive,
):
    if AsyncSessionLocal is None:
        raise database_unavailable()
    body = None
    try:
        async with AsyncSessionLocal() as session, session.begin():
            await set_tenant_context_async(session, principal.tenant_id)
            record, cached_body, cached_status = await claim_idempotency(
                session, principal.tenant_id, idempotency_key, request_hash(payload)
            )
            if cached_body is not None:
                body = cached_body
                response_status = cached_status or 200
            else:
                await _ensure_active_stock_entities(
                    session, principal.tenant_id, payload.warehouse_id, payload.item_id
                )
                movement = StockMovement(
                    tenant_id=principal.tenant_id,
                    warehouse_id=payload.warehouse_id,
                    item_id=payload.item_id,
                    movement_type="RECEIPT",
                    direction="IN",
                    quantity=payload.quantity,
                    unit_cost=payload.unit_cost,
                    source_type=payload.source_type,
                    source_id=payload.source_id,
                    created_by=principal.user_id,
                )
                session.add(movement)
                await session.flush()
                balance = await _locked_balance(
                    session, principal.tenant_id, payload.warehouse_id, payload.item_id
                )
                body = {
                    "movement_id": str(movement.id),
                    "movement_type": movement.movement_type,
                    "quantity": str(movement.quantity),
                    "unit_cost": str(movement.unit_cost) if movement.unit_cost is not None else None,
                    "balance": _balance_payload(balance),
                }
                add_audit_event(
                    session,
                    principal.tenant_id,
                    principal.user_id,
                    "stock.received",
                    "stock_movement",
                    movement.id,
                    {
                        "warehouse_id": str(payload.warehouse_id),
                        "item_id": str(payload.item_id),
                        "quantity": str(payload.quantity),
                        "source_type": payload.source_type,
                        "source_id": payload.source_id,
                    },
                )
                complete_idempotency(record, 201, body)
                response_status = 201
    except HTTPException:
        raise
    except DBAPIError as exc:
        if is_constraint_error(exc):
            raise HTTPException(status_code=409, detail="stock receipt conflicts with inventory constraints") from exc
        raise database_unavailable() from exc
    except SQLAlchemyError as exc:
        raise database_unavailable() from exc
    return JSONResponse(status_code=response_status, content=body)


@router.post("/stock/issues")
async def issue_stock(
    payload: StockIssueCreate,
    idempotency_key: IdempotencyHeader,
    principal: StockIssue,
):
    if AsyncSessionLocal is None:
        raise database_unavailable()
    body = None
    try:
        async with AsyncSessionLocal() as session, session.begin():
            await set_tenant_context_async(session, principal.tenant_id)
            record, cached_body, cached_status = await claim_idempotency(
                session, principal.tenant_id, idempotency_key, request_hash(payload)
            )
            if cached_body is not None:
                body = cached_body
                response_status = cached_status or 200
            else:
                await _ensure_active_stock_entities(
                    session, principal.tenant_id, payload.warehouse_id, payload.item_id
                )
                balance = await _locked_balance(
                    session, principal.tenant_id, payload.warehouse_id, payload.item_id
                )
                if balance is None or balance.quantity_on_hand - balance.quantity_reserved < payload.quantity:
                    raise HTTPException(status_code=409, detail="insufficient available stock")
                movement = StockMovement(
                    tenant_id=principal.tenant_id,
                    warehouse_id=payload.warehouse_id,
                    item_id=payload.item_id,
                    movement_type="ISSUE",
                    direction="OUT",
                    quantity=payload.quantity,
                    source_type=payload.source_type,
                    source_id=payload.source_id,
                    created_by=principal.user_id,
                )
                session.add(movement)
                await session.flush()
                await session.refresh(balance)
                body = {
                    "movement_id": str(movement.id),
                    "movement_type": movement.movement_type,
                    "quantity": str(movement.quantity),
                    "balance": _balance_payload(balance),
                }
                add_audit_event(
                    session,
                    principal.tenant_id,
                    principal.user_id,
                    "stock.issued",
                    "stock_movement",
                    movement.id,
                    {
                        "warehouse_id": str(payload.warehouse_id),
                        "item_id": str(payload.item_id),
                        "quantity": str(payload.quantity),
                        "source_type": payload.source_type,
                        "source_id": payload.source_id,
                    },
                )
                complete_idempotency(record, 201, body)
                response_status = 201
    except HTTPException:
        raise
    except DBAPIError as exc:
        if is_constraint_error(exc):
            raise HTTPException(status_code=409, detail="stock issue violates available quantity") from exc
        raise database_unavailable() from exc
    except SQLAlchemyError as exc:
        raise database_unavailable() from exc
    return JSONResponse(status_code=response_status, content=body)


@router.post("/stock/reservations", status_code=201)
async def reserve_stock(
    payload: StockReservationCreate,
    idempotency_key: IdempotencyHeader,
    principal: StockReserve,
):
    if AsyncSessionLocal is None:
        raise database_unavailable()
    body = None
    try:
        async with AsyncSessionLocal() as session, session.begin():
            await set_tenant_context_async(session, principal.tenant_id)
            record, cached_body, cached_status = await claim_idempotency(
                session, principal.tenant_id, idempotency_key, request_hash(payload)
            )
            if cached_body is not None:
                body = cached_body
                response_status = cached_status or 200
            else:
                await _ensure_active_stock_entities(
                    session, principal.tenant_id, payload.warehouse_id, payload.item_id
                )
                balance = await _locked_balance(
                    session, principal.tenant_id, payload.warehouse_id, payload.item_id
                )
                if balance is None or balance.quantity_on_hand - balance.quantity_reserved < payload.quantity:
                    raise HTTPException(status_code=409, detail="insufficient available stock to reserve")
                reservation = StockReservation(
                    tenant_id=principal.tenant_id,
                    warehouse_id=payload.warehouse_id,
                    item_id=payload.item_id,
                    reference_type=payload.reference_type,
                    reference_id=payload.reference_id,
                    quantity=payload.quantity,
                    status="ACTIVE",
                    created_by=principal.user_id,
                )
                session.add(reservation)
                await session.flush()
                await session.refresh(balance)
                body = {
                    "id": str(reservation.id),
                    "reference_type": reservation.reference_type,
                    "reference_id": reservation.reference_id,
                    "quantity": str(reservation.quantity),
                    "status": reservation.status,
                    "balance": _balance_payload(balance),
                }
                add_audit_event(
                    session,
                    principal.tenant_id,
                    principal.user_id,
                    "stock.reserved",
                    "stock_reservation",
                    reservation.id,
                    {
                        "warehouse_id": str(payload.warehouse_id),
                        "item_id": str(payload.item_id),
                        "quantity": str(payload.quantity),
                        "reference_type": payload.reference_type,
                        "reference_id": payload.reference_id,
                    },
                )
                complete_idempotency(record, 201, body)
                response_status = 201
    except HTTPException:
        raise
    except DBAPIError as exc:
        if is_constraint_error(exc):
            raise HTTPException(status_code=409, detail="stock reservation violates availability or uniqueness") from exc
        raise database_unavailable() from exc
    except SQLAlchemyError as exc:
        raise database_unavailable() from exc
    return JSONResponse(status_code=response_status, content=body)


async def _change_reservation(
    reservation_id: UUID,
    idempotency_key: str,
    principal: Principal,
    action: Literal["release", "consume"],
):
    if AsyncSessionLocal is None:
        raise database_unavailable()
    payload_hash = request_hash({"operation": action, "reservation_id": str(reservation_id)})
    body = None
    try:
        async with AsyncSessionLocal() as session, session.begin():
            await set_tenant_context_async(session, principal.tenant_id)
            record, cached_body, cached_status = await claim_idempotency(
                session, principal.tenant_id, idempotency_key, payload_hash
            )
            if cached_body is not None:
                body = cached_body
                response_status = cached_status or 200
            else:
                reservation = await session.scalar(
                    select(StockReservation)
                    .where(
                        StockReservation.tenant_id == principal.tenant_id,
                        StockReservation.id == reservation_id,
                    )
                    .with_for_update()
                )
                if reservation is None:
                    raise HTTPException(status_code=404, detail="stock reservation not found")
                if reservation.status != "ACTIVE":
                    raise HTTPException(status_code=409, detail="only active reservations can be changed")
                balance = await _locked_balance(
                    session,
                    principal.tenant_id,
                    reservation.warehouse_id,
                    reservation.item_id,
                )
                if balance is None:
                    raise HTTPException(status_code=409, detail="stock balance not found")

                reservation.status = "RELEASED" if action == "release" else "CONSUMED"
                await session.flush()
                movement_id = None
                if action == "consume":
                    movement = StockMovement(
                        tenant_id=principal.tenant_id,
                        warehouse_id=reservation.warehouse_id,
                        item_id=reservation.item_id,
                        movement_type="RESERVATION_CONSUMPTION",
                        direction="OUT",
                        quantity=reservation.quantity,
                        source_type=reservation.reference_type,
                        source_id=reservation.reference_id,
                        created_by=principal.user_id,
                    )
                    session.add(movement)
                    await session.flush()
                    movement_id = str(movement.id)
                await session.refresh(balance)
                body = {
                    "id": str(reservation.id),
                    "status": reservation.status,
                    "quantity": str(reservation.quantity),
                    "movement_id": movement_id,
                    "balance": _balance_payload(balance),
                }
                add_audit_event(
                    session,
                    principal.tenant_id,
                    principal.user_id,
                    f"stock.reservation_{action}d",
                    "stock_reservation",
                    reservation.id,
                    {
                        "warehouse_id": str(reservation.warehouse_id),
                        "item_id": str(reservation.item_id),
                        "quantity": str(reservation.quantity),
                    },
                )
                complete_idempotency(record, 200, body)
                response_status = 200
    except HTTPException:
        raise
    except DBAPIError as exc:
        if is_constraint_error(exc):
            raise HTTPException(status_code=409, detail="stock reservation transition failed") from exc
        raise database_unavailable() from exc
    except SQLAlchemyError as exc:
        raise database_unavailable() from exc
    return JSONResponse(status_code=response_status, content=body)


@router.post("/stock/reservations/{reservation_id}/release")
async def release_stock_reservation(
    reservation_id: UUID,
    idempotency_key: IdempotencyHeader,
    principal: StockRelease,
):
    return await _change_reservation(reservation_id, idempotency_key, principal, "release")


@router.post("/stock/reservations/{reservation_id}/consume")
async def consume_stock_reservation(
    reservation_id: UUID,
    idempotency_key: IdempotencyHeader,
    principal: StockConsume,
):
    return await _change_reservation(reservation_id, idempotency_key, principal, "consume")


@router.get("/stock/balances")
async def list_stock_balances(
    principal: StockRead,
    warehouse_id: UUID | None = None,
):
    if AsyncSessionLocal is None:
        raise database_unavailable()
    try:
        async with AsyncSessionLocal() as session, session.begin():
            await set_tenant_context_async(session, principal.tenant_id)
            statement = (
                select(StockBalance, Warehouse, InventoryItem)
                .join(
                    Warehouse,
                    (Warehouse.tenant_id == StockBalance.tenant_id)
                    & (Warehouse.id == StockBalance.warehouse_id),
                )
                .join(
                    InventoryItem,
                    (InventoryItem.tenant_id == StockBalance.tenant_id)
                    & (InventoryItem.id == StockBalance.item_id),
                )
                .where(StockBalance.tenant_id == principal.tenant_id)
                .order_by(Warehouse.code, InventoryItem.sku)
            )
            if warehouse_id is not None:
                statement = statement.where(StockBalance.warehouse_id == warehouse_id)
            rows = (await session.execute(statement)).all()
            return [
                {
                    **_balance_payload(balance),
                    "warehouse_code": warehouse.code,
                    "warehouse_name": warehouse.name,
                    "sku": item.sku,
                    "item_name": item.name,
                    "base_uom": item.base_uom,
                    "reorder_point": str(item.reorder_point),
                    "safety_stock": str(item.safety_stock),
                }
                for balance, warehouse, item in rows
            ]
    except SQLAlchemyError as exc:
        raise database_unavailable() from exc


@router.get("/stock/movements")
async def list_stock_movements(
    principal: StockRead,
    limit: Annotated[int, Query(ge=1, le=500)] = 100,
):
    if AsyncSessionLocal is None:
        raise database_unavailable()
    try:
        async with AsyncSessionLocal() as session, session.begin():
            await set_tenant_context_async(session, principal.tenant_id)
            movements = (
                await session.scalars(
                    select(StockMovement)
                    .where(StockMovement.tenant_id == principal.tenant_id)
                    .order_by(StockMovement.occurred_at.desc())
                    .limit(limit)
                )
            ).all()
            return [
                {
                    "id": str(row.id),
                    "warehouse_id": str(row.warehouse_id),
                    "item_id": str(row.item_id),
                    "movement_type": row.movement_type,
                    "direction": row.direction,
                    "quantity": str(row.quantity),
                    "unit_cost": str(row.unit_cost) if row.unit_cost is not None else None,
                    "source_type": row.source_type,
                    "source_id": row.source_id,
                    "occurred_at": row.occurred_at.isoformat(),
                }
                for row in movements
            ]
    except SQLAlchemyError as exc:
        raise database_unavailable() from exc
