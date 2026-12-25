use std::{
    collections::BTreeMap,
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};

use axum::{
    body::{Body, to_bytes},
    extract::{MatchedPath, Request, State},
    http::{HeaderName, HeaderValue, Method, StatusCode, header},
    middleware::Next,
    response::Response,
};
use serde_json::Value as JsonValue;

use crate::contract::{self, REQUEST_ID_HEADER};

const MAX_ERROR_BODY_BYTES: usize = 64 * 1024;

#[derive(Default)]
pub(crate) struct Metrics {
    state: Mutex<MetricState>,
}

#[derive(Default)]
struct MetricState {
    requests: BTreeMap<(String, String, u16), u64>,
    duration_sum_seconds: BTreeMap<String, f64>,
    duration_count: BTreeMap<String, u64>,
    errors: BTreeMap<&'static str, u64>,
    rate_limit: BTreeMap<&'static str, u64>,
}

impl Metrics {
    fn record(&self, endpoint: &str, method: &Method, status: StatusCode, elapsed: Duration) {
        let mut state = self
            .state
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        *state
            .requests
            .entry((
                endpoint.to_owned(),
                method.as_str().to_owned(),
                status.as_u16(),
            ))
            .or_default() += 1;
        *state.duration_count.entry(endpoint.to_owned()).or_default() += 1;
        *state
            .duration_sum_seconds
            .entry(endpoint.to_owned())
            .or_default() += elapsed.as_secs_f64();
        if status.is_client_error() {
            *state.errors.entry("client").or_default() += 1;
        } else if status.is_server_error() {
            *state.errors.entry("server").or_default() += 1;
        }
    }

    pub(crate) fn record_rate_limit(&self, outcome: &'static str) {
        let mut state = self
            .state
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        *state.rate_limit.entry(outcome).or_default() += 1;
    }

    pub(crate) fn render(
        &self,
        database_ready: bool,
        pool_connections: Option<(u32, u32, u32)>,
    ) -> String {
        let state = self
            .state
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        let mut output = String::new();
        output.push_str("# HELP arima_build_info Build identity for the running service.\n");
        output.push_str("# TYPE arima_build_info gauge\n");
        output.push_str(&format!(
            "arima_build_info{{version=\"{}\",revision=\"{}\"}} 1\n",
            escape_label(env!("CARGO_PKG_VERSION")),
            escape_label(crate::logging::build_revision())
        ));
        output.push_str(
            "# HELP arima_database_ready Whether a bounded PostgreSQL readiness probe succeeded.\n",
        );
        output.push_str("# TYPE arima_database_ready gauge\n");
        output.push_str(&format!(
            "arima_database_ready {}\n",
            if database_ready { 1 } else { 0 }
        ));
        if let Some((size, idle, maximum)) = pool_connections {
            output.push_str(
                "# HELP arima_database_pool_connections Bounded SQLx pool connection counts.\n",
            );
            output.push_str("# TYPE arima_database_pool_connections gauge\n");
            output.push_str(&format!(
                "arima_database_pool_connections{{state=\"size\"}} {size}\n"
            ));
            output.push_str(&format!(
                "arima_database_pool_connections{{state=\"idle\"}} {idle}\n"
            ));
            output.push_str(&format!(
                "arima_database_pool_connections{{state=\"max\"}} {maximum}\n"
            ));
        }
        output.push_str("# HELP arima_http_requests_total Completed HTTP requests by matched endpoint, method and status.\n");
        output.push_str("# TYPE arima_http_requests_total counter\n");
        for ((endpoint, method, status), count) in &state.requests {
            output.push_str(&format!(
                "arima_http_requests_total{{endpoint=\"{}\",method=\"{}\",status=\"{}\"}} {count}\n",
                escape_label(endpoint),
                escape_label(method),
                status
            ));
        }
        output.push_str("# HELP arima_http_request_duration_seconds HTTP request latency by matched endpoint.\n");
        output.push_str("# TYPE arima_http_request_duration_seconds summary\n");
        for (endpoint, count) in &state.duration_count {
            let sum = state
                .duration_sum_seconds
                .get(endpoint)
                .copied()
                .unwrap_or_default();
            output.push_str(&format!(
                "arima_http_request_duration_seconds_sum{{endpoint=\"{}\"}} {sum:.6}\n",
                escape_label(endpoint)
            ));
            output.push_str(&format!(
                "arima_http_request_duration_seconds_count{{endpoint=\"{}\"}} {count}\n",
                escape_label(endpoint)
            ));
        }
        output.push_str("# HELP arima_http_errors_total Client and server error responses.\n");
        output.push_str("# TYPE arima_http_errors_total counter\n");
        for class in ["client", "server"] {
            let count = state.errors.get(class).copied().unwrap_or_default();
            output.push_str(&format!(
                "arima_http_errors_total{{class=\"{class}\"}} {count}\n"
            ));
        }
        output.push_str("# HELP arima_rate_limit_total Rate-limit decisions by outcome (allowed, denied, error).\n");
        output.push_str("# TYPE arima_rate_limit_total counter\n");
        for outcome in ["allowed", "denied", "error"] {
            let count = state.rate_limit.get(outcome).copied().unwrap_or_default();
            output.push_str(&format!(
                "arima_rate_limit_total{{outcome=\"{outcome}\"}} {count}\n"
            ));
        }
        output
    }
}

fn escape_label(value: &str) -> String {
    value
        .chars()
        .flat_map(|character| match character {
            '\\' => "\\\\".chars().collect::<Vec<_>>(),
            '"' => "\\\"".chars().collect::<Vec<_>>(),
            '\n' => "\\n".chars().collect::<Vec<_>>(),
            other => vec![other],
        })
        .collect()
}

fn endpoint_class(matched_path: Option<&MatchedPath>, raw_path: &str) -> String {
    if let Some(matched) = matched_path {
        return matched.as_str().chars().take(200).collect();
    }
    if raw_path == "/" {
        "/".to_owned()
    } else {
        "unmatched".to_owned()
    }
}

/// Correlation, safe structured request logging, bounded metrics and additive
/// error-envelope normalization for every HTTP response.
pub(crate) async fn request_layer(
    State(metrics): State<Arc<Metrics>>,
    request: Request,
    next: Next,
) -> Response {
    let started = Instant::now();
    let method = request.method().clone();
    let raw_path = request.uri().path().to_owned();
    let matched_path = request.extensions().get::<MatchedPath>().cloned();
    let endpoint = endpoint_class(matched_path.as_ref(), &raw_path);
    let request_id = contract::normalize_request_id(request.headers());
    let mut request = request;
    if let Ok(value) = HeaderValue::from_str(&request_id) {
        request
            .headers_mut()
            .insert(HeaderName::from_static(REQUEST_ID_HEADER), value);
    }
    let mut response =
        crate::request_context::with_request_id(request_id.clone(), next.run(request)).await;
    let status = response.status();
    if status.is_client_error() || status.is_server_error() {
        response = normalize_error_response(response, status, &request_id).await;
    }
    if let Ok(value) = HeaderValue::from_str(&request_id) {
        response
            .headers_mut()
            .insert(HeaderName::from_static(REQUEST_ID_HEADER), value);
    }
    let elapsed = started.elapsed();
    metrics.record(&endpoint, &method, status, elapsed);
    let duration_ms = elapsed.as_secs_f64() * 1000.0;
    if status.is_server_error() {
        tracing::error!(
            request_id = %request_id,
            method = %method,
            endpoint = %endpoint,
            status = status.as_u16(),
            duration_ms,
            "http.request.completed"
        );
    } else {
        tracing::info!(
            request_id = %request_id,
            method = %method,
            endpoint = %endpoint,
            status = status.as_u16(),
            duration_ms,
            "http.request.completed"
        );
    }
    response
}

async fn normalize_error_response(
    response: Response,
    status: StatusCode,
    request_id: &str,
) -> Response {
    let (mut parts, body) = response.into_parts();
    let is_json = parts
        .headers
        .get(header::CONTENT_TYPE)
        .and_then(|value| value.to_str().ok())
        .is_some_and(|value| value.to_ascii_lowercase().starts_with("application/json"));
    if !is_json {
        return Response::from_parts(parts, body);
    }
    let existing = match to_bytes(body, MAX_ERROR_BODY_BYTES).await {
        Ok(bytes) => serde_json::from_slice::<JsonValue>(&bytes).unwrap_or_else(|_| {
            JsonValue::Object(serde_json::Map::from_iter([(
                "detail".to_owned(),
                JsonValue::String(
                    String::from_utf8_lossy(&bytes)
                        .chars()
                        .take(512)
                        .collect::<String>(),
                ),
            )]))
        }),
        Err(_) => JsonValue::Object(serde_json::Map::new()),
    };
    let normalized = contract::normalize_error_json(status, existing, request_id);
    let bytes = serde_json::to_vec(&normalized)
        .unwrap_or_else(|_| br#"{"type":"about:blank","title":"Internal server error","status":500,"code":"INTERNAL_ERROR"}"#.to_vec());
    parts.headers.insert(
        header::CONTENT_TYPE,
        HeaderValue::from_static("application/json"),
    );
    if let Ok(value) = HeaderValue::from_str(&bytes.len().to_string()) {
        parts.headers.insert(header::CONTENT_LENGTH, value);
    }
    Response::from_parts(parts, Body::from(bytes))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn metrics_render_is_prometheus_safe_and_bounded() {
        let metrics = Metrics::default();
        metrics.record(
            "/api/v1/items/{id}",
            &Method::GET,
            StatusCode::OK,
            Duration::from_millis(25),
        );
        metrics.record(
            "/api/v1/items/{id}",
            &Method::POST,
            StatusCode::CONFLICT,
            Duration::from_millis(5),
        );
        let output = metrics.render(true, Some((2, 1, 10)));
        assert!(output.contains("arima_build_info{version="));
        assert!(output.contains("arima_database_ready 1"));
        assert!(output.contains("arima_database_pool_connections{state=\"max\"} 10"));
        assert!(output.contains(
            "arima_http_requests_total{endpoint=\"/api/v1/items/{id}\",method=\"GET\",status=\"200\"} 1"
        ));
        assert!(output.contains("arima_http_errors_total{class=\"client\"} 1"));
        assert!(output.contains("arima_http_errors_total{class=\"server\"} 0"));
        assert!(!output.contains("arima_outbox"));
    }

    #[test]
    fn unmatched_paths_collapse_to_a_single_label() {
        assert_eq!(
            endpoint_class(None, "/random/secret-looking-path"),
            "unmatched"
        );
        assert_eq!(endpoint_class(None, "/"), "/");
    }
}
