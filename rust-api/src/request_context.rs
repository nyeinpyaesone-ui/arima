use std::future::Future;

pub(crate) const SYSTEM_REQUEST_ID: &str = "system";

tokio::task_local! {
    static REQUEST_ID: String;
}

pub(crate) async fn with_request_id<F>(request_id: String, future: F) -> F::Output
where
    F: Future,
{
    REQUEST_ID.scope(request_id, future).await
}

pub(crate) fn current_request_id() -> String {
    REQUEST_ID
        .try_with(Clone::clone)
        .unwrap_or_else(|_| SYSTEM_REQUEST_ID.to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn missing_task_context_uses_system_request_id() {
        assert_eq!(current_request_id(), SYSTEM_REQUEST_ID);
    }

    #[tokio::test]
    async fn scoped_request_id_is_visible_only_inside_scope() {
        let value = with_request_id("req-123".to_owned(), async { current_request_id() }).await;
        assert_eq!(value, "req-123");
        assert_eq!(current_request_id(), SYSTEM_REQUEST_ID);
    }
}
