use std::{env, time::Duration};

use reqwest::{Client, Url};
use serde_json::{Value, json};

const MAX_RESPONSE_BYTES: usize = 1_048_576;
const MAX_CONTENT_BYTES: usize = 16_000;

#[derive(Debug)]
pub enum ProviderError {
    Configuration,
    Unavailable,
    InvalidResponse,
}

fn endpoint_url(base: &str) -> Result<Url, ProviderError> {
    let mut endpoint = Url::parse(base.trim()).map_err(|_| ProviderError::Configuration)?;
    let host = endpoint.host_str().ok_or(ProviderError::Configuration)?;
    let local_http = matches!(
        host,
        "localhost" | "127.0.0.1" | "::1" | "ollama" | "host.docker.internal"
    );
    if !endpoint.username().is_empty()
        || endpoint.password().is_some()
        || endpoint.query().is_some()
        || endpoint.fragment().is_some()
        || !(endpoint.scheme() == "https" || (endpoint.scheme() == "http" && local_http))
    {
        return Err(ProviderError::Configuration);
    }
    let path = endpoint.path().trim_end_matches('/');
    if !path.ends_with("/chat/completions") {
        endpoint.set_path(&format!("{path}/chat/completions"));
    }
    Ok(endpoint)
}

fn append_bounded_chunk(body: &mut Vec<u8>, chunk: &[u8]) -> Result<(), ProviderError> {
    if chunk.len() > MAX_RESPONSE_BYTES.saturating_sub(body.len()) {
        return Err(ProviderError::InvalidResponse);
    }
    body.extend_from_slice(chunk);
    Ok(())
}

pub struct ProviderConfig {
    pub provider: String,
    pub model: String,
    endpoint: Url,
    api_key: Option<String>,
    client: Client,
}

impl ProviderConfig {
    pub fn from_env() -> Result<Self, ProviderError> {
        let provider = env::var("ARIMA_LLM_PROVIDER")
            .unwrap_or_else(|_| "openai-compatible".to_owned())
            .trim()
            .to_ascii_lowercase();
        if !matches!(provider.as_str(), "ollama" | "openai-compatible") {
            return Err(ProviderError::Configuration);
        }

        let base = env::var("ARIMA_LLM_BASE_URL").map_err(|_| ProviderError::Configuration)?;
        let endpoint = endpoint_url(&base)?;
        let model = env::var("ARIMA_LLM_MODEL").map_err(|_| ProviderError::Configuration)?;
        if model.trim().is_empty() || model.trim().len() > 120 {
            return Err(ProviderError::Configuration);
        }
        let timeout = env::var("ARIMA_LLM_TIMEOUT_SECS")
            .ok()
            .and_then(|value| value.parse::<u64>().ok())
            .unwrap_or(30)
            .clamp(1, 60);
        let client = Client::builder()
            .timeout(Duration::from_secs(timeout))
            .redirect(reqwest::redirect::Policy::none())
            .build()
            .map_err(|_| ProviderError::Configuration)?;
        let api_key = env::var("ARIMA_LLM_API_KEY")
            .ok()
            .filter(|value| !value.trim().is_empty());

        Ok(Self {
            provider,
            model: model.trim().to_owned(),
            endpoint,
            api_key,
            client,
        })
    }

    pub async fn complete(
        &self,
        system_prompt: &str,
        user_prompt: &str,
    ) -> Result<String, ProviderError> {
        let mut request = self.client.post(self.endpoint.clone()).json(&json!({
            "model": &self.model,
            "messages": [
                {"role": "system", "content": system_prompt},
                {"role": "user", "content": user_prompt}
            ],
            "temperature": 0.2,
            "max_tokens": 1600,
            "response_format": {"type": "json_object"}
        }));
        if let Some(key) = self.api_key.as_deref() {
            request = request.bearer_auth(key);
        }
        let response = request
            .send()
            .await
            .map_err(|_| ProviderError::Unavailable)?;
        if !response.status().is_success() {
            return Err(ProviderError::Unavailable);
        }
        if response
            .content_length()
            .is_some_and(|length| length > MAX_RESPONSE_BYTES as u64)
        {
            return Err(ProviderError::InvalidResponse);
        }

        let mut response = response;
        let capacity = response
            .content_length()
            .unwrap_or(0)
            .min(MAX_RESPONSE_BYTES as u64) as usize;
        let mut body = Vec::with_capacity(capacity);
        while let Some(chunk) = response
            .chunk()
            .await
            .map_err(|_| ProviderError::Unavailable)?
        {
            append_bounded_chunk(&mut body, &chunk)?;
        }
        let value: Value =
            serde_json::from_slice(&body).map_err(|_| ProviderError::InvalidResponse)?;
        let content = value
            .pointer("/choices/0/message/content")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|content| !content.is_empty() && content.len() <= MAX_CONTENT_BYTES)
            .ok_or(ProviderError::InvalidResponse)?;
        Ok(content.to_owned())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn response_body_limit_is_enforced_incrementally() {
        let mut body = Vec::new();
        append_bounded_chunk(&mut body, &vec![b'a'; MAX_RESPONSE_BYTES - 1]).unwrap();
        append_bounded_chunk(&mut body, b"b").unwrap();
        assert_eq!(body.len(), MAX_RESPONSE_BYTES);
        assert!(matches!(
            append_bounded_chunk(&mut body, b"c"),
            Err(ProviderError::InvalidResponse)
        ));
        assert_eq!(body.len(), MAX_RESPONSE_BYTES);
    }

    #[test]
    fn endpoint_rejects_non_tls_remote_providers_and_credentials() {
        assert!(endpoint_url("http://example.com/v1").is_err());
        assert!(endpoint_url("https://user:pass@example.com/v1").is_err());
        assert!(endpoint_url("https://example.com/v1?token=secret").is_err());
    }

    #[test]
    fn endpoint_accepts_tls_and_local_ollama_and_builds_completion_path() {
        assert_eq!(
            endpoint_url("https://llm.example/v1").unwrap().path(),
            "/v1/chat/completions"
        );
        assert_eq!(
            endpoint_url("http://ollama:11434/v1").unwrap().path(),
            "/v1/chat/completions"
        );
        assert_eq!(
            endpoint_url("http://127.0.0.1:11434/v1/chat/completions")
                .unwrap()
                .path(),
            "/v1/chat/completions"
        );
    }
}
