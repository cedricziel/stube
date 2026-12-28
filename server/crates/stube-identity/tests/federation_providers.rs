//! Upstream sign-in providers: the issuer must serve a discovery document
//! naming it, and the client secret is stored sealed.

#![expect(
    clippy::unwrap_used,
    reason = "test helpers outside #[test] functions fail loudly on setup errors"
)]

pub mod common;

use common::Fixture;
use common::upstream::{MockUpstream, UPSTREAM_ISSUER, UPSTREAM_SECRET, new_provider};
use serde_json::json;
use stube_identity::federation::DiscoveryError;
use stube_identity::federation::providers::{NewProvider, ProviderChange, ProviderError};
use uuid::Uuid;

/// Spoils one field of a provider.
type Spoil = fn(&mut NewProvider);

async fn sealed_secret(f: &Fixture, id: Uuid) -> Option<Vec<u8>> {
    let mut tx = f.db().instance_tx().await.unwrap();
    sqlx::query_scalar("SELECT client_secret_sealed FROM core.identity_providers WHERE id = $1")
        .bind(id)
        .fetch_one(tx.conn())
        .await
        .unwrap()
}

#[tokio::test]
async fn issuer_mismatch_rejected() {
    let f = Fixture::new().await;
    let upstream = MockUpstream::new();
    let providers = f.providers(&upstream);

    // Another issuer, a trailing slash included.
    for named in ["https://evil.example", &format!("{UPSTREAM_ISSUER}/")] {
        upstream.serve_discovery(UPSTREAM_ISSUER, &json!({ "issuer": named }));
        assert!(matches!(
            providers.create(new_provider()).await,
            Err(ProviderError::Discovery(DiscoveryError::IssuerMismatch(found))) if found == named
        ));
    }
    // An endpoint the browser or the server would reach in the clear.
    upstream.serve_discovery(
        UPSTREAM_ISSUER,
        &json!({ "token_endpoint": "http://idm.example/token" }),
    );
    assert!(matches!(
        providers.create(new_provider()).await,
        Err(ProviderError::Discovery(DiscoveryError::Invalid(_)))
    ));
    let elsewhere = NewProvider {
        issuer: "https://missing.example".into(),
        ..new_provider()
    };
    assert!(matches!(
        providers.create(elsewhere).await,
        Err(ProviderError::Discovery(DiscoveryError::Fetch(_)))
    ));
    assert_eq!(providers.list().await.unwrap(), Vec::new());
}

#[tokio::test]
async fn client_secret_is_sealed_and_only_replaced_on_request() {
    let f = Fixture::new().await;
    let upstream = MockUpstream::new();
    let providers = f.providers(&upstream);
    let added = providers.create(new_provider()).await.unwrap();
    assert!(added.has_client_secret);
    let sealed = sealed_secret(&f, added.id).await.unwrap();
    assert!(
        !sealed
            .windows(UPSTREAM_SECRET.len())
            .any(|w| w == UPSTREAM_SECRET.as_bytes())
    );

    let renamed = providers
        .update(
            added.id,
            ProviderChange {
                display_name: Some("Family login".into()),
                enabled: Some(false),
                ..ProviderChange::default()
            },
        )
        .await
        .unwrap();
    assert_eq!(renamed.display_name, "Family login");
    assert!(!renamed.enabled);
    assert_eq!(sealed_secret(&f, added.id).await.unwrap(), sealed);

    let public = providers
        .update(
            added.id,
            ProviderChange {
                client_secret: Some(None),
                ..ProviderChange::default()
            },
        )
        .await
        .unwrap();
    assert!(!public.has_client_secret);
    assert_eq!(sealed_secret(&f, added.id).await, None);
}

#[tokio::test]
async fn unusable_fields_name_their_pointer() {
    let f = Fixture::new().await;
    let upstream = MockUpstream::new();
    let providers = f.providers(&upstream);
    let cases: [(&str, Spoil); 6] = [
        ("/slug", |p| p.slug = "Not A Slug".into()),
        ("/display_name", |p| p.display_name = "  ".into()),
        ("/issuer", |p| p.issuer = "http://idm.example".into()),
        ("/client_id", |p| p.settings.client_id = String::new()),
        ("/scopes", |p| p.settings.scopes = vec!["profile".into()]),
        ("/client_secret", |p| {
            p.settings.client_secret = Some(String::new().into());
        }),
    ];
    for (expected, change) in cases {
        let mut new = new_provider();
        change(&mut new);
        assert!(
            matches!(
                providers.create(new).await,
                Err(ProviderError::Validation { pointer, .. }) if pointer == expected
            ),
            "{expected}"
        );
    }
}

#[tokio::test]
async fn slug_and_issuer_are_unique_and_a_linked_provider_stays() {
    let f = Fixture::new().await;
    let upstream = MockUpstream::new();
    let providers = f.providers(&upstream);
    let added = f.kanidm(&upstream).await;
    assert!(matches!(
        providers.create(new_provider()).await,
        Err(ProviderError::SlugTaken)
    ));
    let mut twin = new_provider();
    twin.slug = "twin".into();
    assert!(matches!(
        providers.create(twin).await,
        Err(ProviderError::IssuerTaken)
    ));

    let account = f.account("alice").await;
    let mut tx = f.db().instance_tx().await.unwrap();
    sqlx::query(
        "INSERT INTO core.federated_identities (id, account_id, provider_id, iss, sub, linked_at) \
         VALUES ($1, $2, $3, $4, 'alice', now())",
    )
    .bind(Uuid::now_v7())
    .bind(account)
    .bind(added.id)
    .bind(UPSTREAM_ISSUER)
    .execute(tx.conn())
    .await
    .unwrap();
    tx.commit().await.unwrap();
    assert!(matches!(
        providers.delete(added.id).await,
        Err(ProviderError::InUse)
    ));

    let mut tx = f.db().instance_tx().await.unwrap();
    sqlx::query("DELETE FROM core.federated_identities")
        .execute(tx.conn())
        .await
        .unwrap();
    tx.commit().await.unwrap();
    providers.delete(added.id).await.unwrap();
    assert!(matches!(
        providers.get(added.id).await,
        Err(ProviderError::NotFound)
    ));
}
