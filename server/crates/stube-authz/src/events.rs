//! The `CloudEvents` of sharing (authorization design D16), written to the outbox in the
//! transaction that changes the share, so an event exists exactly when its change does.
//! Removing an object takes its shares with it and says nothing here; the object's own
//! events do.

use std::sync::Arc;

use stube_sdk::events::{Events, NewEvent};
use stube_sdk::scope::HouseholdTx;
use stube_sdk::{GlobalId, Problem};
use uuid::Uuid;

use crate::shares::Audience;

/// A share was granted.
pub const SHARE_CREATED: &str = "dev.stube.core.share.created";
/// A share's role or expiry changed.
pub const SHARE_UPDATED: &str = "dev.stube.core.share.updated";
/// A share was removed.
pub const SHARE_DELETED: &str = "dev.stube.core.share.deleted";

/// A member left a share with the household: the share stands, and grants them nothing.
pub const SHARE_LEFT: &str = "dev.stube.core.share.left";

/// The data of a share event: the share as it is after the change, or was before its
/// removal.
#[derive(Debug, serde::Serialize)]
pub(crate) struct Share {
    pub(crate) object: String,
    pub(crate) subject: String,
    pub(crate) audience: Option<Audience>,
    pub(crate) role: String,
    pub(crate) expires_at: Option<String>,
    /// Who made a new share; only `share.created` carries it.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) actor: Option<String>,
    /// The accounts that gained `view` through a new share; only `share.created`
    /// carries it. Server-side: share events are not client-visible.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) newly_viewing: Option<Vec<String>>,
}

/// Publishes `share`, whose tuple is `id`, as `type_` in `tx`.
///
/// # Errors
///
/// `internal` when the outbox refuses it, so the change does not commit without it.
pub(crate) async fn publish(
    events: Option<&Arc<dyn Events>>,
    tx: &mut HouseholdTx,
    type_: &str,
    id: Uuid,
    share: &Share,
) -> Result<(), Problem> {
    let Some(events) = events else {
        return Ok(());
    };
    let subject = GlobalId::from_parts(stube_sdk::CORE_ID, "share", id)
        .map_err(|error| Problem::internal(&error))?;
    let data = serde_json::to_string(share).map_err(|error| Problem::internal(&error))?;
    events
        .publish(tx, NewEvent::new(type_, subject, data))
        .await
        .map_err(|error| Problem::internal(&error))?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use std::sync::{Arc, Mutex};

    use stube_sdk::events::{EventError, EventId, Events, NewEvent};
    use stube_sdk::scope::HouseholdTx;
    use stube_sdk::{BoxFuture, TxScope};

    use super::{SHARE_CREATED, SHARE_DELETED, SHARE_UPDATED};
    use crate::http::{Api, ApiHandle};
    use crate::shares::tests::{Catalog, account, engine, folder, owner, request};
    use crate::shares::{ShareUpdate, create, revoke, update};
    use crate::test_support::{Fixture, context};

    /// An outbox that records what it is given, or refuses everything.
    #[derive(Default)]
    struct Outbox {
        published: Mutex<Vec<NewEvent>>,
        refuse: bool,
    }

    impl Outbox {
        fn published(&self) -> Vec<(String, String, serde_json::Value)> {
            self.published
                .lock()
                .unwrap()
                .iter()
                .map(|event| {
                    (
                        event.type_.clone(),
                        event.subject.to_string(),
                        serde_json::from_str(&event.data).unwrap(),
                    )
                })
                .collect()
        }
    }

    impl Events for Outbox {
        fn publish<'a>(
            &'a self,
            _: &'a mut HouseholdTx,
            event: NewEvent,
        ) -> BoxFuture<'a, Result<EventId, EventError>> {
            Box::pin(async move {
                if self.refuse {
                    return Err(EventError::Internal);
                }
                self.published.lock().unwrap().push(event);
                Ok(EventId::new())
            })
        }

        fn lanes_passed<'a>(
            &'a self,
            _: &'a TxScope,
            _: EventId,
        ) -> BoxFuture<'a, Result<bool, EventError>> {
            Box::pin(async { Ok(true) })
        }
    }

    fn api(outbox: &Arc<Outbox>, catalog: Catalog) -> ApiHandle {
        let handle = ApiHandle::default();
        let outbox: Arc<Outbox> = Arc::clone(outbox);
        handle.set(
            Api::new(engine())
                .with_objects(Arc::new(catalog))
                .with_events(outbox),
        );
        handle
    }

    #[tokio::test]
    async fn share_created_event_commits_with_share() {
        let fx = Fixture::new().await;
        let h = fx.household("H").await;
        let f = folder();
        let owner = owner(&fx, h, &f).await;
        let bob = fx.member(h, "member").await;
        let ctx = context(&fx, &[]);
        let share = request(&f, &account(&bob), "viewer");

        // An outbox that refuses the event takes the share down with it.
        let refusing = Arc::new(Outbox {
            refuse: true,
            ..Outbox::default()
        });
        let handle = api(&refusing, Catalog::knowing(&[&f]));
        create(&ctx, handle.get().unwrap(), &owner, &share)
            .await
            .unwrap_err();
        let mut tx = fx.tx(h).await;
        assert!(!engine().check(&mut tx, &bob, "view", &f).await.unwrap());
        tx.rollback().await.unwrap();

        let outbox = Arc::new(Outbox::default());
        let handle = api(&outbox, Catalog::knowing(&[&f]));
        let made = create(&ctx, handle.get().unwrap(), &owner, &share)
            .await
            .unwrap();
        // Sharing the same again changes nothing and says nothing.
        create(&ctx, handle.get().unwrap(), &owner, &share)
            .await
            .unwrap();

        assert_eq!(
            outbox.published(),
            [(
                SHARE_CREATED.to_owned(),
                made.id.clone(),
                serde_json::json!({
                    "object": f.to_string(),
                    "subject": account(&bob),
                    "audience": null,
                    "role": "viewer",
                    "expires_at": null,
                    "actor": account(&owner),
                    "newly_viewing": [account(&bob)],
                }),
            )]
        );
    }

    #[tokio::test]
    async fn denied_share_emits_nothing() {
        let fx = Fixture::new().await;
        let h = fx.household("H").await;
        let f = folder();
        let _owner = owner(&fx, h, &f).await;
        let mallory = fx.member(h, "member").await;
        let bob = fx.member(h, "member").await;
        let ctx = context(&fx, &[]);
        let outbox = Arc::new(Outbox::default());
        let handle = api(&outbox, Catalog::knowing(&[&f]));

        create(
            &ctx,
            handle.get().unwrap(),
            &mallory,
            &request(&f, &account(&bob), "viewer"),
        )
        .await
        .unwrap_err();

        assert_eq!(outbox.published(), []);
    }

    #[tokio::test]
    async fn role_change_emits_share_updated() {
        let fx = Fixture::new().await;
        let h = fx.household("H").await;
        let f = folder();
        let owner = owner(&fx, h, &f).await;
        let bob = fx.member(h, "member").await;
        let ctx = context(&fx, &[]);
        let outbox = Arc::new(Outbox::default());
        let handle = api(&outbox, Catalog::knowing(&[&f]));
        let api = handle.get().unwrap();
        let made = create(&ctx, api, &owner, &request(&f, &account(&bob), "viewer"))
            .await
            .unwrap();

        create(&ctx, api, &owner, &request(&f, &account(&bob), "editor"))
            .await
            .unwrap();
        revoke(&ctx, api, &owner, &made.id).await.unwrap();

        let changes: Vec<_> = outbox
            .published()
            .into_iter()
            .map(|(type_, subject, data)| (type_, subject, data["role"].clone()))
            .collect();
        assert_eq!(
            changes,
            [
                (SHARE_CREATED.to_owned(), made.id.clone(), "viewer".into()),
                (SHARE_UPDATED.to_owned(), made.id.clone(), "editor".into()),
                (SHARE_DELETED.to_owned(), made.id.clone(), "editor".into()),
            ]
        );
    }

    #[tokio::test]
    async fn a_changed_share_emits_share_updated_once() {
        let fx = Fixture::new().await;
        let h = fx.household("H").await;
        let f = folder();
        let owner = owner(&fx, h, &f).await;
        let bob = fx.member(h, "member").await;
        let ctx = context(&fx, &[]);
        let outbox = Arc::new(Outbox::default());
        let handle = api(&outbox, Catalog::knowing(&[&f]));
        let api = handle.get().unwrap();
        let made = create(&ctx, api, &owner, &request(&f, &account(&bob), "viewer"))
            .await
            .unwrap();
        let editor = ShareUpdate {
            role: Some("editor".to_owned()),
            ..ShareUpdate::default()
        };
        let any = crate::shares::tests::if_match("*").await;

        // The second changes nothing, so it says nothing.
        for _ in 0..2 {
            update(&ctx, api, &owner, &made.id, &any, &editor)
                .await
                .unwrap();
        }

        assert_eq!(
            outbox.published()[1..],
            [(
                SHARE_UPDATED.to_owned(),
                made.id,
                serde_json::json!({
                    "object": f.to_string(),
                    "subject": account(&bob),
                    "audience": null,
                    "role": "editor",
                    "expires_at": null,
                }),
            )]
        );
    }
}
