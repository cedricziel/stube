//! `core.settings`: defaults, stored values and invalid stored values (design D16).

use serde_json::json;
use stube_db::ModuleTxSource;
use stube_db::households::Households;
use stube_db::settings::SettingsStore;
use stube_db::testing::TestDb;
use stube_sdk::scope::{TxScope, TxSource};
use stube_sdk::settings::{CompiledSettings, SettingsSchema};
use stube_sdk::{AccountId, HouseholdId};

struct Fixture {
    _test_db: TestDb,
    source: ModuleTxSource,
    store: SettingsStore,
    household: HouseholdId,
    account: AccountId,
}

async fn fixture() -> Result<Fixture, Box<dyn std::error::Error + Send + Sync>> {
    let test_db = TestDb::migrated().await?;
    let db = test_db.db().clone();
    let household = Households::new(db.clone()).create("A").await?.id;
    let compiled = CompiledSettings::compile("calendar", &calendar())?;
    Ok(Fixture {
        source: ModuleTxSource::core(db),
        store: SettingsStore::new([("calendar".to_owned(), compiled)]),
        _test_db: test_db,
        household,
        account: AccountId::new(),
    })
}

fn calendar() -> SettingsSchema {
    SettingsSchema::new(
        json!({
            "type": "object",
            "properties": {
                "default_view": {
                    "type": "string",
                    "enum": ["day", "week", "month"],
                    "default": "month"
                },
                "week_start": {
                    "type": "string",
                    "enum": ["monday", "sunday"],
                    "default": "monday"
                }
            }
        }),
        json!({
            "type": "object",
            "properties": {
                "default_view": {
                    "type": "string",
                    "enum": ["day", "week", "month"],
                    "default": "day"
                },
                "time_zone": {"type": "string", "default": "UTC"}
            }
        }),
    )
}

fn scope(household: HouseholdId) -> TxScope {
    TxScope::for_job(household, "test")
}

#[tokio::test]
async fn defaults_fill_missing_keys() {
    let fx = fixture().await.unwrap();
    let mut tx = fx.source.begin(&scope(fx.household)).await.unwrap();

    let defaults = fx
        .store
        .effective(&mut tx, "calendar", Some(fx.account))
        .await
        .unwrap();

    assert_eq!(
        defaults.household,
        json!({"default_view": "month", "week_start": "monday"})
    );
    assert_eq!(
        defaults.account,
        json!({"default_view": "day", "time_zone": "UTC"})
    );

    // Store one key per scope; the others still come from the schema.
    fx.store
        .patch_household(&mut tx, "calendar", &json!({"week_start": "sunday"}), None)
        .await
        .unwrap();
    let patched = fx
        .store
        .patch_account(
            &mut tx,
            "calendar",
            fx.account,
            &json!({"default_view": "week"}),
            Some(fx.account),
        )
        .await
        .unwrap();
    tx.commit().await.unwrap();

    assert_eq!(
        patched.household,
        json!({"default_view": "month", "week_start": "sunday"})
    );
    assert_eq!(
        patched.account,
        json!({"default_view": "week", "time_zone": "UTC"})
    );
}

#[tokio::test]
async fn invalid_stored_value_falls_back_to_default() {
    let fx = fixture().await.unwrap();
    let mut tx = fx.source.begin(&scope(fx.household)).await.unwrap();
    sqlx::query(
        "INSERT INTO core.settings (household_id, module_id, account_id, value) \
         VALUES ($1, 'calendar', NULL, $2)",
    )
    .bind(fx.household)
    .bind(json!({"week_start": "Funday"}))
    .execute(tx.conn())
    .await
    .unwrap();

    let effective = fx.store.effective(&mut tx, "calendar", None).await.unwrap();
    tx.commit().await.unwrap();

    assert_eq!(
        effective.household,
        json!({"default_view": "month", "week_start": "monday"})
    );
}
