//! The binary's `/api` verifier rejects a link token as soon as the link is
//! revoked (identity task 25.1).

#![expect(clippy::unwrap_used, reason = "tests fail by panicking")]

mod auth {
    pub(crate) mod tests {
        use std::sync::{Arc, Mutex};

        use stube_db::households::Households;
        use stube_db::migrate::migrate;
        use stube_db::sealer::{KeyRing, PgSealer};
        use stube_db::testing::TestDb;
        use stube_identity::clock::{Clock, SystemClock};
        use stube_identity::tokens::keys::SigningKeys;
        use stube_identity::tokens::verify::{Resource, TokenVerifiers};
        use stube_sdk::{
            BoxFuture, GlobalId, LinkLookup, LinkState, LinkTokenIssuer, Problem, Scopes,
        };
        use uuid::Uuid;

        #[derive(Clone, Default)]
        struct FakeLinks(Arc<Mutex<Option<LinkState>>>);

        impl FakeLinks {
            fn live(household: stube_sdk::HouseholdId) -> Self {
                Self(Arc::new(Mutex::new(Some(LinkState::new(
                    household,
                    false,
                    None,
                    ["files:read"].into_iter().collect(),
                )))))
            }

            fn revoke(&self) {
                let mut state = self.0.lock().unwrap();
                if let Some(state) = state.as_mut() {
                    state.revoked = true;
                }
            }
        }

        impl LinkLookup for FakeLinks {
            fn lookup<'a>(
                &'a self,
                _: &'a GlobalId,
            ) -> BoxFuture<'a, Result<Option<LinkState>, Problem>> {
                Box::pin(async move { Ok(self.0.lock().unwrap().clone()) })
            }
        }

        #[tokio::test]
        async fn revoked_link_token_is_401_on_next_request() {
            let test_db = TestDb::new().await.unwrap();
            let db = test_db.db().clone();
            migrate(
                &db,
                &[stube_db::core_migrations(), stube_identity::migrations()],
            )
            .await
            .unwrap();
            let household = Households::new(db.clone()).create("Home").await.unwrap().id;
            let (keys, _) = KeyRing::generate(1).unwrap();
            let sealer: Arc<dyn stube_sdk::sealer::Sealer> = Arc::new(PgSealer::new(keys));
            let clock: Arc<dyn Clock> = Arc::new(SystemClock);
            let signing = SigningKeys::new(db.clone(), sealer, Arc::clone(&clock));
            signing.rotate().await.unwrap();
            let links = FakeLinks::live(household);
            let verifiers =
                TokenVerifiers::new(db, signing, &"https://home.example".parse().unwrap(), clock);
            verifiers.attach_link_lookup(Arc::new(links.clone()));
            let link = GlobalId::from_parts("core", "link", Uuid::now_v7()).unwrap();
            let scopes: Scopes = ["files:read"].into_iter().collect();
            let issued = verifiers.issue(household, &link, &scopes).await.unwrap();

            assert!(
                verifiers
                    .verifier(Resource::Api)
                    .verify(&issued.access_token)
                    .await
                    .is_ok()
            );
            links.revoke();
            let problem = verifiers
                .verifier(Resource::Api)
                .verify(&issued.access_token)
                .await
                .unwrap_err();
            assert_eq!(problem.status(), axum::http::StatusCode::UNAUTHORIZED);
        }
    }
}
