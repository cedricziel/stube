//! "A folder was shared with you" (change `notifications-and-outbound`, D13).

use std::collections::BTreeSet;
use std::sync::Arc;

use serde::Deserialize;
use stube_sdk::authz::ObjectRef;
use stube_sdk::events::{DeliveryTx, EventEnvelope, EventHandler, EventSubscriber};
use stube_sdk::jobs::ErrorCode;
use stube_sdk::notify::{NewNotification, NotificationKind, NotifyError, Sentence};
use stube_sdk::{AccountId, BoxFuture, Contributions, GlobalId, HouseholdTx, ModuleCtx, Problem};
use uuid::Uuid;

const KIND: &str = "files.folder-shared";

/// Tells those who can view a folder only because of a new share.
#[derive(Debug)]
struct Shared(crate::jobs::Slot);

/// What `share.created` carries that the notice needs.
#[derive(Deserialize)]
struct ShareCreated {
    object: GlobalId,
    actor: Option<String>,
    #[serde(default)]
    newly_viewing: Vec<String>,
}

/// The id behind `core/account:<uuid>` as events spell an account.
fn account_of(text: &str) -> Option<Uuid> {
    text.rsplit(':').next()?.parse().ok()
}

impl EventHandler for Shared {
    fn handle<'a>(
        &'a self,
        delivery: &'a mut DeliveryTx,
        event: &'a EventEnvelope,
    ) -> BoxFuture<'a, Result<(), ErrorCode>> {
        Box::pin(async move {
            let code = |code| ErrorCode::new(code).unwrap_or(ErrorCode::PANICKED);
            let Ok(share) = serde_json::from_value::<ShareCreated>(event.data.clone()) else {
                return Ok(());
            };
            if share.object.module() != crate::MODULE_ID || share.object.type_name() != "folder" {
                return Ok(());
            }
            let ctx = self.0.get().ok_or_else(|| code("not-ready"))?;
            if !ctx
                .household_modules()
                .is_enabled(event.household, crate::MODULE_ID)
                .await
                .map_err(|_| code("module-state"))?
            {
                return Ok(());
            }
            let tx = delivery.household_tx().ok_or_else(|| code("wrong-scope"))?;
            tell(ctx, tx, &share, event.subject.uuid())
                .await
                .map_err(|error| {
                    tracing::warn!(?error, "share notice not sent");
                    code("share-notice")
                })
        })
    }
}

/// Tells each new viewer who can still view the folder, except the sharer, of share `id`.
async fn tell(
    ctx: &ModuleCtx,
    tx: &mut HouseholdTx,
    share: &ShareCreated,
    id: Uuid,
) -> Result<(), Problem> {
    let account_id = |uuid| AccountId::from_uuid(uuid).map_err(|error| Problem::internal(&error));
    let sharer = share.actor.as_deref().and_then(account_of);
    let folder = ObjectRef::new("files/folder", share.object.uuid());
    let viewers: BTreeSet<Uuid> = ctx
        .authz()?
        .list_subjects(tx, &folder, "view")
        .await?
        .into_iter()
        .filter(|subject| subject.type_name == "core/account")
        .map(|subject| subject.id)
        .collect();
    let notify = ctx.notify().map_err(|error| Problem::internal(&error))?;
    let newly = share.newly_viewing.iter().filter_map(|who| account_of(who));
    for account in newly.filter(|account| Some(*account) != sharer && viewers.contains(account)) {
        let mut notice = NewNotification::new(account_id(account)?, KIND, sentence().write(1))
            .subject(share.object.clone())
            .dedup_key(id.to_string());
        if let Some(sharer) = sharer {
            notice = notice.actor(account_id(sharer)?);
        }
        match notify.send(tx, notice).await {
            Ok(_) | Err(NotifyError::RecipientNotMember) => {}
            Err(NotifyError::ModuleDisabled) => return Ok(()),
            Err(error) => return Err(Problem::internal(&error)),
        }
    }
    Ok(())
}

/// The title, and how Stube says it in German.
fn sentence() -> Sentence {
    Sentence::new("A folder was shared with you")
        .in_language("de", "Ein Ordner wurde mit dir geteilt")
        .in_language("de-x-formal", "Ein Ordner wurde mit Ihnen geteilt")
}

fn kind() -> NotificationKind {
    NotificationKind::new(KIND, "sharing", "Shared with you")
        .category_in("de", "Mit dir geteilt")
        .category_in("de-x-formal", "Mit Ihnen geteilt")
        .sentence(sentence())
}

pub(crate) fn contribute(contributions: &mut Contributions, context: &crate::jobs::Slot) {
    contributions.add(kind());
    contributions.add(EventSubscriber::new(
        KIND,
        ["dev.stube.core.share.created"],
        Arc::new(Shared(Arc::clone(context))),
    ));
}

#[cfg(test)]
mod tests {

    use std::sync::{Mutex, OnceLock};

    use serde_json::json;
    use stube_authz::engine::Engine;
    use stube_db::households::Households;
    use stube_db::migrate::migrate;
    use stube_db::testing::TestDb;
    use stube_db::{Db, ModuleTxSource};
    use stube_sdk::authz::{Authz, SubjectRef, TupleKey, TupleWrite};
    use stube_sdk::ctx::{ModuleCtxBuilder, ModuleMetrics, SharedMetrics};
    use stube_sdk::events::EventId;
    use stube_sdk::notify::{NewNotification, Notify, NotifyError, SendOutcome, SubjectRead};
    use stube_sdk::principal::{Jti, PrincipalKind, Role, Scopes};
    use stube_sdk::scope::{HouseholdTx, TxScope, TxSource};
    use stube_sdk::time::OffsetDateTime;
    use stube_sdk::{AccountId, Capability, GlobalId, HouseholdId, Manifest, Principal};
    use uuid::Uuid;

    use super::*;

    #[derive(Default)]
    struct Inbox(Mutex<Vec<NewNotification>>);

    impl Notify for Inbox {
        fn send<'a>(
            &'a self,
            _: &'a mut HouseholdTx,
            notification: NewNotification,
        ) -> BoxFuture<'a, Result<SendOutcome, NotifyError>> {
            let mut sent = self.0.lock().unwrap();
            let again = sent.iter().any(|old| {
                (old.recipient, &old.dedup_key) == (notification.recipient, &notification.dedup_key)
            });
            if !again {
                sent.push(notification);
            }
            Box::pin(async { Ok(SendOutcome::Suppressed) })
        }

        fn mark_subject_read<'a>(
            &'a self,
            _: &'a mut HouseholdTx,
            _: SubjectRead,
        ) -> BoxFuture<'a, Result<u64, NotifyError>> {
            Box::pin(async { Ok(0) })
        }
    }

    fn engine() -> Engine {
        let core = stube_authz::builtins::builtins();
        let files = crate::authz::types();
        let schema = stube_authz::schema::compile(
            core.iter()
                .map(|def| (stube_sdk::CORE_ID, def))
                .chain(files.iter().map(|def| (crate::MODULE_ID, def))),
        )
        .unwrap();
        Engine::new(Arc::new(schema))
    }

    async fn member(db: &Db, household: HouseholdId) -> Principal {
        let account = AccountId::new();
        let mut tx = db.instance_tx().await.unwrap();
        sqlx::query(
            "INSERT INTO core.accounts (id, kind, username, display_name, created_at) \
             VALUES ($1, 'person', $2, 'Test', now())",
        )
        .bind(account.uuid())
        .bind(format!("u{}", account.uuid().simple()))
        .execute(tx.conn())
        .await
        .unwrap();
        sqlx::query(
            "INSERT INTO core.memberships (household_id, account_id, role, created_at) \
             VALUES ($1, $2, 'member', now())",
        )
        .bind(household)
        .bind(account.uuid())
        .execute(tx.conn())
        .await
        .unwrap();
        tx.commit().await.unwrap();
        let scopes: Scopes = ["core:read", "core:write"].into_iter().collect();
        Principal::mint(PrincipalKind::User, Jti::new("test"), scopes)
            .with_account_id(account)
            .with_household_id(household)
            .with_membership_role(Role::Member)
    }

    fn id(who: &Principal) -> AccountId {
        who.account_id().unwrap()
    }

    fn subject(who: &Principal) -> SubjectRef {
        SubjectRef::new("core/account", id(who).uuid())
    }

    /// Alice's folder in a household with Bob and Carol.
    struct World {
        db: TestDb,
        home: HouseholdId,
        alice: Principal,
        bob: Principal,
        carol: Principal,
        folder: Uuid,
        context: crate::jobs::Slot,
        inbox: Arc<Inbox>,
    }

    impl World {
        async fn new() -> Self {
            let db = TestDb::new().await.unwrap();
            migrate(
                db.db(),
                &[
                    stube_db::core_migrations(),
                    stube_identity::migrations(),
                    stube_authz::migrations(),
                ],
            )
            .await
            .unwrap();
            let home = Households::new(db.db().clone())
                .create("A")
                .await
                .unwrap()
                .id;
            let alice = member(db.db(), home).await;
            let bob = member(db.db(), home).await;
            let carol = member(db.db(), home).await;
            let inbox = Arc::new(Inbox::default());
            let manifest = Manifest::new(crate::MODULE_ID, "0.1.0").capabilities(&[
                Capability::Db,
                Capability::Authz,
                Capability::Notify,
            ]);
            let authz: Arc<dyn Authz> = Arc::new(stube_authz::ModuleAuthz::new(
                Arc::new(engine()),
                crate::MODULE_ID,
            ));
            let metrics = ModuleMetrics::new(crate::MODULE_ID, Arc::new(SharedMetrics::default()));
            let ctx = ModuleCtxBuilder::new(&manifest, json!({}), metrics)
                .tx_source(Arc::new(
                    ModuleTxSource::new(db.db().clone(), crate::MODULE_ID).unwrap(),
                ))
                .service(Capability::Authz, authz)
                .notify(inbox.clone())
                .sealer(Arc::new(stube_testkit::fakes::NoSealer))
                .household_modules(Arc::new(stube_testkit::fakes::AllModulesOn))
                .cursors(Arc::new(stube_testkit::fakes::NoCursors))
                .build()
                .unwrap();
            let context = Arc::new(OnceLock::new());
            context.set(ctx).unwrap();
            let world = Self {
                db,
                home,
                alice,
                bob,
                carol,
                folder: Uuid::now_v7(),
                context,
                inbox,
            };
            world.grant("owner", subject(&world.alice)).await;
            world
        }

        async fn grant(&self, relation: &str, to: SubjectRef) {
            let mut tx = ModuleTxSource::new(self.db.db().clone(), crate::MODULE_ID)
                .unwrap()
                .begin(&TxScope::for_job(self.home, "files.test"))
                .await
                .unwrap();
            let key = TupleKey::new(ObjectRef::new("files/folder", self.folder), relation, to);
            engine()
                .write(&mut tx, &self.alice, &[TupleWrite::permanent(key)], &[])
                .await
                .unwrap();
            tx.commit().await.unwrap();
        }

        /// Delivers the `share.created` of `share`: Alice made it, `newly` gained the folder.
        async fn deliver(&self, share: Uuid, newly: &[&Principal]) {
            let newly: Vec<String> = newly.iter().map(|who| subject(who).to_string()).collect();
            let event = EventEnvelope::new(
                EventId::new(),
                self.home,
                "core",
                "dev.stube.core.share.created",
                GlobalId::from_parts("core", "share", share).unwrap(),
                json!({
                    "object": self.gid(),
                    "actor": subject(&self.alice).to_string(),
                    "newly_viewing": newly,
                }),
                OffsetDateTime::now_utc(),
            );
            let scope = TxScope::for_event(self.home, "shared");
            let tx = ModuleTxSource::new(self.db.db().clone(), crate::MODULE_ID)
                .unwrap()
                .begin(&scope)
                .await
                .unwrap();
            let mut delivery = DeliveryTx::household(tx, scope);
            Shared(Arc::clone(&self.context))
                .handle(&mut delivery, &event)
                .await
                .unwrap();
            delivery.into_household().unwrap().commit().await.unwrap();
        }

        fn gid(&self) -> GlobalId {
            GlobalId::from_parts(crate::MODULE_ID, "folder", self.folder).unwrap()
        }

        fn sent(&self) -> Vec<NewNotification> {
            self.inbox.0.lock().unwrap().clone()
        }

        fn told(&self) -> Vec<AccountId> {
            let mut told: Vec<_> = self.sent().iter().map(|sent| sent.recipient).collect();
            told.sort();
            told
        }
    }

    fn sorted(people: &[&Principal]) -> Vec<AccountId> {
        let mut accounts: Vec<_> = people.iter().map(|who| id(who)).collect();
        accounts.sort();
        accounts
    }

    #[tokio::test]
    async fn share_with_account_notifies_that_account() {
        let world = World::new().await;
        world.grant("viewer", subject(&world.bob)).await;

        world.deliver(Uuid::now_v7(), &[&world.bob]).await;

        assert_eq!(world.told(), sorted(&[&world.bob]));
        let sent = &world.sent()[0];
        assert_eq!(sent.kind, KIND);
        // The title as written is one that the kind knows how to say.
        assert_eq!(
            kind().title_in(sent.title.clone(), "de"),
            "Ein Ordner wurde mit dir geteilt"
        );
        assert_eq!(sent.subject, Some(world.gid()));
        assert_eq!(sent.actor, Some(id(&world.alice)));
    }

    #[tokio::test]
    async fn group_share_notifies_others_not_the_sharer() {
        let world = World::new().await;
        world.grant("viewer", subject(&world.bob)).await;
        world.grant("viewer", subject(&world.carol)).await;

        world
            .deliver(Uuid::now_v7(), &[&world.alice, &world.bob, &world.carol])
            .await;

        assert_eq!(world.told(), sorted(&[&world.bob, &world.carol]));
    }

    #[tokio::test]
    async fn recipient_who_cannot_view_gets_nothing() {
        let world = World::new().await;

        world.deliver(Uuid::now_v7(), &[&world.bob]).await;

        assert_eq!(world.told(), []);
    }

    #[tokio::test]
    async fn household_share_notifies_every_new_viewer() {
        let world = World::new().await;
        world
            .grant(
                "viewer",
                SubjectRef::new("core/household", world.home.uuid()).with_relation("edit"),
            )
            .await;

        world
            .deliver(Uuid::now_v7(), &[&world.bob, &world.carol])
            .await;

        assert_eq!(world.told(), sorted(&[&world.bob, &world.carol]));
    }

    #[tokio::test]
    async fn earlier_viewers_are_not_told() {
        let world = World::new().await;
        world.grant("viewer", subject(&world.bob)).await;
        world.grant("viewer", subject(&world.carol)).await;

        world.deliver(Uuid::now_v7(), &[&world.carol]).await;

        assert_eq!(world.told(), sorted(&[&world.carol]));
    }

    #[tokio::test]
    async fn stored_text_has_no_names() {
        let world = World::new().await;
        world.grant("viewer", subject(&world.bob)).await;

        world.deliver(Uuid::now_v7(), &[&world.bob]).await;

        let sent = &world.sent()[0];
        assert_eq!(sent.title, "A folder was shared with you");
        assert_eq!(sent.body, "");
    }

    #[tokio::test]
    async fn redelivered_event_yields_one_notification() {
        let world = World::new().await;
        world.grant("viewer", subject(&world.bob)).await;
        let share = Uuid::now_v7();

        world.deliver(share, &[&world.bob]).await;
        world.deliver(share, &[&world.bob]).await;

        assert_eq!(world.told(), sorted(&[&world.bob]));
    }
}
