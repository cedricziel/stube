//! `/api/v1/admin/households`: a server admin sees the households by name.

pub mod common;

use common::Fixture;
use common::api::instance_admin;
use http::StatusCode;
use serde_json::json;
use stube_db::households::Households;
use stube_sdk::Role;

const HOUSEHOLDS: &str = "/admin/households";

#[tokio::test]
async fn a_server_admin_sees_every_household_by_name_and_nothing_else() {
    let f = Fixture::new().await;
    let api = f.api().await;
    let ada = instance_admin(&f, "ada", true).await;
    let home = f.household("Home").await;
    let lake = f.household("Lake house").await;
    let gone = f.household("Gone").await;
    Households::new(f.db().clone())
        .soft_delete(gone)
        .await
        .unwrap();

    let list = api.get(&ada, HOUSEHOLDS).await;

    assert_eq!(list.status, StatusCode::OK, "{}", list.text);
    assert_eq!(
        list.body["items"],
        json!([
            {"id": home.to_string(), "name": "Home"},
            {"id": lake.to_string(), "name": "Lake house"},
        ])
    );
}

#[tokio::test]
async fn only_a_server_admin_sees_the_households() {
    let f = Fixture::new().await;
    let api = f.api().await;
    let ada = instance_admin(&f, "ada", true).await;
    let home = f.household("Home").await;
    let olga = f.account("olga").await;
    f.member(home, olga, "owner").await;
    let account = ada.account_id().unwrap();
    f.member(home, account, "admin").await;
    let scopes = ["openid", "core:read", "core:write", "core:admin"];

    for (who, refused) in [
        (
            "a household owner",
            f.principal(olga, Some((home, Role::Owner)), &scopes),
        ),
        (
            "a server admin's household token",
            f.principal(account, Some((home, Role::Admin)), &scopes),
        ),
        (
            "an account that lost the flag",
            instance_admin(&f, "fred", false).await,
        ),
    ] {
        let answer = api.get(&refused, HOUSEHOLDS).await;
        assert_eq!(answer.status, StatusCode::FORBIDDEN, "{who}");
        assert_eq!(answer.problem(), "urn:stube:problem:forbidden", "{who}");
        assert!(!answer.text.contains("Home"), "{who}: {}", answer.text);
    }
}
