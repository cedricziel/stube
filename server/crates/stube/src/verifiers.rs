//! The credential verifiers the gateway authenticates with (api-gateway design §5).
//! Bearer tokens go to identity's verifier for the `/api` resource, and HTTP Basic on
//! protocol routes to identity's [`AppPasswordVerifier`].

use std::sync::Arc;

use stube_gateway::{MissingVerifier, Verifiers};
use stube_sdk::{AppPasswordVerifier, TokenVerifier};
#[cfg(test)]
use stube_sdk::{BoxFuture, CoreProblem, Principal, Problem};

/// Rejects every credential; the startup test checks the builder refuses nothing.
#[cfg(test)]
#[derive(Debug, Clone, Copy)]
pub(crate) struct DenyAll;

#[cfg(test)]
impl TokenVerifier for DenyAll {
    fn verify<'a>(&'a self, _bearer: &'a str) -> BoxFuture<'a, Result<Principal, Problem>> {
        Box::pin(async { Err(Problem::core(CoreProblem::Unauthenticated)) })
    }
}

#[cfg(test)]
impl AppPasswordVerifier for DenyAll {
    fn verify<'a>(
        &'a self,
        _username: &'a str,
        _password: &'a str,
    ) -> BoxFuture<'a, Result<Principal, Problem>> {
        Box::pin(async { Err(Problem::core(CoreProblem::Unauthenticated)) })
    }
}

/// The verifiers the server registers, with `token` for bearer tokens and
/// `app_password` for protocol routes' Basic credentials.
///
/// # Errors
///
/// A verifier that is not registered; startup stops.
pub(crate) fn verifiers(
    token: Arc<dyn TokenVerifier>,
    app_password: Arc<dyn AppPasswordVerifier>,
) -> Result<Verifiers, MissingVerifier> {
    Verifiers::builder()
        .token(token)
        .app_password(app_password)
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
        assert!(verifiers(Arc::new(DenyAll), Arc::new(DenyAll)).is_ok());
    }
}
