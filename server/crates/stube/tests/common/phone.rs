//! A calendar app with an app password.
use crate::parity::{self, Fixture, Reply};
use base64::Engine as _;
use std::sync::Arc;
use stube_identity::{
    clock::SystemClock,
    tokens::app_passwords::{AppPasswords, NewAppPassword},
};
use stube_sdk::{AccountId, HouseholdId, db::sqlx};

pub(crate) struct Phone {
    address: String,
    auth: String,
}

impl Phone {
    pub(crate) async fn new(f: &Fixture, account: AccountId) -> Self {
        Self::scoped(f, account, &["calendar:read", "calendar:write"]).await
    }

    pub(crate) async fn scoped(f: &Fixture, account: AccountId, scopes: &[&str]) -> Self {
        Self::scoped_in(f, f.home, account, scopes).await
    }

    /// One whose password is for this household.
    pub(crate) async fn scoped_in(
        f: &Fixture,
        household: HouseholdId,
        account: AccountId,
        scopes: &[&str],
    ) -> Self {
        let mut tx = f.db().instance_tx().await.unwrap();
        let name: String = sqlx::query_scalar("SELECT username FROM core.accounts WHERE id=$1")
            .bind(account)
            .fetch_one(tx.conn())
            .await
            .unwrap();
        tx.commit().await.unwrap();
        let password = AppPasswords::new(f.db().clone(), Arc::new(SystemClock))
            .create(
                account,
                household,
                &NewAppPassword {
                    name: "test phone",
                    scopes,
                },
            )
            .await
            .unwrap();
        let encoded = base64::engine::general_purpose::STANDARD
            .encode(format!("{name}:{}", password.value.as_str()));
        Self {
            address: f.addr.clone(),
            auth: format!("Basic {encoded}"),
        }
    }

    pub(crate) fn send(
        &self,
        method: &str,
        path: &str,
        headers: &[(&str, &str)],
        body: &str,
    ) -> Reply {
        let mut all = vec![
            ("Authorization".into(), self.auth.clone()),
            ("Content-Length".into(), body.len().to_string()),
        ];
        all.extend(
            headers
                .iter()
                .map(|(k, v)| (String::from(*k), String::from(*v))),
        );
        parity::request(&self.address, method, path, &all, Some(body))
    }
}
