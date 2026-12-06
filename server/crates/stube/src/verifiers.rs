//! The credential verifiers the gateway authenticates with (api-gateway design §5).
//! Until identity supplies its token and app password verifiers (api-gateway group 18),
//! both are [`DenyAll`]: every credential is rejected, so no module route is reachable
//! with one, and anonymous requests reach only what handlers serve anonymously.

use std::sync::Arc;

use stube_gateway::{MissingVerifier, Verifiers};
use stube_sdk::{AppPasswordVerifier, BoxFuture, CoreProblem, Principal, Problem, TokenVerifier};

/// Rejects every bearer token and app password.
#[derive(Debug, Clone, Copy)]
pub(crate) struct DenyAll;

impl TokenVerifier for DenyAll {
    fn verify<'a>(&'a self, _bearer: &'a str) -> BoxFuture<'a, Result<Principal, Problem>> {
        Box::pin(async { Err(Problem::core(CoreProblem::Unauthenticated)) })
    }
}

impl AppPasswordVerifier for DenyAll {
    fn verify<'a>(
        &'a self,
        _username: &'a str,
        _password: &'a str,
    ) -> BoxFuture<'a, Result<Principal, Problem>> {
        Box::pin(async { Err(Problem::core(CoreProblem::Unauthenticated)) })
    }
}

/// The verifiers the server registers.
///
/// # Errors
///
/// A verifier that is not registered; startup stops.
pub(crate) fn verifiers() -> Result<Verifiers, MissingVerifier> {
    Verifiers::builder()
        .token(Arc::new(DenyAll))
        .app_password(Arc::new(DenyAll))
        .build()
}

#[cfg(test)]
mod tests {
    use axum::http::StatusCode;

    use super::*;

    #[tokio::test]
    async fn deny_all_rejects_every_credential() {
        let token = TokenVerifier::verify(&DenyAll, "anything")
            .await
            .unwrap_err();
        let password = AppPasswordVerifier::verify(&DenyAll, "alice", "pw")
            .await
            .unwrap_err();

        assert_eq!(token.status(), StatusCode::UNAUTHORIZED);
        assert_eq!(password.status(), StatusCode::UNAUTHORIZED);
        assert!(verifiers().is_ok());
    }
}
