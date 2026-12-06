//! The credential verifiers the gateway authenticates with (api-gateway design §5).
//! Bearer tokens go to identity's verifier for the `/api` resource. Until identity
//! supplies its app password verifier, app passwords meet [`DenyAll`]: every one is
//! rejected.

use std::sync::Arc;

use stube_gateway::{MissingVerifier, Verifiers};
use stube_sdk::{AppPasswordVerifier, BoxFuture, CoreProblem, Principal, Problem, TokenVerifier};

/// Rejects every credential.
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

/// The verifiers the server registers, with `token` for bearer tokens.
///
/// # Errors
///
/// A verifier that is not registered; startup stops.
pub(crate) fn verifiers(token: Arc<dyn TokenVerifier>) -> Result<Verifiers, MissingVerifier> {
    Verifiers::builder()
        .token(token)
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
        assert!(verifiers(Arc::new(DenyAll)).is_ok());
    }
}
