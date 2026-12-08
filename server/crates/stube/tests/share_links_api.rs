//! Share-link idempotency behind the gateway (authorization tasks 11.1 and 11.2): a
//! retried create replays the same token, a retried revoke replays its 204, and
//! neither writes a second row or tuple.

#![expect(clippy::unwrap_used, reason = "tests fail by panicking")]

mod links {
    pub(crate) mod tests {
        use std::collections::HashMap;
        use std::sync::Arc;

        use axum::Router;
        use axum::body::Body;
        use axum::http::{Method, Request, StatusCode, header};
        use http_body_util::BodyExt as _;
        use stube_db::ModuleTxSource;
        use stube_db::households::Households;
        use stube_db::migrate::migrate;
        use stube_db::sealer::{KeyRing, PgSealer};
        use stube_db::testing::TestDb;
        use stube_sdk::LinkTokenIssuer;
        use stube_sdk::authz::AuthzTypeDef;
        use stube_sdk::contributions::collect;
        use stube_sdk::ctx::{ModuleCtxBuilder, ModuleMetrics, SharedMetrics};
        use stube_sdk::db::sqlx;
        use stube_sdk::household_modules::HouseholdModules;
        use stube_sdk::time::{Duration, OffsetDateTime};
        use stube_sdk::{
            AccountId, AppPasswordVerifier, BoxFuture, CORE_ID, Contributions, CoreProblem,
            GlobalId, HouseholdId, Jti, Manifest, Module, ModuleCtx, ModuleError, ModulesConfig,
            ObjectSummary, Principal, PrincipalKind, Problem, Registry, Role, TokenVerifier,
            Validators,
        };
        use tower::ServiceExt as _;
        use uuid::Uuid;

        /// The test module's folder type: the core owns no object types of its own.
        struct Files;

        impl Module for Files {
            fn manifest(&self) -> Manifest {
                Manifest::new("files", "0.1.0").contract("^1")
            }

            fn contribute(&self, contributions: &mut Contributions) -> Result<(), ModuleError> {
                contributions.add(folder_type());
                Ok(())
            }
        }

        fn folder_type() -> AuthzTypeDef {
            use stube_sdk::authz::SubjectType as S;

            AuthzTypeDef::new("folder")
                .relation("parent", [S::type_("files/folder")])
                .structural_relation("parent")
                .relation("owner", [S::ACCOUNT])
                .relation("editor", S::SHAREES)
                .relation("viewer", S::SHAREES_AND_LINK)
                .permission("edit", ["owner", "editor", "parent->edit"])
                .permission("view", ["viewer", "edit", "parent->view"])
                .permission("share", ["owner", "parent->share", "household:manage"])
                .visibility("view")
                .share_role("viewer", "view")
                .share_role("editor", "edit")
        }

        /// An issuer that counts its calls and returns a distinct token each time.
        #[derive(Default)]
        struct FakeIssuer(std::sync::atomic::AtomicUsize);

        impl LinkTokenIssuer for FakeIssuer {
            fn issue<'a>(
                &'a self,
                _: HouseholdId,
                _: &'a GlobalId,
                _: &'a stube_sdk::Scopes,
            ) -> BoxFuture<'a, Result<stube_sdk::IssuedToken, Problem>> {
                Box::pin(async move {
                    let serial = self.0.fetch_add(1, std::sync::atomic::Ordering::SeqCst) + 1;
                    Ok(stube_sdk::IssuedToken::new(
                        format!("token-{serial}"),
                        OffsetDateTime::now_utc() + Duration::minutes(10),
                    ))
                })
            }
        }

        /// The core: the authorization built-ins and its REST routes.
        struct Core(stube_authz::http::ApiHandle);

        impl Module for Core {
            fn manifest(&self) -> Manifest {
                Manifest::new(CORE_ID, "0.1.0")
                    .contract("^1")
                    .capabilities(&[stube_sdk::Capability::Db])
            }

            fn contribute(&self, contributions: &mut Contributions) -> Result<(), ModuleError> {
                stube_authz::builtins::contribute(contributions)?;
                stube_authz::http::contribute(&self.0)(contributions)
            }
        }

        /// Resolves the objects the fixture knows, as the core's resolver would.
        struct Catalog(GlobalId);

        impl stube_authz::shares::ShareObjects for Catalog {
            fn resolve<'a>(
                &'a self,
                _: &'a Principal,
                ids: &'a [GlobalId],
            ) -> BoxFuture<'a, Result<Vec<ObjectSummary>, Problem>> {
                Box::pin(async move {
                    Ok(ids
                        .iter()
                        .filter(|id| *id == &self.0)
                        .map(|id| {
                            ObjectSummary::new(
                                id.clone(),
                                "files/folder",
                                "A folder",
                                "folder",
                                OffsetDateTime::now_utc(),
                                format!("/files/folder/{}", id.uuid()),
                            )
                        })
                        .collect())
                })
            }
        }

        /// Bearer tokens by name.
        #[derive(Clone, Default)]
        struct Tokens(HashMap<&'static str, Principal>);

        impl TokenVerifier for Tokens {
            fn verify<'a>(&'a self, bearer: &'a str) -> BoxFuture<'a, Result<Principal, Problem>> {
                let found = self.0.get(bearer).cloned();
                Box::pin(
                    async move { found.ok_or_else(|| Problem::core(CoreProblem::Unauthenticated)) },
                )
            }
        }

        struct NoPasswords;

        impl AppPasswordVerifier for NoPasswords {
            fn verify<'a>(
                &'a self,
                _: &'a str,
                _: &'a str,
            ) -> BoxFuture<'a, Result<Principal, Problem>> {
                Box::pin(async { Err(Problem::core(CoreProblem::Unauthenticated)) })
            }
        }

        struct Fixture {
            _db: TestDb,
            db: stube_db::Db,
            api: Router,
            object: Uuid,
        }

        /// Household A with Alice (admin) and Bob (member), and one folder Alice owns.
        async fn fixture() -> Fixture {
            let test_db = TestDb::new().await.unwrap();
            let db = test_db.db().clone();
            migrate(
                &db,
                &[
                    stube_db::core_migrations(),
                    stube_identity::migrations(),
                    stube_authz::migrations(),
                    stube_gateway::migrations(),
                    stube_jobs::migrations(),
                ],
            )
            .await
            .unwrap();
            let a = Households::new(db.clone()).create("A").await.unwrap().id;
            let alice = account(&db, "alice").await;
            let bob = account(&db, "bob").await;
            member(&db, a, alice, "admin").await;
            member(&db, a, bob, "member").await;
            let object = Uuid::now_v7();
            owner_tuple(&db, a, object, alice).await;
            let globals = GlobalId::from_parts("files", "folder", object).unwrap();
            let api = api(&db, tokens(a, alice, bob), globals);
            Fixture {
                _db: test_db,
                db,
                api,
                object,
            }
        }

        /// The gateway over the core's routes and the Files type, with `tokens`.
        fn api(db: &stube_db::Db, tokens: Tokens, known: GlobalId) -> Router {
            let db = db.clone();
            let handle = stube_authz::http::ApiHandle::default();
            let issuer = Arc::new(FakeIssuer::default());
            let builtins = stube_authz::builtins::builtins();
            let folder = folder_type();
            let mut definitions: Vec<(&'static str, &AuthzTypeDef)> =
                builtins.iter().map(|def| (CORE_ID, def)).collect();
            definitions.push(("files", &folder));
            let engine = Arc::new(stube_authz::engine::Engine::new(Arc::new(
                stube_authz::schema::compile(definitions).unwrap(),
            )));
            handle.set(
                stube_authz::http::Api::new(engine)
                    .with_objects(Arc::new(Catalog(known)))
                    .with_public_url("https://stube.test".to_owned())
                    .with_db(db.clone())
                    .with_link_issuer(issuer),
            );
            let mut registry = Registry::default();
            registry.provide(stube_sdk::Capability::Db);
            registry.provide(stube_sdk::Capability::Authz);
            registry.provide(stube_sdk::Capability::Blobs);
            registry.provide(stube_sdk::Capability::Events);
            registry.provide(stube_sdk::Capability::Jobs);
            registry
                .register_core(Box::new(Core(handle.clone())))
                .unwrap();
            registry.register(Box::new(Files)).unwrap();
            let order = registry.resolve(&ModulesConfig::default()).unwrap();
            let mut validators = Validators::new();
            stube_gateway::register_validators(&mut validators);
            stube_authz::AuthzTypeValidator::register(&mut validators).unwrap();
            let collected = collect(&order, &validators).unwrap();

            let store = Arc::new(stube_db::household_modules::HouseholdModulesStore::new(
                db.clone(),
                [stube_db::household_modules::ModuleAvailability {
                    id: "files".to_owned(),
                    default_enabled: true,
                    instance_enabled: true,
                }],
            ));
            let modules: Arc<dyn HouseholdModules> = store;
            let (keys, _) = KeyRing::generate(1).unwrap();
            let sealer: Arc<dyn stube_sdk::sealer::Sealer> = Arc::new(PgSealer::new(keys));
            let context = core_context(db.clone(), Arc::clone(&modules), Arc::clone(&sealer));
            let verifiers = stube_gateway::Verifiers::builder()
                .token(Arc::new(tokens))
                .app_password(Arc::new(NoPasswords))
                .build()
                .unwrap();
            let idempotency: Arc<dyn stube_sdk::Idempotency> =
                Arc::new(stube_gateway::PgIdempotency::new(db.clone(), sealer).unwrap());
            stube_gateway::with_error_rendering(
                stube_gateway::RouteTable::build(&collected.contributions)
                    .unwrap()
                    .router(
                        &move |_| context(),
                        &verifiers,
                        &stube_gateway::HouseholdBinding::new(db.clone(), modules),
                        &stube_gateway::RateLimits::new(
                            &stube_gateway::RateLimitConfig::default(),
                            Arc::new(|_, _| Some(std::net::Ipv4Addr::LOCALHOST.into())),
                        ),
                        &idempotency,
                    ),
            )
        }

        /// The context the core's routes run in.
        fn core_context(
            db: stube_db::Db,
            modules: Arc<dyn HouseholdModules>,
            sealer: Arc<dyn stube_sdk::sealer::Sealer>,
        ) -> impl Fn() -> ModuleCtx {
            move || {
                let manifest = Manifest::new(CORE_ID, "0.1.0")
                    .contract("^1")
                    .capabilities(&[stube_sdk::Capability::Db]);
                ModuleCtxBuilder::new(
                    &manifest,
                    serde_json::Value::Null,
                    ModuleMetrics::new(CORE_ID, Arc::new(SharedMetrics::default())),
                )
                .tx_source(Arc::new(ModuleTxSource::new(db.clone(), CORE_ID).unwrap()))
                .sealer(Arc::clone(&sealer))
                .household_modules(Arc::clone(&modules))
                .cursors(Arc::new(stube_gateway::SealedCursors::new(Arc::clone(
                    &sealer,
                ))))
                .build()
                .unwrap()
            }
        }

        fn tokens(a: HouseholdId, alice: AccountId, bob: AccountId) -> Tokens {
            let user = |account: AccountId, role: Role| {
                Principal::mint(
                    PrincipalKind::User,
                    Jti::new(format!("{account}-{role:?}")),
                    ["core:read", "core:write"].into_iter().collect(),
                )
                .with_account_id(account)
                .with_household_id(a)
                .with_membership_role(role)
            };
            Tokens(HashMap::from([
                ("alice", user(alice, Role::Admin)),
                ("bob", user(bob, Role::Member)),
            ]))
        }

        async fn account(db: &stube_db::Db, username: &str) -> AccountId {
            let id = AccountId::new();
            let mut tx = db.instance_tx().await.unwrap();
            sqlx::query(
                "INSERT INTO core.accounts (id, kind, username, display_name, created_at) \
                 VALUES ($1, 'person', $2, $2, now())",
            )
            .bind(id)
            .bind(username)
            .execute(tx.conn())
            .await
            .unwrap();
            tx.commit().await.unwrap();
            id
        }

        async fn member(db: &stube_db::Db, h: HouseholdId, account: AccountId, role: &str) {
            let mut tx = db.instance_tx().await.unwrap();
            sqlx::query(
                "INSERT INTO core.memberships (household_id, account_id, role, created_at) \
                 VALUES ($1, $2, $3, now())",
            )
            .bind(h)
            .bind(account)
            .bind(role)
            .execute(tx.conn())
            .await
            .unwrap();
            tx.commit().await.unwrap();
        }

        /// Gives Alice `owner` on the folder, so she may share with any role.
        async fn owner_tuple(db: &stube_db::Db, h: HouseholdId, object: Uuid, alice: AccountId) {
            let mut tx = db.instance_tx().await.unwrap();
            sqlx::query(
                "INSERT INTO core.authz_tuples \
                   (id, household_id, object_type, object_id, relation, subject_type, \
                    subject_id, created_at) \
                 VALUES ($1, $2, 'files/folder', $3, 'owner', 'core/account', $4, now())",
            )
            .bind(Uuid::now_v7())
            .bind(h)
            .bind(object)
            .bind(alice)
            .execute(tx.conn())
            .await
            .unwrap();
            tx.commit().await.unwrap();
        }

        async fn send(
            fixture: &Fixture,
            method: Method,
            path: &str,
            key: Option<&str>,
            body: Option<String>,
        ) -> (StatusCode, String) {
            send_as(fixture, true, method, path, key, body).await
        }

        /// Sends with `Authorization` when `authenticated`; redemption is anonymous.
        async fn send_as(
            fixture: &Fixture,
            authenticated: bool,
            method: Method,
            path: &str,
            key: Option<&str>,
            body: Option<String>,
        ) -> (StatusCode, String) {
            let mut request = Request::builder().method(method).uri(path);
            if authenticated {
                request = request.header(header::AUTHORIZATION, "Bearer alice");
            }
            if let Some(key) = key {
                request = request.header("Idempotency-Key", format!("\"{key}\""));
            }
            if body.is_some() {
                request = request.header(header::CONTENT_TYPE, "application/json");
            }
            let body = body.map_or_else(Body::empty, Body::from);
            let response = fixture
                .api
                .clone()
                .oneshot(request.body(body).unwrap())
                .await
                .unwrap();
            let status = response.status();
            let bytes = response.into_body().collect().await.unwrap().to_bytes();
            (status, String::from_utf8_lossy(&bytes).into_owned())
        }

        #[tokio::test]
        async fn retried_create_with_same_key_returns_same_token() {
            let fx = fixture().await;
            let object = GlobalId::from_parts("files", "folder", fx.object).unwrap();
            let body = serde_json::json!({
                "object": object.to_string(),
                "role": "viewer",
            })
            .to_string();

            let (first, first_body) = send(
                &fx,
                Method::POST,
                "/api/v1/share-links",
                Some("create"),
                Some(body.clone()),
            )
            .await;
            let (second, second_body) = send(
                &fx,
                Method::POST,
                "/api/v1/share-links",
                Some("create"),
                Some(body),
            )
            .await;

            assert_eq!(first, StatusCode::CREATED, "{first_body}");
            assert_eq!(second, StatusCode::CREATED, "{second_body}");
            let first: serde_json::Value = serde_json::from_str(&first_body).unwrap();
            let second: serde_json::Value = serde_json::from_str(&second_body).unwrap();
            assert_eq!(
                first["token"], second["token"],
                "the replay keeps the token"
            );
            assert_eq!(first["id"], second["id"]);
            assert!(
                first["url"]
                    .as_str()
                    .unwrap()
                    .ends_with(&format!("#{}", first["token"].as_str().unwrap()))
            );
            let mut tx = fx.db.instance_tx().await.unwrap();
            let rows: i64 = sqlx::query_scalar("SELECT count(*) FROM core.share_links")
                .fetch_one(tx.conn())
                .await
                .unwrap();
            assert_eq!(rows, 1, "one link exists");
            tx.commit().await.unwrap();
        }

        #[tokio::test]
        async fn idempotency_key_ignored_on_redeem() {
            let fx = fixture().await;
            let object = GlobalId::from_parts("files", "folder", fx.object).unwrap();
            let body = serde_json::json!({
                "object": object.to_string(),
                "role": "viewer",
            })
            .to_string();
            let (created, created_body) =
                send(&fx, Method::POST, "/api/v1/share-links", None, Some(body)).await;
            assert_eq!(created, StatusCode::CREATED, "{created_body}");
            let created: serde_json::Value = serde_json::from_str(&created_body).unwrap();
            let token = created["token"].as_str().unwrap();

            let redeem = serde_json::json!({ "token": token }).to_string();
            let (first, first_body) = send_as(
                &fx,
                false,
                Method::POST,
                "/api/v1/share-links/redeem",
                Some("redeem"),
                Some(redeem.clone()),
            )
            .await;
            let (second, second_body) = send_as(
                &fx,
                false,
                Method::POST,
                "/api/v1/share-links/redeem",
                Some("redeem"),
                Some(redeem),
            )
            .await;

            assert_eq!(first, StatusCode::OK, "{first_body}");
            assert_eq!(second, StatusCode::OK, "{second_body}");
            let first: serde_json::Value = serde_json::from_str(&first_body).unwrap();
            let second: serde_json::Value = serde_json::from_str(&second_body).unwrap();
            assert_ne!(
                first["access_token"], second["access_token"],
                "an Idempotency-Key must not replay a redemption"
            );
        }

        #[tokio::test]
        async fn retried_revoke_with_same_key_replays_204() {
            let fx = fixture().await;
            let object = GlobalId::from_parts("files", "folder", fx.object).unwrap();
            let body = serde_json::json!({
                "object": object.to_string(),
                "role": "viewer",
            })
            .to_string();
            let (created, created_body) =
                send(&fx, Method::POST, "/api/v1/share-links", None, Some(body)).await;
            assert_eq!(created, StatusCode::CREATED, "{created_body}");
            let created: serde_json::Value = serde_json::from_str(&created_body).unwrap();
            let id = created["id"].as_str().unwrap();

            let (first, first_body) = send(
                &fx,
                Method::DELETE,
                &format!("/api/v1/share-links/{id}"),
                Some("revoke"),
                None,
            )
            .await;
            let (second, second_body) = send(
                &fx,
                Method::DELETE,
                &format!("/api/v1/share-links/{id}"),
                Some("revoke"),
                None,
            )
            .await;

            assert_eq!(first, StatusCode::NO_CONTENT, "{first_body}");
            assert_eq!(second, StatusCode::NO_CONTENT, "{second_body}");
            let mut tx = fx.db.instance_tx().await.unwrap();
            let revoked: Option<OffsetDateTime> =
                sqlx::query_scalar("SELECT revoked_at FROM core.share_links")
                    .fetch_one(tx.conn())
                    .await
                    .unwrap();
            assert!(revoked.is_some());
            tx.commit().await.unwrap();
        }
    }
}
