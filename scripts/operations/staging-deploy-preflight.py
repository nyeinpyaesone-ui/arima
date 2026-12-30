#!/usr/bin/env python3
"""Reject non-deployable or unsafe rendered Kubernetes staging manifests.

The checked-in Kustomize template intentionally contains zero-digest image
placeholders. An operator must render the template with real immutable GHCR
digests and approved narrow NetworkPolicy exceptions. The default-deny
NetworkPolicy manifest is checked in; this preflight enforces it along with
CronJob workload hardening and rejects empty, wildcard or broad exception
rules before deployment.
"""
from __future__ import annotations

import re
import sys
from pathlib import Path
from typing import Any

import yaml

NAMESPACE = "arima-staging"
WORKLOAD_KINDS = {"Deployment", "StatefulSet", "DaemonSet"}
NAMESPACED_KINDS = WORKLOAD_KINDS | {
    "ConfigMap",
    "Secret",
    "Service",
    "PodDisruptionBudget",
    "NetworkPolicy",
    "Ingress",
    "CronJob",
    "PersistentVolumeClaim",
}
ZERO_DIGEST = "sha256:" + ("0" * 64)
DIGEST_RE = re.compile(r"^sha256:[0-9a-f]{64}$")
REPO_DIGEST_RE = re.compile(r"^[A-Za-z0-9._/-]+@sha256:[0-9a-f]{64}$")
BROAD_CIDRS = {"0.0.0.0/0", "::/0"}
STORAGE_QUANTITY_RE = re.compile(r"^[1-9][0-9]*(Mi|Gi|Ti)$")

EXPECTED_CRONJOBS = ("arima-db-backup",)
EXPECTED_BACKUP_PVC = "arima-db-backup"
EXPECTED_BACKUP_DESTINATION = "/backup"
EXPECTED_MONITORING_CONFIGMAP = "arima-monitoring"
REQUIRED_MONITORING_ALERTS = {
    "ArimaApiDown",
    "ArimaDatabaseNotReady",
    "ArimaServerErrorResponses",
}
REQUIRED_EXCEPTION_POLICIES = (
    "arima-allow-dns-egress",
    "arima-allow-monitoring-ingress",
)

EXPECTED_DEPLOYMENTS = {
    "arima-api": {
        "probes": {
            "startupProbe": "/health/startup",
            "livenessProbe": "/health/live",
            "readinessProbe": "/health/ready",
        },
    },
    "arima-outbox-worker": {
        "probes": {
            "startupProbe": "/health/live",
            "livenessProbe": "/health/live",
            "readinessProbe": "/health/ready",
        },
    },
}


def _as_dict(value: Any) -> dict[str, Any]:
    return value if isinstance(value, dict) else {}


def _as_list(value: Any) -> list[Any]:
    return value if isinstance(value, list) else []


def _metadata(document: dict[str, Any]) -> dict[str, Any]:
    return _as_dict(document.get("metadata"))


def _validate_image(image: Any, context: str, errors: list[str]) -> None:
    if not isinstance(image, str) or not image.strip():
        errors.append(f"{context}: image reference is required")
        return
    if image.lower().endswith(":" + "latest"):
        errors.append(f"{context}: mutable image tag is not allowed: {image}")
        return
    if "@sha256:" not in image:
        errors.append(
            f"{context}: image must use an immutable @sha256 digest reference, got {image}"
        )
        return
    repository, digest = image.rsplit("@", 1)
    if not DIGEST_RE.fullmatch(digest):
        errors.append(f"{context}: image digest has invalid format: {digest}")
        return
    if digest == ZERO_DIGEST:
        errors.append(f"{context}: zero digest placeholder is not deployable: {image}")
        return
    if not REPO_DIGEST_RE.fullmatch(image) or not repository:
        errors.append(f"{context}: image digest reference is malformed: {image}")
        return
    last_segment = repository.rsplit("/", 1)[-1]
    if ":" in last_segment:
        errors.append(f"{context}: mutable tag is not allowed alongside digest: {image}")


def _validate_pod_spec(
    pod_spec: dict[str, Any],
    context: str,
    expected_probes: dict[str, str],
    errors: list[str],
) -> None:
    if not pod_spec:
        errors.append(f"{context}: pod template spec is missing")
        return
    if pod_spec.get("automountServiceAccountToken") is not False:
        errors.append(f"{context}: automountServiceAccountToken must be false")
    for flag in ("hostNetwork", "hostPID", "hostIPC"):
        if pod_spec.get(flag) is True:
            errors.append(f"{context}: {flag} must not be enabled")
    for volume in _as_list(pod_spec.get("volumes")):
        volume = _as_dict(volume)
        if "hostPath" in volume:
            errors.append(
                f"{context}: hostPath volumes are not allowed "
                f"(volume {volume.get('name', '<unnamed>')!r})"
            )

    pod_security = _as_dict(pod_spec.get("securityContext"))
    if pod_security.get("runAsNonRoot") is not True:
        errors.append(f"{context}: pod securityContext.runAsNonRoot must be true")
    if pod_security.get("runAsUser") != 10001:
        errors.append(f"{context}: pod securityContext.runAsUser must be 10001")
    if pod_security.get("runAsGroup") != 10001:
        errors.append(f"{context}: pod securityContext.runAsGroup must be 10001")
    seccomp = _as_dict(pod_security.get("seccompProfile"))
    if seccomp.get("type") != "RuntimeDefault":
        errors.append(f"{context}: pod seccompProfile.type must be RuntimeDefault")

    containers = _as_list(pod_spec.get("containers"))
    if not containers:
        errors.append(f"{context}: at least one container is required")
        return
    for index, container in enumerate(containers):
        container = _as_dict(container)
        container_name = container.get("name") or f"container[{index}]"
        container_context = f"{context}/{container_name}"
        _validate_image(container.get("image"), container_context, errors)
        security = _as_dict(container.get("securityContext"))
        if security.get("allowPrivilegeEscalation") is not False:
            errors.append(f"{container_context}: allowPrivilegeEscalation must be false")
        if security.get("readOnlyRootFilesystem") is not True:
            errors.append(f"{container_context}: readOnlyRootFilesystem must be true")
        if security.get("privileged") is True:
            errors.append(f"{container_context}: privileged containers are not allowed")
        capabilities = _as_dict(security.get("capabilities"))
        drops = [str(item).upper() for item in _as_list(capabilities.get("drop"))]
        if "ALL" not in drops:
            errors.append(f"{container_context}: capabilities.drop must include ALL")
        resources = _as_dict(container.get("resources"))
        if not _as_dict(resources.get("requests")) or not _as_dict(resources.get("limits")):
            errors.append(f"{container_context}: resource requests and limits are required")

    for probe_name, expected_path in expected_probes.items():
        probe = _as_dict(_as_dict(containers[0]).get(probe_name))
        http_get = _as_dict(probe.get("httpGet"))
        if http_get.get("path") != expected_path:
            errors.append(
                f"{context}: {probe_name} must target HTTP GET {expected_path}"
            )


def _validate_pod_security(
    deployment: dict[str, Any],
    name: str,
    expected_probes: dict[str, str],
    errors: list[str],
) -> None:
    spec = _as_dict(deployment.get("spec"))
    template = _as_dict(spec.get("template"))
    pod_spec = _as_dict(template.get("spec"))
    _validate_pod_spec(pod_spec, f"Deployment/{name}", expected_probes, errors)


def _validate_backup_destination(pod_spec: dict[str, Any], context: str, errors: list[str]) -> None:
    containers = _as_list(pod_spec.get("containers"))
    if not containers:
        return
    container = _as_dict(containers[0])
    destination = None
    for env_entry in _as_list(container.get("env")):
        env_entry = _as_dict(env_entry)
        if env_entry.get("name") == "BACKUP_DESTINATION":
            destination = env_entry.get("value")
    if (
        not isinstance(destination, str)
        or not destination.startswith("/")
        or destination in {"/", "/tmp"}
    ):
        errors.append(
            f"{context}: BACKUP_DESTINATION must be an absolute non-root PVC mount path"
        )
        return
    if destination != EXPECTED_BACKUP_DESTINATION:
        errors.append(
            f"{context}: BACKUP_DESTINATION must be {EXPECTED_BACKUP_DESTINATION}, "
            f"got {destination!r}"
        )
    volumes = {
        _as_dict(volume).get("name"): _as_dict(volume)
        for volume in _as_list(pod_spec.get("volumes"))
        if isinstance(volume, dict)
    }
    mount = None
    for candidate in _as_list(container.get("volumeMounts")):
        candidate = _as_dict(candidate)
        if candidate.get("mountPath") == destination:
            mount = candidate
            break
    if mount is None:
        errors.append(
            f"{context}: BACKUP_DESTINATION {destination} must be backed by a volumeMount"
        )
    else:
        volume = volumes.get(mount.get("name"))
        pvc = _as_dict(_as_dict(volume).get("persistentVolumeClaim"))
        if pvc.get("claimName") != EXPECTED_BACKUP_PVC:
            errors.append(
                f"{context}: backup destination must mount "
                f"PersistentVolumeClaim/{EXPECTED_BACKUP_PVC}"
            )
        if volume is not None and (
            "emptyDir" in volume or "hostPath" in volume
        ):
            errors.append(
                f"{context}: backup destination must not use an ephemeral or hostPath volume"
            )
    script_parts = _as_list(container.get("command")) + _as_list(container.get("args"))
    script = "\n".join(str(part) for part in script_parts)
    if "pg_dump" not in script or "$BACKUP_DESTINATION" not in script:
        errors.append(
            f"{context}: backup script must pg_dump into $BACKUP_DESTINATION"
        )


def _validate_cronjob(
    cronjob: dict[str, Any],
    name: str,
    errors: list[str],
) -> None:
    context = f"CronJob/{name}"
    spec = _as_dict(cronjob.get("spec"))
    schedule = spec.get("schedule")
    if not isinstance(schedule, str) or not schedule.strip():
        errors.append(f"{context}: schedule is required")
    job_template = _as_dict(spec.get("jobTemplate"))
    job_spec = _as_dict(job_template.get("spec"))
    template = _as_dict(job_spec.get("template"))
    pod_spec = _as_dict(template.get("spec"))
    _validate_pod_spec(pod_spec, context, {}, errors)
    if name in EXPECTED_CRONJOBS:
        _validate_backup_destination(pod_spec, context, errors)


def _validate_backup_pvc(pvc: dict[str, Any], errors: list[str]) -> None:
    context = f"PersistentVolumeClaim/{EXPECTED_BACKUP_PVC}"
    spec = _as_dict(pvc.get("spec"))
    access_modes = _as_list(spec.get("accessModes"))
    if access_modes != ["ReadWriteOnce"]:
        errors.append(
            f"{context}: accessModes must be [ReadWriteOnce], got {access_modes!r}"
        )
    volume_mode = spec.get("volumeMode", "Filesystem")
    if volume_mode != "Filesystem":
        errors.append(f"{context}: volumeMode must be Filesystem, got {volume_mode!r}")
    storage = _as_dict(_as_dict(spec.get("resources")).get("requests")).get("storage")
    if not isinstance(storage, str) or not STORAGE_QUANTITY_RE.fullmatch(storage):
        errors.append(
            f"{context}: resources.requests.storage must be a positive Mi/Gi/Ti quantity"
        )


def _validate_monitoring_configmap(configmap: dict[str, Any], errors: list[str]) -> None:
    context = f"ConfigMap/{EXPECTED_MONITORING_CONFIGMAP}"
    data = _as_dict(configmap.get("data"))
    alerts_text = data.get("alerts.yml")
    if not isinstance(alerts_text, str) or not alerts_text.strip():
        errors.append(f"{context}: alerts.yml alert rules are required")
    else:
        try:
            alerts_document = yaml.safe_load(alerts_text)
        except yaml.YAMLError as error:
            errors.append(f"{context}: alerts.yml is not valid YAML: {error}")
            alerts_document = None
        if not isinstance(alerts_document, dict):
            errors.append(f"{context}: alerts.yml must contain a YAML mapping")
        else:
            alert_names: set[str] = set()
            for group in _as_list(alerts_document.get("groups")):
                for rule in _as_list(_as_dict(group).get("rules")):
                    rule = _as_dict(rule)
                    alert_name = rule.get("alert")
                    expression = rule.get("expr")
                    if isinstance(alert_name, str) and alert_name:
                        alert_names.add(alert_name)
                    if not isinstance(expression, str) or not expression.strip():
                        errors.append(
                            f"{context}: alert rule {alert_name!r} must define a non-empty expr"
                        )
            missing_alerts = REQUIRED_MONITORING_ALERTS - alert_names
            if missing_alerts:
                errors.append(
                    f"{context}: missing required alert rules: "
                    + ", ".join(sorted(missing_alerts))
                )
    scrape_text = data.get("scrape.yml")
    if not isinstance(scrape_text, str) or not scrape_text.strip():
        errors.append(f"{context}: scrape.yml is required")
    else:
        try:
            scrape_document = yaml.safe_load(scrape_text)
        except yaml.YAMLError as error:
            errors.append(f"{context}: scrape.yml is not valid YAML: {error}")
            scrape_document = None
        if not isinstance(scrape_document, dict):
            errors.append(f"{context}: scrape.yml must contain a YAML mapping")
        else:
            jobs = _as_list(scrape_document.get("scrape_configs"))
            if not any(
                _as_dict(job).get("job_name") == "arima-api"
                and _as_dict(job).get("metrics_path") == "/metrics"
                for job in jobs
            ):
                errors.append(
                    f"{context}: scrape.yml must define the arima-api /metrics scrape job"
                )


def _validate_expected_exception_policies(
    network_policies: list[dict[str, Any]], errors: list[str]
) -> None:
    policies = {
        _metadata(policy).get("name"): policy for policy in network_policies
    }
    for name in REQUIRED_EXCEPTION_POLICIES:
        if name not in policies:
            errors.append(f"NetworkPolicy/{name} is missing")
    dns_policy = policies.get("arima-allow-dns-egress")
    if dns_policy is not None:
        spec = _as_dict(dns_policy.get("spec"))
        selector = _as_dict(_as_dict(spec.get("podSelector")).get("matchLabels"))
        if selector.get("app.kubernetes.io/part-of") != "arima":
            errors.append(
                "NetworkPolicy/arima-allow-dns-egress: podSelector must target arima pods"
            )
        if "Egress" not in _as_list(spec.get("policyTypes")):
            errors.append(
                "NetworkPolicy/arima-allow-dns-egress: policyTypes must include Egress"
            )
        dns_rule_ok = False
        for rule in _as_list(spec.get("egress")):
            rule = _as_dict(rule)
            ports = {
                (port.get("protocol"), port.get("port"))
                for port in (_as_dict(item) for item in _as_list(rule.get("ports")))
            }
            peers = [_as_dict(peer) for peer in _as_list(rule.get("to"))]
            if any(
                _as_dict(
                    _as_dict(peer.get("namespaceSelector")).get("matchLabels")
                ).get("kubernetes.io/metadata.name")
                == "kube-system"
                and _as_dict(
                    _as_dict(peer.get("podSelector")).get("matchLabels")
                ).get("k8s-app")
                == "kube-dns"
                for peer in peers
            ) and {("UDP", 53), ("TCP", 53)}.issubset(ports):
                dns_rule_ok = True
                break
        if not dns_rule_ok:
            errors.append(
                "NetworkPolicy/arima-allow-dns-egress: must allow kube-dns UDP/TCP 53 only"
            )
    monitoring_policy = policies.get("arima-allow-monitoring-ingress")
    if monitoring_policy is not None:
        spec = _as_dict(monitoring_policy.get("spec"))
        selector = _as_dict(_as_dict(spec.get("podSelector")).get("matchLabels"))
        if selector.get("app.kubernetes.io/name") != "arima-api":
            errors.append(
                "NetworkPolicy/arima-allow-monitoring-ingress: podSelector must target arima-api"
            )
        if "Ingress" not in _as_list(spec.get("policyTypes")):
            errors.append(
                "NetworkPolicy/arima-allow-monitoring-ingress: policyTypes must include Ingress"
            )
        monitoring_rule_ok = False
        for rule in _as_list(spec.get("ingress")):
            rule = _as_dict(rule)
            ports = {
                (port.get("protocol"), port.get("port"))
                for port in (_as_dict(item) for item in _as_list(rule.get("ports")))
            }
            peers = [_as_dict(peer) for peer in _as_list(rule.get("from"))]
            if any(
                _as_dict(
                    _as_dict(peer.get("namespaceSelector")).get("matchLabels")
                ).get("kubernetes.io/metadata.name")
                == "monitoring"
                and _as_dict(
                    _as_dict(peer.get("podSelector")).get("matchLabels")
                ).get("app.kubernetes.io/name")
                == "prometheus"
                for peer in peers
            ) and ("TCP", 10000) in ports:
                monitoring_rule_ok = True
                break
        if not monitoring_rule_ok:
            errors.append(
                "NetworkPolicy/arima-allow-monitoring-ingress: must allow "
                "monitoring/prometheus TCP 10000 only"
            )


def _selector_selects_all_pods(selector: Any) -> bool:
    """Return True when a label selector is empty/invalid and matches everything."""
    if not isinstance(selector, dict):
        return True
    match_labels = selector.get("matchLabels")
    match_expressions = selector.get("matchExpressions")
    has_labels = isinstance(match_labels, dict) and bool(match_labels)
    has_expressions = isinstance(match_expressions, list) and bool(match_expressions)
    return not (has_labels or has_expressions)


def _peer_is_narrow(peer: Any) -> bool:
    """Return True only for an explicit non-empty, non-wildcard policy peer."""
    if not isinstance(peer, dict) or not peer:
        return False
    if "podSelector" in peer and _selector_selects_all_pods(peer.get("podSelector")):
        return False
    if "namespaceSelector" in peer and _selector_selects_all_pods(
        peer.get("namespaceSelector")
    ):
        return False
    if "ipBlock" in peer:
        ip_block = peer.get("ipBlock")
        if not isinstance(ip_block, dict):
            return False
        cidr = ip_block.get("cidr")
        if not isinstance(cidr, str) or not cidr.strip() or cidr in BROAD_CIDRS:
            return False
    return any(key in peer for key in ("podSelector", "namespaceSelector", "ipBlock"))


def validate_network_policies(network_policies: list[dict[str, Any]]) -> list[str]:
    """Return isolation errors for a set of NetworkPolicy documents.

    Requires a default-deny policy (selects all pods, policyTypes
    [Ingress, Egress], no rules), rejects empty/allow-all rules and wildcard
    peers (missing or empty from/to, empty podSelector/namespaceSelector,
    empty matchLabels/matchExpressions) and rejects any rule permitting a
    broad CIDR. Shared by the full-render preflight and the deploy job's live
    NetworkPolicy content check (--network-policies-only).
    """
    errors: list[str] = []
    if not any(
        _as_dict(policy.get("spec")).get("podSelector") == {}
        and set(_as_list(_as_dict(policy.get("spec")).get("policyTypes")))
        >= {"Ingress", "Egress"}
        and not _as_list(_as_dict(policy.get("spec")).get("ingress"))
        and not _as_list(_as_dict(policy.get("spec")).get("egress"))
        for policy in network_policies
    ):
        errors.append(
            "NetworkPolicy: a default-deny policy selecting all pods with "
            "policyTypes [Ingress, Egress] and no rules is required"
        )

    for policy in network_policies:
        policy_name = _metadata(policy).get("name", "<unnamed>")
        spec = _as_dict(policy.get("spec"))
        for direction, peer_key in (("ingress", "from"), ("egress", "to")):
            raw_rules = spec.get(direction)
            if raw_rules is not None and not isinstance(raw_rules, list):
                errors.append(
                    f"NetworkPolicy/{policy_name}: {direction} must be a list of rules"
                )
                continue
            for rule_index, raw_rule in enumerate(_as_list(raw_rules)):
                if not isinstance(raw_rule, dict) or not raw_rule:
                    errors.append(
                        f"NetworkPolicy/{policy_name}: {direction}[{rule_index}] "
                        "must not be an empty rule (allows all peers)"
                    )
                    continue
                peers = raw_rule.get(peer_key)
                if not isinstance(peers, list) or not peers:
                    errors.append(
                        f"NetworkPolicy/{policy_name}: {direction}[{rule_index}] "
                        f"must declare a non-empty '{peer_key}' peer list"
                    )
                    continue
                for peer_index, peer in enumerate(peers):
                    cidr = _as_dict(_as_dict(peer).get("ipBlock")).get("cidr")
                    if cidr in BROAD_CIDRS:
                        errors.append(
                            f"NetworkPolicy/{policy_name}: {direction}[{rule_index}] "
                            f"must not allow broad CIDR {cidr}"
                        )
                    elif not _peer_is_narrow(peer):
                        errors.append(
                            f"NetworkPolicy/{policy_name}: {direction}[{rule_index}]."
                            f"{peer_key}[{peer_index}] must use a narrow podSelector, "
                            "namespaceSelector or explicit non-broad ipBlock CIDR"
                        )
    return errors


def _extract_network_policies(documents: list[Any]) -> list[dict[str, Any]]:
    """Return NetworkPolicy documents from a manifest, expanding list wrappers.

    Handles a bare NetworkPolicy and any list wrapper: `kubectl get
    networkpolicy -o yaml` emits the generic List kind (apiVersion v1) for a
    namespace selection, while the API server list endpoint uses the typed
    NetworkPolicyList. Any document carrying an `items` list is expanded.
    """
    policies: list[dict[str, Any]] = []
    for document in documents:
        if not isinstance(document, dict):
            continue
        if document.get("kind") == "NetworkPolicy":
            policies.append(document)
            continue
        items = document.get("items")
        if isinstance(items, list):
            for item in items:
                if isinstance(item, dict) and item.get("kind") == "NetworkPolicy":
                    policies.append(item)
    return policies


def validate_documents(documents: list[Any]) -> list[str]:
    errors: list[str] = []
    docs: list[dict[str, Any]] = []
    for index, document in enumerate(documents):
        if document is None:
            continue
        if not isinstance(document, dict):
            errors.append(f"document[{index}]: expected a YAML mapping")
            continue
        docs.append(document)

    if not docs:
        return ["rendered manifest must contain at least one Kubernetes resource"]

    namespaces: dict[str, dict[str, Any]] = {}
    deployments: dict[str, dict[str, Any]] = {}
    cronjobs: dict[str, dict[str, Any]] = {}
    configmaps: dict[str, dict[str, Any]] = {}
    persistent_volume_claims: dict[str, dict[str, Any]] = {}
    network_policies: list[dict[str, Any]] = []
    for document in docs:
        kind = document.get("kind")
        metadata = _metadata(document)
        name = metadata.get("name")
        namespace = metadata.get("namespace")
        if kind == "Namespace":
            if isinstance(name, str):
                namespaces[name] = document
            continue
        if kind in NAMESPACED_KINDS and namespace != NAMESPACE:
            errors.append(
                f"{kind}/{name}: namespace must be {NAMESPACE}, got {namespace!r}"
            )
        if kind == "Deployment" and isinstance(name, str):
            deployments[name] = document
        if kind == "CronJob" and isinstance(name, str):
            cronjobs[name] = document
        if kind == "ConfigMap" and isinstance(name, str):
            configmaps[name] = document
        if kind == "PersistentVolumeClaim" and isinstance(name, str):
            persistent_volume_claims[name] = document
        if kind == "Ingress":
            errors.append(f"Ingress/{name}: public ingress is not allowed in staging foundation")
        if kind == "Service":
            service_type = _as_dict(document.get("spec")).get("type", "ClusterIP")
            if service_type != "ClusterIP":
                errors.append(
                    f"Service/{name}: only ClusterIP services are allowed, got {service_type!r}"
                )
        if kind == "NetworkPolicy":
            network_policies.append(document)

    namespace_doc = namespaces.get(NAMESPACE)
    if namespace_doc is None:
        errors.append(f"Namespace/{NAMESPACE} is missing")
    else:
        namespace_labels = _as_dict(_metadata(namespace_doc).get("labels"))
        for label in (
            "pod-security.kubernetes.io/enforce",
            "pod-security.kubernetes.io/audit",
            "pod-security.kubernetes.io/warn",
        ):
            if namespace_labels.get(label) != "restricted":
                errors.append(f"Namespace/{NAMESPACE}: {label} must be restricted")

    for name, expected in EXPECTED_DEPLOYMENTS.items():
        deployment = deployments.get(name)
        if deployment is None:
            errors.append(f"Deployment/{name} is missing")
            continue
        _validate_pod_security(deployment, name, expected["probes"], errors)

    for name in EXPECTED_CRONJOBS:
        if name not in cronjobs:
            errors.append(f"CronJob/{name} is missing")
    for name, cronjob in cronjobs.items():
        _validate_cronjob(cronjob, name, errors)

    backup_pvc = persistent_volume_claims.get(EXPECTED_BACKUP_PVC)
    if backup_pvc is None:
        errors.append(f"PersistentVolumeClaim/{EXPECTED_BACKUP_PVC} is missing")
    else:
        _validate_backup_pvc(backup_pvc, errors)

    monitoring_configmap = configmaps.get(EXPECTED_MONITORING_CONFIGMAP)
    if monitoring_configmap is None:
        errors.append(f"ConfigMap/{EXPECTED_MONITORING_CONFIGMAP} is missing")
    else:
        _validate_monitoring_configmap(monitoring_configmap, errors)

    errors.extend(validate_network_policies(network_policies))
    _validate_expected_exception_policies(network_policies, errors)
    return errors


def main(argv: list[str]) -> int:
    network_policies_only = False
    if len(argv) == 3 and argv[1] == "--network-policies-only":
        network_policies_only = True
        manifest_arg = argv[2]
    elif len(argv) == 2:
        manifest_arg = argv[1]
    else:
        print(
            f"usage: {Path(argv[0]).name} [--network-policies-only] RENDERED_MANIFEST.yaml",
            file=sys.stderr,
        )
        return 2
    manifest_path = Path(manifest_arg)
    if not manifest_path.is_file():
        print(f"rendered manifest not found: {manifest_path}", file=sys.stderr)
        return 2
    try:
        documents = list(yaml.safe_load_all(manifest_path.read_text(encoding="utf-8")))
    except yaml.YAMLError as error:
        print(f"FAIL: rendered manifest is not valid YAML: {error}", file=sys.stderr)
        return 1
    if network_policies_only:
        errors = validate_network_policies(_extract_network_policies(documents))
        if errors:
            for error in errors:
                print(f"FAIL: {error}", file=sys.stderr)
            return 1
        print(
            "PASS: staging NetworkPolicy isolation satisfied "
            "(default-deny present, no broad CIDR)."
        )
        return 0
    errors = validate_documents(documents)
    if errors:
        for error in errors:
            print(f"FAIL: {error}", file=sys.stderr)
        return 1
    print(
        "PASS: staging deploy preflight satisfied (immutable digests, restricted "
        "workload security, probes, backup CronJob/PVC, monitoring alerts, "
        "default-deny NetworkPolicy and narrow exceptions)."
    )
    return 0


if __name__ == "__main__":
    raise SystemExit(main(sys.argv))
