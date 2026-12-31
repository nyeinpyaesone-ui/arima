from __future__ import annotations

import subprocess
import sys
from pathlib import Path

import yaml

ROOT = Path(__file__).resolve().parents[1]
SCRIPT = ROOT / "scripts/operations/staging-deploy-preflight.py"
VALID_DIGEST = "sha256:" + ("a" * 64)
ZERO_DIGEST = "sha256:" + ("0" * 64)


def _api_deployment(digest: str = VALID_DIGEST) -> dict:
    return {
        "apiVersion": "apps/v1",
        "kind": "Deployment",
        "metadata": {"name": "arima-api", "namespace": "arima-staging"},
        "spec": {
            "template": {
                "spec": {
                    "automountServiceAccountToken": False,
                    "securityContext": {
                        "runAsNonRoot": True,
                        "runAsUser": 10001,
                        "runAsGroup": 10001,
                        "seccompProfile": {"type": "RuntimeDefault"},
                    },
                    "containers": [
                        {
                            "name": "api",
                            "image": f"ghcr.io/example/arima-rust-api@{digest}",
                            "securityContext": {
                                "allowPrivilegeEscalation": False,
                                "readOnlyRootFilesystem": True,
                                "capabilities": {"drop": ["ALL"]},
                            },
                            "resources": {
                                "requests": {"cpu": "100m", "memory": "128Mi"},
                                "limits": {"cpu": "1", "memory": "512Mi"},
                            },
                            "startupProbe": {
                                "httpGet": {"path": "/health/startup", "port": "http"}
                            },
                            "livenessProbe": {
                                "httpGet": {"path": "/health/live", "port": "http"}
                            },
                            "readinessProbe": {
                                "httpGet": {"path": "/health/ready", "port": "http"}
                            },
                        }
                    ],
                }
            }
        },
    }


def _worker_deployment(digest: str = VALID_DIGEST) -> dict:
    return {
        "apiVersion": "apps/v1",
        "kind": "Deployment",
        "metadata": {"name": "arima-outbox-worker", "namespace": "arima-staging"},
        "spec": {
            "template": {
                "spec": {
                    "automountServiceAccountToken": False,
                    "securityContext": {
                        "runAsNonRoot": True,
                        "runAsUser": 10001,
                        "runAsGroup": 10001,
                        "seccompProfile": {"type": "RuntimeDefault"},
                    },
                    "containers": [
                        {
                            "name": "worker",
                            "image": f"ghcr.io/example/arima-outbox-worker@{digest}",
                            "securityContext": {
                                "allowPrivilegeEscalation": False,
                                "readOnlyRootFilesystem": True,
                                "capabilities": {"drop": ["ALL"]},
                            },
                            "resources": {
                                "requests": {"cpu": "50m", "memory": "96Mi"},
                                "limits": {"cpu": "500m", "memory": "256Mi"},
                            },
                            "startupProbe": {
                                "httpGet": {"path": "/health/live", "port": "health"}
                            },
                            "livenessProbe": {
                                "httpGet": {"path": "/health/live", "port": "health"}
                            },
                            "readinessProbe": {
                                "httpGet": {"path": "/health/ready", "port": "health"}
                            },
                        }
                    ],
                }
            }
        },
    }


def _backup_cronjob(image: str = "postgres@" + VALID_DIGEST) -> dict:
    return {
        "apiVersion": "batch/v1",
        "kind": "CronJob",
        "metadata": {"name": "arima-db-backup", "namespace": "arima-staging"},
        "spec": {
            "schedule": "0 2 * * *",
            "concurrencyPolicy": "Forbid",
            "suspend": False,
            "jobTemplate": {
                "spec": {
                    "template": {
                        "spec": {
                            "restartPolicy": "OnFailure",
                            "automountServiceAccountToken": False,
                            "securityContext": {
                                "runAsNonRoot": True,
                                "runAsUser": 10001,
                                "runAsGroup": 10001,
                                "seccompProfile": {"type": "RuntimeDefault"},
                            },
                            "containers": [
                                {
                                    "name": "backup",
                                    "image": image,
                                    "env": [
                                        {
                                            "name": "BACKUP_DESTINATION",
                                            "value": "/backup",
                                        },
                                        {
                                            "name": "BACKUP_RETENTION_DAYS",
                                            "value": "35",
                                        },
                                    ],
                                    "command": ["/bin/sh", "-c"],
                                    "args": [
                                        'pg_dump --dbname="$RUST_DATABASE_URL" | gzip > "$BACKUP_DESTINATION/arima.sql.gz"'
                                    ],
                                    "securityContext": {
                                        "allowPrivilegeEscalation": False,
                                        "readOnlyRootFilesystem": True,
                                        "capabilities": {"drop": ["ALL"]},
                                    },
                                    "resources": {
                                        "requests": {"cpu": "50m", "memory": "96Mi"},
                                        "limits": {"cpu": "500m", "memory": "256Mi"},
                                    },
                                    "volumeMounts": [
                                        {
                                            "name": "backup-volume",
                                            "mountPath": "/backup",
                                        }
                                    ],
                                }
                            ],
                            "volumes": [
                                {
                                    "name": "backup-volume",
                                    "persistentVolumeClaim": {
                                        "claimName": "arima-db-backup"
                                    },
                                }
                            ],
                        }
                    }
                }
            },
        },
    }


def _backup_pvc() -> dict:
    return {
        "apiVersion": "v1",
        "kind": "PersistentVolumeClaim",
        "metadata": {"name": "arima-db-backup", "namespace": "arima-staging"},
        "spec": {
            "accessModes": ["ReadWriteOnce"],
            "volumeMode": "Filesystem",
            "resources": {"requests": {"storage": "20Gi"}},
        },
    }


def _monitoring_configmap() -> dict:
    return {
        "apiVersion": "v1",
        "kind": "ConfigMap",
        "metadata": {"name": "arima-monitoring", "namespace": "arima-staging"},
        "data": {
            "alerts.yml": yaml.safe_dump(
                {
                    "groups": [
                        {
                            "name": "arima-staging",
                            "rules": [
                                {
                                    "alert": alert,
                                    "expr": "up == 0",
                                    "for": "5m",
                                }
                                for alert in (
                                    "ArimaApiDown",
                                    "ArimaDatabaseNotReady",
                                    "ArimaServerErrorResponses",
                                )
                            ],
                        }
                    ]
                },
                sort_keys=False,
            ),
            "scrape.yml": yaml.safe_dump(
                {
                    "scrape_configs": [
                        {
                            "job_name": "arima-api",
                            "metrics_path": "/metrics",
                            "static_configs": [{"targets": ["arima-api:80"]}],
                        }
                    ]
                },
                sort_keys=False,
            ),
        },
    }


def _dns_exception_policy() -> dict:
    return {
        "apiVersion": "networking.k8s.io/v1",
        "kind": "NetworkPolicy",
        "metadata": {"name": "arima-allow-dns-egress", "namespace": "arima-staging"},
        "spec": {
            "podSelector": {
                "matchLabels": {"app.kubernetes.io/part-of": "arima"}
            },
            "policyTypes": ["Egress"],
            "egress": [
                {
                    "to": [
                        {
                            "namespaceSelector": {
                                "matchLabels": {
                                    "kubernetes.io/metadata.name": "kube-system"
                                }
                            },
                            "podSelector": {
                                "matchLabels": {"k8s-app": "kube-dns"}
                            },
                        }
                    ],
                    "ports": [
                        {"protocol": "UDP", "port": 53},
                        {"protocol": "TCP", "port": 53},
                    ],
                }
            ],
        },
    }


def _monitoring_exception_policy() -> dict:
    return {
        "apiVersion": "networking.k8s.io/v1",
        "kind": "NetworkPolicy",
        "metadata": {
            "name": "arima-allow-monitoring-ingress",
            "namespace": "arima-staging",
        },
        "spec": {
            "podSelector": {
                "matchLabels": {"app.kubernetes.io/name": "arima-api"}
            },
            "policyTypes": ["Ingress"],
            "ingress": [
                {
                    "from": [
                        {
                            "namespaceSelector": {
                                "matchLabels": {
                                    "kubernetes.io/metadata.name": "monitoring"
                                }
                            },
                            "podSelector": {
                                "matchLabels": {
                                    "app.kubernetes.io/name": "prometheus"
                                }
                            },
                        }
                    ],
                    "ports": [{"protocol": "TCP", "port": 10000}],
                }
            ],
        },
    }


def _default_deny() -> dict:
    return {
        "apiVersion": "networking.k8s.io/v1",
        "kind": "NetworkPolicy",
        "metadata": {"name": "default-deny", "namespace": "arima-staging"},
        "spec": {
            "podSelector": {},
            "policyTypes": ["Ingress", "Egress"],
        },
    }


def _valid_documents() -> list[dict]:
    return [
        {
            "apiVersion": "v1",
            "kind": "Namespace",
            "metadata": {
                "name": "arima-staging",
                "labels": {
                    "pod-security.kubernetes.io/enforce": "restricted",
                    "pod-security.kubernetes.io/audit": "restricted",
                    "pod-security.kubernetes.io/warn": "restricted",
                },
            },
        },
        _api_deployment(),
        _worker_deployment(),
        _backup_cronjob(),
        _backup_pvc(),
        _monitoring_configmap(),
        _dns_exception_policy(),
        _monitoring_exception_policy(),
        _default_deny(),
    ]


def _write_manifest(tmp_path: Path, documents: list[dict]) -> Path:
    path = tmp_path / "rendered.yaml"
    path.write_text(yaml.safe_dump_all(documents, sort_keys=False), encoding="utf-8")
    return path


def _run_preflight(path: Path) -> subprocess.CompletedProcess[str]:
    return subprocess.run(
        [sys.executable, str(SCRIPT), str(path)],
        check=False,
        capture_output=True,
        text=True,
    )


def _run_preflight_policies_only(path: Path) -> subprocess.CompletedProcess[str]:
    return subprocess.run(
        [sys.executable, str(SCRIPT), "--network-policies-only", str(path)],
        check=False,
        capture_output=True,
        text=True,
    )


def test_valid_rendered_staging_manifest_passes(tmp_path: Path) -> None:
    result = _run_preflight(_write_manifest(tmp_path, _valid_documents()))
    assert result.returncode == 0, result.stderr
    assert "PASS: staging deploy preflight satisfied" in result.stdout


def test_zero_digest_placeholder_is_rejected(tmp_path: Path) -> None:
    documents = _valid_documents()
    documents[1] = _api_deployment(ZERO_DIGEST)
    result = _run_preflight(_write_manifest(tmp_path, documents))
    assert result.returncode == 1
    assert "zero digest placeholder is not deployable" in result.stderr


def test_mutable_tag_and_missing_digest_are_rejected(tmp_path: Path) -> None:
    documents = _valid_documents()
    documents[1]["spec"]["template"]["spec"]["containers"][0]["image"] = (
        "ghcr.io/example/arima-rust-api:staging"
    )
    result = _run_preflight(_write_manifest(tmp_path, documents))
    assert result.returncode == 1
    assert "immutable @sha256 digest reference" in result.stderr


def test_missing_default_deny_network_policy_is_rejected(tmp_path: Path) -> None:
    documents = _valid_documents()[:-1]
    result = _run_preflight(_write_manifest(tmp_path, documents))
    assert result.returncode == 1
    assert "default-deny policy" in result.stderr


def test_broad_egress_cidr_is_rejected(tmp_path: Path) -> None:
    documents = _valid_documents()
    documents.append(
        {
            "apiVersion": "networking.k8s.io/v1",
            "kind": "NetworkPolicy",
            "metadata": {"name": "broad-egress", "namespace": "arima-staging"},
            "spec": {
                "podSelector": {"matchLabels": {"app.kubernetes.io/name": "arima-api"}},
                "policyTypes": ["Egress"],
                "egress": [
                    {
                        "to": [{"ipBlock": {"cidr": "0.0.0.0/0"}}],
                    }
                ],
            },
        }
    )
    result = _run_preflight(_write_manifest(tmp_path, documents))
    assert result.returncode == 1
    assert "must not allow broad CIDR 0.0.0.0/0" in result.stderr


def test_missing_probe_and_writable_rootfs_are_rejected(tmp_path: Path) -> None:
    documents = _valid_documents()
    container = documents[2]["spec"]["template"]["spec"]["containers"][0]
    container["readinessProbe"]["httpGet"]["path"] = "/health/live"
    container["securityContext"]["readOnlyRootFilesystem"] = False
    result = _run_preflight(_write_manifest(tmp_path, documents))
    assert result.returncode == 1
    assert "readinessProbe must target HTTP GET /health/ready" in result.stderr
    assert "readOnlyRootFilesystem must be true" in result.stderr


def test_checked_in_template_keeps_zero_digests() -> None:
    kustomization = yaml.safe_load(
        (ROOT / "k8s/staging/kustomization.yaml").read_text(encoding="utf-8")
    )
    assert kustomization["images"]
    assert all(image["digest"] == ZERO_DIGEST for image in kustomization["images"])


def test_checked_in_template_has_default_deny_network_policy() -> None:
    found = False
    for name in (
        "namespace.yaml",
        "network-policy.yaml",
        "api.yaml",
        "outbox-worker.yaml",
        "worker-config.yaml",
        "backup-cronjob.yaml",
    ):
        docs = yaml.safe_load_all(
            (ROOT / "k8s/staging" / name).read_text(encoding="utf-8")
        )
        for doc in docs:
            if (
                doc
                and doc.get("kind") == "NetworkPolicy"
                and doc.get("metadata", {}).get("name") == "default-deny-all"
            ):
                spec = doc.get("spec", {})
                assert spec.get("podSelector") == {}
                assert set(spec.get("policyTypes", [])) >= {"Ingress", "Egress"}
                assert not spec.get("ingress")
                assert not spec.get("egress")
                found = True
    assert found, "default-deny NetworkPolicy not found in k8s/staging/"


def test_checked_in_template_has_digest_pinned_backup_cronjob() -> None:
    kustomization = yaml.safe_load(
        (ROOT / "k8s/staging/kustomization.yaml").read_text(encoding="utf-8")
    )
    assert "backup-cronjob.yaml" in kustomization["resources"]
    assert "network-policy.yaml" in kustomization["resources"]
    cronjob = yaml.safe_load(
        (ROOT / "k8s/staging/backup-cronjob.yaml").read_text(encoding="utf-8")
    )
    assert cronjob["kind"] == "CronJob"
    assert cronjob["metadata"]["namespace"] == "arima-staging"
    container = cronjob["spec"]["jobTemplate"]["spec"]["template"]["spec"][
        "containers"
    ][0]
    assert "@sha256:" in container["image"]
    assert not container["image"].endswith(ZERO_DIGEST)


def test_missing_backup_cronjob_is_rejected(tmp_path: Path) -> None:
    documents = [
        document for document in _valid_documents() if document["kind"] != "CronJob"
    ]
    result = _run_preflight(_write_manifest(tmp_path, documents))
    assert result.returncode == 1
    assert "CronJob/arima-db-backup is missing" in result.stderr


def test_backup_cronjob_namespace_and_security_are_rejected(tmp_path: Path) -> None:
    documents = _valid_documents()
    cronjob = next(doc for doc in documents if doc["kind"] == "CronJob")
    cronjob["metadata"]["namespace"] = "default"
    pod_spec = cronjob["spec"]["jobTemplate"]["spec"]["template"]["spec"]
    pod_spec["securityContext"]["runAsUser"] = 0
    container = pod_spec["containers"][0]
    container["image"] = f"postgres@{ZERO_DIGEST}"
    container["securityContext"]["readOnlyRootFilesystem"] = False
    result = _run_preflight(_write_manifest(tmp_path, documents))
    assert result.returncode == 1
    assert "namespace must be arima-staging" in result.stderr
    assert "runAsUser must be 10001" in result.stderr
    assert "zero digest placeholder is not deployable" in result.stderr
    assert "readOnlyRootFilesystem must be true" in result.stderr


def test_network_policies_only_accepts_typed_list_default_deny(tmp_path: Path) -> None:
    manifest = _write_manifest(
        tmp_path,
        [{"apiVersion": "v1", "kind": "NetworkPolicyList", "items": [_default_deny()]}],
    )
    result = _run_preflight_policies_only(manifest)
    assert result.returncode == 0, result.stderr
    assert "PASS" in result.stdout


def test_network_policies_only_accepts_generic_list_default_deny(tmp_path: Path) -> None:
    manifest = _write_manifest(
        tmp_path,
        [{"apiVersion": "v1", "kind": "List", "items": [_default_deny()]}],
    )
    result = _run_preflight_policies_only(manifest)
    assert result.returncode == 0, result.stderr


def test_network_policies_only_accepts_bare_default_deny(tmp_path: Path) -> None:
    manifest = _write_manifest(tmp_path, [_default_deny()])
    result = _run_preflight_policies_only(manifest)
    assert result.returncode == 0, result.stderr


def test_network_policies_only_rejects_missing_default_deny(tmp_path: Path) -> None:
    narrow = {
        "apiVersion": "networking.k8s.io/v1",
        "kind": "NetworkPolicy",
        "metadata": {"name": "narrow-only", "namespace": "arima-staging"},
        "spec": {
            "podSelector": {"matchLabels": {"app.kubernetes.io/name": "arima-api"}},
            "policyTypes": ["Egress"],
        },
    }
    manifest = _write_manifest(tmp_path, [narrow])
    result = _run_preflight_policies_only(manifest)
    assert result.returncode == 1
    assert "default-deny policy" in result.stderr


def test_network_policies_only_rejects_broad_cidr(tmp_path: Path) -> None:
    broad = {
        "apiVersion": "networking.k8s.io/v1",
        "kind": "NetworkPolicy",
        "metadata": {"name": "broad-egress", "namespace": "arima-staging"},
        "spec": {
            "podSelector": {},
            "policyTypes": ["Egress"],
            "egress": [{"to": [{"ipBlock": {"cidr": "0.0.0.0/0"}}]}],
        },
    }
    manifest = _write_manifest(tmp_path, [_default_deny(), broad])
    result = _run_preflight_policies_only(manifest)
    assert result.returncode == 1
    assert "must not allow broad CIDR 0.0.0.0/0" in result.stderr


def test_network_policies_only_rejects_empty_manifest(tmp_path: Path) -> None:
    manifest = _write_manifest(tmp_path, [])
    result = _run_preflight_policies_only(manifest)
    assert result.returncode == 1
    assert "default-deny policy" in result.stderr


def _exception_policy(name: str, **spec: object) -> dict:
    return {
        "apiVersion": "networking.k8s.io/v1",
        "kind": "NetworkPolicy",
        "metadata": {"name": name, "namespace": "arima-staging"},
        "spec": {
            "podSelector": {"matchLabels": {"app.kubernetes.io/name": "arima-api"}},
            "policyTypes": ["Egress"],
            **spec,
        },
    }


def test_network_policies_only_accepts_narrow_peer_rule(tmp_path: Path) -> None:
    narrow = _exception_policy(
        "narrow-egress",
        egress=[
            {
                "to": [
                    {
                        "podSelector": {
                            "matchLabels": {"app.kubernetes.io/name": "arima-db"}
                        }
                    },
                    {"ipBlock": {"cidr": "10.20.0.0/24"}},
                ],
                "ports": [{"protocol": "TCP", "port": 5432}],
            }
        ],
    )
    manifest = _write_manifest(tmp_path, [_default_deny(), narrow])
    result = _run_preflight_policies_only(manifest)
    assert result.returncode == 0, result.stderr


def test_network_policies_only_rejects_empty_rule(tmp_path: Path) -> None:
    for policy in (
        _exception_policy("empty-egress-rule", egress=[{}]),
        _exception_policy("empty-ingress-rule", policyTypes=["Ingress"], ingress=[{}]),
    ):
        manifest = _write_manifest(tmp_path, [_default_deny(), policy])
        result = _run_preflight_policies_only(manifest)
        assert result.returncode == 1
        assert "empty rule" in result.stderr


def test_network_policies_only_rejects_missing_or_empty_peer_list(
    tmp_path: Path,
) -> None:
    for policy in (
        _exception_policy("egress-no-to", egress=[{"ports": [{"port": 443}]}]),
        _exception_policy("egress-empty-to", egress=[{"to": []}]),
        _exception_policy(
            "ingress-empty-from",
            policyTypes=["Ingress"],
            ingress=[{"from": []}],
        ),
    ):
        manifest = _write_manifest(tmp_path, [_default_deny(), policy])
        result = _run_preflight_policies_only(manifest)
        assert result.returncode == 1
        assert "non-empty 'to' peer list" in result.stderr or (
            "non-empty 'from' peer list" in result.stderr
        )


def test_network_policies_only_rejects_wildcard_peers(tmp_path: Path) -> None:
    wildcard_peers = (
        {},
        {"podSelector": {}},
        {"podSelector": {"matchLabels": {}}},
        {"podSelector": {"matchExpressions": []}},
        {"namespaceSelector": {}},
        {"namespaceSelector": {"matchLabels": {}}},
        {"namespaceSelector": {"matchExpressions": []}},
    )
    for index, peer in enumerate(wildcard_peers):
        policy = _exception_policy(f"wildcard-peer-{index}", egress=[{"to": [peer]}])
        manifest = _write_manifest(tmp_path, [_default_deny(), policy])
        result = _run_preflight_policies_only(manifest)
        assert result.returncode == 1, f"wildcard peer {peer!r} was accepted"
        assert "must use a narrow" in result.stderr


def test_checked_in_template_wires_backup_pvc_monitoring_and_narrow_policies() -> None:
    kustomization = yaml.safe_load(
        (ROOT / "k8s/staging/kustomization.yaml").read_text(encoding="utf-8")
    )
    for resource in (
        "backup-pvc.yaml",
        "monitoring.yaml",
        "network-policy.yaml",
        "backup-cronjob.yaml",
    ):
        assert resource in kustomization["resources"]
    cronjob = yaml.safe_load(
        (ROOT / "k8s/staging/backup-cronjob.yaml").read_text(encoding="utf-8")
    )
    pod_spec = cronjob["spec"]["jobTemplate"]["spec"]["template"]["spec"]
    container = pod_spec["containers"][0]
    env = {item["name"]: item.get("value") for item in container["env"]}
    assert env["BACKUP_DESTINATION"] == "/backup"
    assert any(
        mount.get("mountPath") == "/backup" for mount in container["volumeMounts"]
    )
    volume = next(
        item
        for item in pod_spec["volumes"]
        if item["name"] == container["volumeMounts"][0]["name"]
    )
    assert volume["persistentVolumeClaim"]["claimName"] == "arima-db-backup"
    policies = list(
        yaml.safe_load_all(
            (ROOT / "k8s/staging/network-policy.yaml").read_text(encoding="utf-8")
        )
    )
    policy_names = {policy["metadata"]["name"] for policy in policies if policy}
    assert {
        "default-deny-all",
        "arima-allow-dns-egress",
        "arima-allow-monitoring-ingress",
    }.issubset(policy_names)


def test_backup_destination_must_be_non_empty_pvc_mount(tmp_path: Path) -> None:
    documents = _valid_documents()
    cronjob = next(doc for doc in documents if doc["kind"] == "CronJob")
    pod_spec = cronjob["spec"]["jobTemplate"]["spec"]["template"]["spec"]
    container = pod_spec["containers"][0]
    for item in container["env"]:
        if item["name"] == "BACKUP_DESTINATION":
            item["value"] = ""
    result = _run_preflight(_write_manifest(tmp_path, documents))
    assert result.returncode == 1
    assert "BACKUP_DESTINATION must be an absolute non-root PVC mount path" in result.stderr


def test_backup_destination_rejects_ephemeral_volume(tmp_path: Path) -> None:
    documents = _valid_documents()
    cronjob = next(doc for doc in documents if doc["kind"] == "CronJob")
    pod_spec = cronjob["spec"]["jobTemplate"]["spec"]["template"]["spec"]
    pod_spec["volumes"] = [{"name": "backup-volume", "emptyDir": {}}]
    result = _run_preflight(_write_manifest(tmp_path, documents))
    assert result.returncode == 1
    assert "PersistentVolumeClaim/arima-db-backup" in result.stderr
    assert "ephemeral or hostPath volume" in result.stderr


def test_missing_backup_pvc_is_rejected(tmp_path: Path) -> None:
    documents = [
        doc for doc in _valid_documents() if doc["kind"] != "PersistentVolumeClaim"
    ]
    result = _run_preflight(_write_manifest(tmp_path, documents))
    assert result.returncode == 1
    assert "PersistentVolumeClaim/arima-db-backup is missing" in result.stderr


def test_monitoring_alert_rules_are_required(tmp_path: Path) -> None:
    documents = _valid_documents()
    configmap = next(
        doc
        for doc in documents
        if doc["kind"] == "ConfigMap" and doc["metadata"]["name"] == "arima-monitoring"
    )
    configmap["data"]["alerts.yml"] = "groups: []\n"
    result = _run_preflight(_write_manifest(tmp_path, documents))
    assert result.returncode == 1
    assert "missing required alert rules" in result.stderr


def test_required_narrow_network_policy_exceptions_are_enforced(tmp_path: Path) -> None:
    documents = [
        doc
        for doc in _valid_documents()
        if doc.get("metadata", {}).get("name") != "arima-allow-monitoring-ingress"
    ]
    result = _run_preflight(_write_manifest(tmp_path, documents))
    assert result.returncode == 1
    assert "NetworkPolicy/arima-allow-monitoring-ingress is missing" in result.stderr

    documents = _valid_documents()
    policy = next(
        doc
        for doc in documents
        if doc.get("metadata", {}).get("name") == "arima-allow-monitoring-ingress"
    )
    policy["spec"]["ingress"][0]["from"][0]["namespaceSelector"]["matchLabels"][
        "kubernetes.io/metadata.name"
    ] = "default"
    result = _run_preflight(_write_manifest(tmp_path, documents))
    assert result.returncode == 1
    assert "monitoring/prometheus TCP 10000 only" in result.stderr
