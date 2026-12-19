#!/usr/bin/env python3
"""Validate the repository OpenAPI 3.1 contract without starting the API.

Checks structural invariants that the method+path coverage script cannot prove:
OpenAPI version, unique operationIds, local $ref resolution, path parameter
declarations, response descriptions, x-arima-status values and the shared error
envelope/response components.
"""
from __future__ import annotations

import re
import sys
from pathlib import Path
from typing import Any

import yaml

HTTP_METHODS = {"get", "put", "post", "delete", "options", "head", "patch", "trace"}
ALLOWED_STATUS = {"implemented", "contract-only"}
PATH_PARAMETER = re.compile(r"\{([^{}]+)\}")


def _resolve_pointer(document: dict[str, Any], pointer: str) -> Any:
    if pointer == "#":
        return document
    if not pointer.startswith("#/"):
        raise KeyError(f"non-local reference is not allowed: {pointer}")
    current: Any = document
    for raw_part in pointer[2:].split("/"):
        part = raw_part.replace("~1", "/").replace("~0", "~")
        if isinstance(current, dict) and part in current:
            current = current[part]
        elif isinstance(current, list) and part.isdigit() and int(part) < len(current):
            current = current[int(part)]
        else:
            raise KeyError(f"unresolvable reference: {pointer}")
    return current


def _walk_refs(value: Any):
    if isinstance(value, dict):
        for key, child in value.items():
            if key == "$ref" and isinstance(child, str):
                yield child
            else:
                yield from _walk_refs(child)
    elif isinstance(value, list):
        for child in value:
            yield from _walk_refs(child)


def _resolve_object(document: dict[str, Any], value: Any, errors: list[str], context: str) -> Any:
    if not isinstance(value, dict):
        errors.append(f"{context}: expected an object, found {type(value).__name__}")
        return {}
    reference = value.get("$ref")
    if reference is None:
        return value
    if not isinstance(reference, str):
        errors.append(f"{context}: $ref must be a string")
        return {}
    try:
        resolved = _resolve_pointer(document, reference)
    except KeyError as error:
        errors.append(f"{context}: {error.args[0]}")
        return {}
    if not isinstance(resolved, dict):
        errors.append(f"{context}: $ref {reference} must resolve to an object")
        return {}
    return resolved


def validate_spec(document: Any) -> list[str]:
    errors: list[str] = []
    if not isinstance(document, dict):
        return ["OpenAPI document root must be a mapping"]
    if document.get("openapi") != "3.1.0":
        errors.append("openapi must be exactly 3.1.0")
    info = document.get("info")
    if not isinstance(info, dict):
        errors.append("info must be a mapping")
    else:
        for field in ("title", "version"):
            if not isinstance(info.get(field), str) or not info[field].strip():
                errors.append(f"info.{field} must be a non-empty string")
    paths = document.get("paths")
    if not isinstance(paths, dict) or not paths:
        errors.append("paths must be a non-empty mapping")
        return errors

    seen_refs: set[str] = set()
    for reference in _walk_refs(document):
        if reference in seen_refs:
            continue
        seen_refs.add(reference)
        if not reference.startswith("#"):
            errors.append(f"external or non-local $ref is not allowed: {reference}")
            continue
        try:
            _resolve_pointer(document, reference)
        except KeyError as error:
            errors.append(str(error.args[0]))

    operation_ids: dict[str, str] = {}
    operation_count = 0
    for path, path_item in paths.items():
        if not isinstance(path, str) or not path.startswith("/"):
            errors.append(f"path key must start with '/': {path!r}")
            continue
        if not isinstance(path_item, dict):
            errors.append(f"path item {path} must be a mapping")
            continue
        path_item_parameters = path_item.get("parameters", [])
        if not isinstance(path_item_parameters, list):
            errors.append(f"{path}: path-level parameters must be a list")
            path_item_parameters = []
        for method, operation in path_item.items():
            if method in {"parameters", "summary", "description", "servers", "$ref"}:
                continue
            if method not in HTTP_METHODS:
                errors.append(f"{path}: unsupported path item field {method!r}")
                continue
            operation_count += 1
            context = f"{method.upper()} {path}"
            if not isinstance(operation, dict):
                errors.append(f"{context}: operation must be a mapping")
                continue
            operation_id = operation.get("operationId")
            if not isinstance(operation_id, str) or not operation_id.strip():
                errors.append(f"{context}: operationId must be a non-empty string")
            elif operation_id in operation_ids:
                errors.append(
                    f"{context}: duplicate operationId {operation_id!r} "
                    f"(already used by {operation_ids[operation_id]})"
                )
            else:
                operation_ids[operation_id] = context
            status = operation.get("x-arima-status")
            if status not in ALLOWED_STATUS:
                errors.append(
                    f"{context}: x-arima-status must be one of {sorted(ALLOWED_STATUS)}, got {status!r}"
                )
            if not isinstance(operation.get("summary"), str) or not operation["summary"].strip():
                errors.append(f"{context}: summary must be a non-empty string")

            parameters = operation.get("parameters", [])
            if not isinstance(parameters, list):
                errors.append(f"{context}: parameters must be a list")
                parameters = []
            declared_path_parameters: set[str] = set()
            for index, parameter in enumerate(path_item_parameters + parameters):
                resolved = _resolve_object(
                    document, parameter, errors, f"{context} parameter[{index}]"
                )
                if not resolved:
                    continue
                if resolved.get("in") == "path":
                    name = resolved.get("name")
                    if isinstance(name, str):
                        declared_path_parameters.add(name)
                    if resolved.get("required") is not True:
                        errors.append(f"{context}: path parameter {name!r} must set required: true")
            expected_path_parameters = set(PATH_PARAMETER.findall(path))
            missing = expected_path_parameters - declared_path_parameters
            extra = declared_path_parameters - expected_path_parameters
            for name in sorted(missing):
                errors.append(f"{context}: path parameter {name!r} is not declared")
            for name in sorted(extra):
                errors.append(f"{context}: declared path parameter {name!r} is not in the path")

            responses = operation.get("responses")
            if not isinstance(responses, dict) or not responses:
                errors.append(f"{context}: responses must be a non-empty mapping")
            else:
                for status_key, response in responses.items():
                    response_context = f"{context} response {status_key}"
                    if not isinstance(status_key, str) or not (
                        status_key.isdigit() or status_key == "default" or re.fullmatch(r"[1-5]XX", status_key)
                    ):
                        errors.append(f"{response_context}: invalid response status key")
                    resolved_response = _resolve_object(document, response, errors, response_context)
                    if not resolved_response:
                        continue
                    description = resolved_response.get("description")
                    if not isinstance(description, str) or not description.strip():
                        errors.append(f"{response_context}: description must be a non-empty string")
                    content = resolved_response.get("content")
                    if content is not None:
                        if not isinstance(content, dict):
                            errors.append(f"{response_context}: content must be a mapping")
                        else:
                            for media_type, media in content.items():
                                if not isinstance(media, dict):
                                    errors.append(
                                        f"{response_context}: media type {media_type} must be a mapping"
                                    )
                                    continue
                                schema = media.get("schema")
                                if schema is not None and not isinstance(schema, dict):
                                    errors.append(
                                        f"{response_context}: media schema must be a mapping"
                                    )
            request_body = operation.get("requestBody")
            if request_body is not None:
                resolved_body = _resolve_object(
                    document, request_body, errors, f"{context} requestBody"
                )
                if resolved_body and "content" in resolved_body and not isinstance(
                    resolved_body["content"], dict
                ):
                    errors.append(f"{context}: requestBody.content must be a mapping")

    components = document.get("components")
    if not isinstance(components, dict):
        errors.append("components must be a mapping")
        return errors
    schemas = components.get("schemas", {})
    error_schema = schemas.get("Error") if isinstance(schemas, dict) else None
    if not isinstance(error_schema, dict):
        errors.append("components.schemas.Error must be defined")
    else:
        properties = error_schema.get("properties")
        if not isinstance(properties, dict):
            errors.append("components.schemas.Error.properties must be defined")
        else:
            required_fields = {"type", "title", "status", "code", "detail", "trace_id"}
            missing_fields = required_fields - set(properties)
            if missing_fields:
                errors.append(
                    "components.schemas.Error is missing properties: "
                    + ", ".join(sorted(missing_fields))
                )
        required = error_schema.get("required")
        if not isinstance(required, list) or not {"type", "title", "status", "code"}.issubset(
            set(required)
        ):
            errors.append(
                "components.schemas.Error must require type, title, status and code"
            )
    responses = components.get("responses", {})
    for name in ("ErrorResponse", "Unauthorized", "Forbidden"):
        response = responses.get(name) if isinstance(responses, dict) else None
        if not isinstance(response, dict):
            errors.append(f"components.responses.{name} must be defined")
            continue
        schema_ref = (
            response.get("content", {})
            .get("application/json", {})
            .get("schema", {})
            .get("$ref")
        )
        if schema_ref != "#/components/schemas/Error":
            errors.append(
                f"components.responses.{name} must reference #/components/schemas/Error"
            )

    if operation_count == 0:
        errors.append("document must declare at least one HTTP operation")
    return errors


def load_spec(path: Path) -> Any:
    with path.open(encoding="utf-8") as handle:
        return yaml.safe_load(handle)


def main() -> int:
    root = Path(__file__).resolve().parents[2]
    spec_path = Path(sys.argv[1]) if len(sys.argv) > 1 else root / "api/openapi.yaml"
    try:
        document = load_spec(spec_path)
    except (OSError, yaml.YAMLError) as error:
        print(f"OpenAPI validation failed: {error}", file=sys.stderr)
        return 1
    errors = validate_spec(document)
    if errors:
        for error in errors:
            print(f"OpenAPI validation error: {error}", file=sys.stderr)
        return 1
    operation_count = sum(
        1
        for path_item in document["paths"].values()
        if isinstance(path_item, dict)
        for method in path_item
        if method in HTTP_METHODS
    )
    print(
        f"OpenAPI validation passed: OpenAPI 3.1.0, {len(document['paths'])} paths, "
        f"{operation_count} operations, refs/path parameters/statuses/error envelope verified."
    )
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
