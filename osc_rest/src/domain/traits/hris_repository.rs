use async_trait::async_trait;

#[derive(Debug, PartialEq, Eq)]
pub enum HrisAuthResult {
    Accepted { employee_id: Option<String> },
    Rejected,
}

#[derive(Debug, PartialEq, Eq)]
pub enum HrisError {
    UnsafeEndpoint,
    ServiceUnavailable,
    InvalidResponse,
}

#[async_trait]
pub trait HrisClient: Send + Sync {
    fn endpoint_allowed(&self, _url: &str) -> bool {
        false
    }

    async fn verify_credentials(
        &self,
        hris_url: &str,
        username: &str,
        password: &str,
    ) -> Result<HrisAuthResult, HrisError>;
}
