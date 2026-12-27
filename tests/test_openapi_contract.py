from __future__ import annotations

import copy
import importlib.util
import re
import subprocess
from pathlib import Path

import yaml

ROOT = Path(__file__).resolve().parents[1]
VALIDATOR_PATH = ROOT / "scripts/qualification/validate-openapi.py"
COVERAGE_SCRIPT = ROOT / "scripts/qualification/check-openapi-coverage.sh"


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


def run_coverage_fixture(
    tmp_path: Path, openapi_paths: str, rust_source: str
) -> subprocess.CompletedProcess[str]:
    script = tmp_path / "scripts/qualification/check-openapi-coverage.sh"
    script.parent.mkdir(parents=True)
    script.write_text(COVERAGE_SCRIPT.read_text(encoding="utf-8"), encoding="utf-8")
    (tmp_path / "api").mkdir()
    (tmp_path / "api/openapi.yaml").write_text(
        f"openapi: 3.1.0\npaths:\n{openapi_paths}", encoding="utf-8"
    )
    routes = tmp_path / "rust-api/src"
    routes.mkdir(parents=True)
    (routes / "routes.rs").write_text(rust_source, encoding="utf-8")
    return subprocess.run(
        ["bash", str(script)],
        cwd=tmp_path,
        capture_output=True,
        text=True,
        check=False,
    )


def test_coverage_excludes_contract_only_operations(tmp_path: Path) -> None:
    result = run_coverage_fixture(
        tmp_path,
        "  /api/v1/accounts:\n"
        "    get:\n"
        "      operationId: listAccounts\n"
        "      x-arima-status: contract-only\n"
        "  /api/v1/widgets:\n"
        "    get:\n"
        "      operationId: listWidgets\n"
        "      x-arima-status: implemented\n",
        'Router::new().route("/widgets", get(list_widgets));\n',
    )
    assert result.returncode == 0, result.stderr
    assert "1 implemented OpenAPI operations" in result.stdout
    assert "contract-only excluded: 1" in result.stdout


def test_coverage_rejects_implemented_operation_without_route(tmp_path: Path) -> None:
    result = run_coverage_fixture(
        tmp_path,
        "  /api/v1/accounts:\n"
        "    get:\n"
        "      operationId: listAccounts\n"
        "      x-arima-status: implemented\n",
        'Router::new();\n',
    )
    assert result.returncode != 0
    assert "implemented OpenAPI operation has no registered Rust route: GET /api/v1/accounts" in (
        result.stderr
    )


def test_coverage_rejects_registered_contract_only_operation(tmp_path: Path) -> None:
    result = run_coverage_fixture(
        tmp_path,
        "  /api/v1/accounts:\n"
        "    get:\n"
        "      operationId: listAccounts\n"
        "      x-arima-status: contract-only\n",
        'Router::new().route("/accounts", get(list_accounts));\n',
    )
    assert result.returncode != 0
    assert "contract-only OpenAPI operation is registered in Rust: GET /api/v1/accounts" in (
        result.stderr
    )


def test_coverage_rejects_missing_operation_status(tmp_path: Path) -> None:
    result = run_coverage_fixture(
        tmp_path,
        "  /api/v1/widgets:\n"
        "    get:\n"
        "      operationId: listWidgets\n",
        'Router::new().route("/widgets", get(list_widgets));\n',
    )
    assert result.returncode != 0
    assert "missing or unsupported x-arima-status" in result.stderr
