//! Which modules each household has on: instance configuration, household
//! choice and module default.

use stube_db::ModuleTxSource;
use stube_db::household_modules::{HouseholdModulesStore, ModuleAvailability};
use stube_db::households::Households;
use stube_db::testing::TestDb;
use stube_sdk::HouseholdId;
use stube_sdk::household_modules::HouseholdModules;
use stube_sdk::scope::{TxScope, TxSource};

fn available(id: &str, default_enabled: bool, instance_enabled: bool) -> ModuleAvailability {
    ModuleAvailability {
        id: id.into(),
        default_enabled,
        instance_enabled,
    }
}

struct Fixture {
    test_db: TestDb,
    store: HouseholdModulesStore,
    a: HouseholdId,
    b: HouseholdId,
}

async fn fixture() -> Result<Fixture, Box<dyn std::error::Error + Send + Sync>> {
    let test_db = TestDb::migrated().await?;
    let households = Households::new(test_db.db().clone());
    let a = households.create("A").await?.id;
    let b = households.create("B").await?.id;
    let store = HouseholdModulesStore::new(
        test_db.db().clone(),
        [
            available("files", true, true),
            available("photos", false, true),
            available("music", true, false),
        ],
    );
    Ok(Fixture {
        test_db,
        store,
        a,
        b,
    })
}

/// Records `household`'s choice for `module` in a household transaction.
async fn choose(
    fx: &Fixture,
    household: HouseholdId,
    module: &str,
    enabled: bool,
) -> Result<bool, String> {
    let source = ModuleTxSource::new(fx.test_db.db().clone(), "core").map_err(|e| e.to_string())?;
    let problem = |p: stube_sdk::Problem| p.type_uri().to_owned();
    let mut tx = source
        .begin(&TxScope::for_job(household, "test"))
        .await
        .map_err(problem)?;
    let changed = fx
        .store
        .set(&mut tx, module, enabled, None)
        .await
        .map_err(problem)?;
    tx.commit().await.map_err(problem)?;
    Ok(changed)
}

fn set(names: &[&str]) -> std::collections::BTreeSet<String> {
    names.iter().map(ToString::to_string).collect()
}

#[tokio::test]
async fn default_enabled_applies_without_choice() {
    let fx = fixture().await.unwrap();

    assert_eq!(fx.store.enabled_set(fx.a).await.unwrap(), set(&["files"]));
    assert!(fx.store.is_enabled(fx.a, "files").await.unwrap());
    assert!(!fx.store.is_enabled(fx.a, "photos").await.unwrap());
    assert!(!fx.store.is_enabled(fx.a, "unknown").await.unwrap());
}

#[tokio::test]
async fn household_choice_overrides_default() {
    let fx = fixture().await.unwrap();
    // Fill the cache first: a write must invalidate it.
    assert_eq!(fx.store.enabled_set(fx.a).await.unwrap(), set(&["files"]));

    assert!(choose(&fx, fx.a, "photos", true).await.unwrap());
    assert!(choose(&fx, fx.a, "files", false).await.unwrap());
    assert!(
        !choose(&fx, fx.a, "files", false).await.unwrap(),
        "unchanged value"
    );

    assert_eq!(fx.store.enabled_set(fx.a).await.unwrap(), set(&["photos"]));
    assert_eq!(fx.store.enabled_set(fx.b).await.unwrap(), set(&["files"]));
}

#[tokio::test]
async fn instance_disabled_is_off_everywhere() {
    let fx = fixture().await.unwrap();

    let changed = choose(&fx, fx.a, "music", true).await.unwrap();

    assert!(!changed, "the effective value stays off");
    assert!(!fx.store.is_enabled(fx.a, "music").await.unwrap());
    assert!(!fx.store.is_enabled(fx.b, "music").await.unwrap());
}

#[tokio::test]
async fn instance_scope_can_read_choices() {
    let fx = fixture().await.unwrap();
    choose(&fx, fx.a, "photos", true).await.unwrap();
    choose(&fx, fx.b, "files", false).await.unwrap();

    let mut tx = fx.test_db.db().instance_tx().await.unwrap();
    let rows: Vec<(HouseholdId, String, bool)> = sqlx::query_as(
        "SELECT household_id, module_id, enabled FROM core.household_modules ORDER BY 2",
    )
    .fetch_all(tx.conn())
    .await
    .unwrap();
    tx.commit().await.unwrap();

    assert_eq!(
        rows,
        [
            (fx.b, "files".to_owned(), false),
            (fx.a, "photos".to_owned(), true)
        ]
    );
}

#[tokio::test]
async fn unknown_module_choice_is_refused() {
    let fx = fixture().await.unwrap();
    let source = ModuleTxSource::new(fx.test_db.db().clone(), "core").unwrap();
    let mut tx = source.begin(&TxScope::for_job(fx.a, "test")).await.unwrap();

    let problem = fx.store.set(&mut tx, "nope", true, None).await.unwrap_err();

    assert_eq!(problem.type_uri(), "urn:stube:problem:not-found");
}

#[tokio::test]
async fn read_during_an_open_write_does_not_keep_the_old_value() {
    let fx = fixture().await.unwrap();
    let source = ModuleTxSource::new(fx.test_db.db().clone(), "core").unwrap();
    let mut tx = source.begin(&TxScope::for_job(fx.a, "test")).await.unwrap();
    fx.store.set(&mut tx, "files", false, None).await.unwrap();

    // Another request reads (and caches) before the write commits.
    assert!(fx.store.is_enabled(fx.a, "files").await.unwrap());
    fx.store.commit(tx).await.unwrap();

    assert!(!fx.store.is_enabled(fx.a, "files").await.unwrap());
}

#[tokio::test]
async fn concurrent_first_choices_report_one_change() {
    let fx = fixture().await.unwrap();

    let (one, two) = tokio::join!(
        choose(&fx, fx.a, "photos", true),
        choose(&fx, fx.a, "photos", true)
    );

    assert_eq!(
        [one.unwrap(), two.unwrap()].iter().filter(|c| **c).count(),
        1
    );
}

/// Readers compare `updated_at` to see whether a choice was written, so two writes
/// must differ even within one transaction.
#[tokio::test]
async fn every_write_of_a_choice_moves_updated_at() {
    let fx = fixture().await.unwrap();
    let source = ModuleTxSource::new(fx.test_db.db().clone(), "core").unwrap();
    let mut tx = source.begin(&TxScope::for_job(fx.a, "test")).await.unwrap();
    let mut written = Vec::new();
    for enabled in [false, true] {
        fx.store
            .set(&mut tx, "photos", enabled, None)
            .await
            .unwrap();
        let at: String = sqlx::query_scalar(
            "SELECT updated_at::text FROM core.household_modules WHERE module_id = 'photos'",
        )
        .fetch_one(tx.conn())
        .await
        .unwrap();
        written.push(at);
    }

    assert_ne!(written[0], written[1]);
}
