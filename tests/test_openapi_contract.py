from __future__ import annotations

import copy
import importlib.util
import re
from pathlib import Path

import yaml

ROOT = Path(__file__).resolve().parents[1]
VALIDATOR_PATH = ROOT / "scripts/qualification/validate-openapi.py"


def load_validator():
    spec = importlib.util.spec_from_file_location("validate_openapi", VALIDATOR_PATH)
    assert spec is not None and spec.loader is not None
    module = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(module)
    return module


def test_repository_openapi_contract_is_valid() -> None:
    validator = load_validator()
    document = yaml.safe_load((ROOT / "api/openapi.yaml").read_text(encoding="utf-8"))
    assert validator.validate_spec(document) == []
    for path in ("/health/live", "/health/startup", "/health/ready", "/metrics"):
        assert path in document["paths"]
    health = document["components"]["schemas"]["Health"]
    assert {"status", "version", "revision"} <= set(health["required"])
    assert "not_ready" in health["properties"]["status"]["enum"]
    cargo_version = re.search(
        r'^version\s*=\s*"([^"]+)"',
        (ROOT / "rust-api/Cargo.toml").read_text(encoding="utf-8"),
        re.MULTILINE,
    )
    assert cargo_version is not None
    assert document["info"]["version"] == cargo_version.group(1)


def test_validator_rejects_duplicate_operation_ids_and_bad_status() -> None:
    validator = load_validator()
    document = yaml.safe_load((ROOT / "api/openapi.yaml").read_text(encoding="utf-8"))
    broken = copy.deepcopy(document)
    first = next(iter(broken["paths"].values()))
    operation_id = first["get"]["operationId"]
    broken["paths"]["/api/v1/extra"] = {
        "get": {
            "operationId": operation_id,
            "summary": "Duplicate",
            "x-arima-status": "unknown",
            "responses": {"200": {"description": "ok"}},
        }
    }
    errors = validator.validate_spec(broken)
    assert any("duplicate operationId" in error for error in errors)
    assert any("x-arima-status" in error for error in errors)


def test_validator_rejects_missing_path_parameters_and_broken_refs() -> None:
    validator = load_validator()
    document = yaml.safe_load((ROOT / "api/openapi.yaml").read_text(encoding="utf-8"))
    broken = copy.deepcopy(document)
    broken["paths"]["/api/v1/items/{item_id}"] = {
        "get": {
            "operationId": "getMissingPathParam",
            "summary": "Missing path param",
            "x-arima-status": "implemented",
            "responses": {
                "200": {"description": "ok"},
                "500": {"$ref": "#/components/responses/DoesNotExist"},
            },
        }
    }
    errors = validator.validate_spec(broken)
    assert any("item_id" in error and "not declared" in error for error in errors)
    assert any("unresolvable reference" in error for error in errors)


def test_validator_rejects_incomplete_error_envelope() -> None:
    validator = load_validator()
    document = yaml.safe_load((ROOT / "api/openapi.yaml").read_text(encoding="utf-8"))
    broken = copy.deepcopy(document)
    del broken["components"]["schemas"]["Error"]["properties"]["trace_id"]
    errors = validator.validate_spec(broken)
    assert any("trace_id" in error for error in errors)
