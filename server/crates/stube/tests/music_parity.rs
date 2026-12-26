//! Browse one synthetic library over HTTP and MCP with the same account.
#![cfg(all(feature = "files", feature = "music"))]
#![expect(clippy::unwrap_used, reason = "fixture failures abort the test")]

#[path = "common/inprocess.rs"]
mod inprocess;
#[path = "common/net.rs"]
mod net;
#[path = "parity/mod.rs"]
mod parity;

use parity::Fixture;
use serde_json::json;
use std::sync::Arc;
use stube_authz::engine::Engine;
use stube_db::ModuleTxSource;
use stube_sdk::authz::{ObjectRef, SubjectRef, TupleKey, TupleWrite};
use stube_sdk::db::sqlx;
use stube_sdk::principal::{Jti, PrincipalKind, Role};
use stube_sdk::scope::{TxScope, TxSource as _};
use stube_sdk::{CORE_ID, Principal};
use uuid::Uuid;

async fn seed(f: &Fixture) -> (Engine, Principal, TupleKey, [Uuid; 3]) {
    let core = stube_authz::builtins::builtins();
    let files = stube_files::authz::types();
    let music = stube_music::authz::types();
    let schema = stube_authz::schema::compile(
        core.iter()
            .map(|def| (CORE_ID, def))
            .chain(files.iter().map(|def| ("files", def)))
            .chain(music.iter().map(|def| ("music", def))),
    )
    .unwrap();
    let engine = Engine::new(Arc::new(schema));
    let actor = Principal::mint(
        PrincipalKind::User,
        Jti::new("seed"),
        ["core:read", "music:read"].into_iter().collect(),
    )
    .with_account_id(f.account)
    .with_household_id(f.home)
    .with_membership_role(Role::Member);
    let mut tx = ModuleTxSource::new(f.db().clone(), "music")
        .unwrap()
        .begin(&TxScope::for_job(f.home, "music.parity"))
        .await
        .unwrap();
    let [artist, album, track, file] = std::array::from_fn(|_| Uuid::now_v7());
    sqlx::query(
        "INSERT INTO m_music.artists (household_id,id,name,sort_name,name_key)
       VALUES (core.current_household(),$1,'Orchid Relay 1836','orchid relay 1836','orchid relay 1836')",
    )
    .bind(artist)
    .execute(tx.conn())
    .await
    .unwrap();
    sqlx::query("INSERT INTO m_music.albums (household_id,id,album_key,title,sort_title,title_key,folder_path)
       VALUES (core.current_household(),$1,'arc','Copper Arc','copper arc','copper arc','Music')")
       .bind(album).execute(tx.conn()).await.unwrap();
    sqlx::query(
        "INSERT INTO m_music.album_artists (household_id,album_id,position,artist_id)
       VALUES (core.current_household(),$1,0,$2)",
    )
    .bind(album)
    .bind(artist)
    .execute(tx.conn())
    .await
    .unwrap();
    sqlx::query("INSERT INTO m_music.tracks
       (household_id,id,file_id,file_version,space_id,folder_id,size,mime,folder_path,file_name,state,title,sort_title,title_key,album_id)
       VALUES (core.current_household(),$1,$2,1,$3,$4,128,'audio/flac','Music','moss.flac','indexed','Moss Signal','moss signal','moss signal',$5)")
       .bind(track).bind(file).bind(Uuid::now_v7()).bind(Uuid::now_v7()).bind(album).execute(tx.conn()).await.unwrap();
    sqlx::query("INSERT INTO m_music.track_artists (household_id,track_id,role,position,artist_id,credited_name)
       VALUES (core.current_household(),$1,'artist',0,$2,'Orchid Relay 1836')")
       .bind(track).bind(artist).execute(tx.conn()).await.unwrap();
    let view = TupleKey::new(
        ObjectRef::new("files/file", file),
        "viewer",
        SubjectRef::new("core/account", f.account.uuid()),
    );
    let writes = [
        view.clone(),
        TupleKey::new(
            ObjectRef::new("music/track", track),
            "source",
            SubjectRef::new("files/file", file),
        ),
        TupleKey::new(
            ObjectRef::new("music/album", album),
            "track",
            SubjectRef::new("music/track", track),
        ),
        TupleKey::new(
            ObjectRef::new("music/artist", artist),
            "track",
            SubjectRef::new("music/track", track),
        ),
    ]
    .map(TupleWrite::permanent);
    engine.write(&mut tx, &actor, &writes, &[]).await.unwrap();
    tx.commit().await.unwrap();
    (engine, actor, view, [artist, album, track])
}

fn check_reads(f: &Fixture, account: stube_sdk::AccountId, ids: [Uuid; 3], visible: bool) {
    let user = f.token_for(account, "user", "core:read music:read", "/api");
    let agent = f.token_for(account, "agent", "core:read music:read", "/mcp");
    for (kind, uuid) in ["artist", "album", "track"].into_iter().zip(ids) {
        let path = format!("/api/music/v1/{kind}s");
        let (suffix, args) = if kind == "track" {
            ("?q=MOSS", json!({"q":"MOSS"}))
        } else {
            ("", json!({}))
        };
        let page = f.rest(&user, "GET", &format!("{path}{suffix}"), None);
        let list = f.mcp_call(&agent, &format!("music_list_{kind}s"), &args);
        assert_eq!(page.status, 200, "{}", page.text);
        assert_eq!(list.structured(), &page.body, "{}", list.text);
        let id = format!("stube:music:{kind}:{uuid}");
        let detail = f.rest(&user, "GET", &format!("{path}/{id}"), None);
        let get = f.mcp_call(&agent, &format!("music_get_{kind}"), &json!({"id":id}));
        if visible {
            assert_eq!(page.body["items"][0]["id"], id);
            assert_eq!(detail.status, 200, "{}", detail.text);
            assert_eq!(detail.body["id"], id);
            assert_eq!(get.structured(), &detail.body, "{}", get.text);
            match kind {
                "artist" => assert_eq!(
                    detail.body["albums"][0]["id"],
                    format!("stube:music:album:{}", ids[1])
                ),
                "album" => assert_eq!(
                    detail.body["discs"][0]["tracks"][0]["id"],
                    format!("stube:music:track:{}", ids[2])
                ),
                _ => assert_eq!(detail.body["title"], "Moss Signal"),
            }
        } else {
            assert_eq!(page.body["items"], json!([]));
            assert_eq!(detail.status, 404);
            assert_eq!(detail.problem(), "urn:stube:problem:not-found");
            assert_eq!(get.tool_problem()["type"], detail.problem(), "{}", get.text);
            assert!(get.structured().is_null());
        }
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn browse_library_before_and_after_revocation() {
    let f = Fixture::with_modules(vec![
        Box::new(stube_files::Files::default()),
        Box::new(stube_music::Music::default()),
    ])
    .await;
    let (engine, actor, view, ids) = seed(&f).await;
    check_reads(&f, f.account, ids, true);
    let other = f.new_member().await;
    f.approve_account(other).await;
    check_reads(&f, other, ids, false);
    let mut tx = ModuleTxSource::new(f.db().clone(), "music")
        .unwrap()
        .begin(&TxScope::for_job(f.home, "music.parity"))
        .await
        .unwrap();
    engine.write(&mut tx, &actor, &[], &[view]).await.unwrap();
    tx.commit().await.unwrap();
    check_reads(&f, f.account, ids, false);
    f.stop().await;
}
