//! A guest's upload arrives as a stream: bytes on the way count against the link, an
//! upload that breaks off leaves nothing, and a retry is recognised.

#![expect(clippy::expect_used, clippy::panic, reason = "tests fail by panicking")]

use axum::body::{Body, Bytes};
use futures_util::StreamExt as _;
use tokio::sync::mpsc;
use tokio::task::JoinHandle;

use super::*;

const MIB: i64 = 1024 * 1024;

/// One upload whose body the test feeds piece by piece.
struct Sending {
    body: Option<mpsc::Sender<std::io::Result<Bytes>>>,
    answer: JoinHandle<Answer>,
}

type Answer = (StatusCode, http::HeaderMap, serde_json::Value);

impl Sending {
    async fn chunk(&self, bytes: &[u8]) {
        let body = self.body.as_ref().unwrap();
        body.send(Ok(Bytes::copy_from_slice(bytes))).await.unwrap();
    }

    /// Ends the body and returns the answer.
    async fn finish(mut self) -> (StatusCode, serde_json::Value) {
        self.body = None;
        answered(self.answer).await
    }
}

async fn answered_with_headers(task: JoinHandle<Answer>) -> (StatusCode, http::HeaderMap) {
    let (status, headers, _) = full_answer(task).await;
    (status, headers)
}

async fn answered(task: JoinHandle<Answer>) -> (StatusCode, serde_json::Value) {
    let (status, _, problem) = full_answer(task).await;
    (status, problem)
}

async fn full_answer(task: JoinHandle<Answer>) -> Answer {
    tokio::time::timeout(std::time::Duration::from_secs(20), task)
        .await
        .expect("the request never ended")
        .unwrap()
}

fn open(f: &SubmissionFixture, token: &str, name: &str, headers: &[(&str, &str)]) -> Sending {
    use tower::ServiceExt as _;

    let (body, receiver) = mpsc::channel(4);
    let stream = futures_util::stream::unfold(receiver, |mut receiver| async move {
        receiver.recv().await.map(|item| (item, receiver))
    });
    let mut request = http::Request::builder()
        .method(Method::POST)
        .uri(format!(
            "/api/files/v1/submissions/{}?name={name}",
            f.folder
        ))
        .header("authorization", format!("Bearer {token}"));
    for (header, value) in headers {
        request = request.header(*header, *value);
    }
    let request = request.body(Body::from_stream(stream.boxed())).unwrap();
    let web = f.web.clone();
    let answer = tokio::spawn(async move {
        let response = web.oneshot(request).await.unwrap();
        let status = response.status();
        let headers = response.headers().clone();
        let body = axum::body::to_bytes(response.into_body(), 1 << 20)
            .await
            .unwrap();
        (
            status,
            headers,
            serde_json::from_slice(&body).unwrap_or_default(),
        )
    });
    Sending {
        body: Some(body),
        answer,
    }
}

/// The uploads in flight and the bytes held for them.
async fn holds(f: &SubmissionFixture) -> (i64, i64) {
    let mut tx = begin(f.db.db(), f.h).await;
    let holds = sqlx::query_as(
        "SELECT count(*), coalesce(sum(held), 0)::bigint FROM m_files.link_uploads \
         WHERE lease_until IS NOT NULL",
    )
    .fetch_one(tx.conn())
    .await
    .unwrap();
    tx.commit().await.unwrap();
    holds
}

async fn until_holds(f: &SubmissionFixture, expected: (i64, i64)) {
    for _ in 0..500 {
        if holds(f).await == expected {
            return;
        }
        tokio::time::sleep(std::time::Duration::from_millis(20)).await;
    }
    panic!("holds are {:?}, not {expected:?}", holds(f).await);
}

/// What the link has been charged: files and bytes.
async fn charged(f: &SubmissionFixture) -> (i32, i64) {
    let mut tx = begin(f.db.db(), f.h).await;
    let charged =
        sqlx::query_as("SELECT files, bytes FROM m_files.link_budgets WHERE link_id = $1")
            .bind(&f.id)
            .fetch_optional(tx.conn())
            .await
            .unwrap();
    tx.commit().await.unwrap();
    charged.unwrap_or_default()
}

async fn execute(f: &SubmissionFixture, sql: &'static str) {
    let mut tx = begin(f.db.db(), f.h).await;
    sqlx::query(sql).execute(tx.conn()).await.unwrap();
    tx.commit().await.unwrap();
}

#[tokio::test(flavor = "multi_thread")]
async fn a_photo_larger_than_the_default_body_limit_arrives() {
    let f = submission_fixture().await;
    let token = &f.tokens[0];
    let photo = vec![7u8; 3 * 1024 * 1024];

    let (status, problem) = f.send(token, "photo.jpg", &photo).await;

    assert_eq!(status, StatusCode::NO_CONTENT, "{problem}");
    assert_eq!(charged(&f).await, (1, 3 * MIB));
    assert_eq!(holds(&f).await, (0, 0));
    // A visitor signed in on the same browser sends their cookie along: the link acts.
    let cookie = [("cookie", "__Host-stube=somebody; __Host-stube-csrf=x")];
    let signed_in = open(&f, token, "b.jpg", &cookie);
    signed_in.chunk(b"b").await;
    assert_eq!(signed_in.finish().await.0, StatusCode::NO_CONTENT);

    // No other route took the larger limit with it.
    let owner = app(&f.db, f.ctx.clone(), f.alice.clone(), "owner");
    let (status, _, _) = common::send(
        owner,
        Method::POST,
        "/api/files/v1/folders",
        "owner",
        &[("content-type", "application/json")],
        Some(&photo),
    )
    .await;
    assert_eq!(status, StatusCode::PAYLOAD_TOO_LARGE);
    assert_eq!(charged(&f).await, (2, 3 * MIB + 1));
}

#[tokio::test(flavor = "multi_thread")]
async fn a_declared_length_is_refused_before_anything_is_read() {
    let f = submission_fixture().await;
    let token = &f.tokens[0];
    let too_large = (100 * MIB + 1).to_string();
    let refused = open(&f, token, "a", &[("content-length", &too_large)]);
    assert_eq!(
        answered(refused.answer).await.0,
        StatusCode::PAYLOAD_TOO_LARGE
    );

    f.received(1, LINK_BYTES - 4, 0).await;
    let refused = open(&f, token, "b", &[("content-length", "5")]);
    let (status, problem) = answered(refused.answer).await;
    assert_eq!(status, StatusCode::INSUFFICIENT_STORAGE, "{problem}");
    assert_eq!(f.stored().await, (0, 0));
}

/// A guest learns that nothing fits, not whose storage or which disk is full.
#[tokio::test(flavor = "multi_thread")]
async fn a_full_storage_does_not_tell_a_guest_whose_it_is() {
    let f = submission_fixture().await;
    execute(
        &f,
        "INSERT INTO core.storage_quotas (household_id, account_id, limit_bytes, updated_by) \
         VALUES (core.current_household(), NULL, 1, gen_random_uuid())",
    )
    .await;

    let refused = open(&f, &f.tokens[0], "a", &[("content-length", "5")]);
    refused.chunk(b"12345").await;
    let (status, problem) = answered(refused.answer).await;

    assert_eq!(status, StatusCode::INSUFFICIENT_STORAGE, "{problem}");
    assert_eq!(problem["type"], "urn:stube:problem:insufficient-storage");
    assert_eq!(problem.get("scope"), None, "{problem}");
    assert_eq!(f.stored().await, (0, 0));
}

#[tokio::test(flavor = "multi_thread")]
async fn a_body_without_a_length_stops_where_the_link_ends() {
    let f = submission_fixture().await;
    f.received(1, LINK_BYTES - 4, 0).await;
    let sending = open(&f, &f.tokens[0], "a", &[]);
    sending.chunk(b"1234").await;
    sending.chunk(b"5").await;

    // The body is still open: the answer does not wait for its end.
    let (status, problem) = answered(sending.answer).await;

    assert_eq!(status, StatusCode::INSUFFICIENT_STORAGE, "{problem}");
    until_holds(&f, (0, 0)).await;
    assert_eq!(f.stored().await, (0, 0));
    assert_eq!(charged(&f).await, (1, LINK_BYTES - 4));
}

#[tokio::test(flavor = "multi_thread")]
async fn bytes_on_the_way_count_against_the_link() {
    let f = submission_fixture().await;
    let token = &f.tokens[0];
    f.received(1, LINK_BYTES - 10 * MIB, 0).await;
    let first = open(
        &f,
        token,
        "a",
        &[("content-length", &(8 * MIB).to_string())],
    );
    until_holds(&f, (1, 8 * MIB)).await;

    // It fits what was stored, but not beside the upload on the way: try again later.
    let second = open(
        &f,
        token,
        "b",
        &[("content-length", &(3 * MIB).to_string())],
    );
    let (status, problem) = answered(second.answer).await;

    assert_eq!(status, StatusCode::TOO_MANY_REQUESTS, "{problem}");
    drop(first.body);
    answered(first.answer).await;
    until_holds(&f, (0, 0)).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_broken_or_abandoned_upload_leaves_nothing() {
    let f = submission_fixture().await;
    let token = &f.tokens[0];

    let broken = open(&f, token, "a", &[]);
    broken.chunk(b"half").await;
    until_holds(&f, (1, 8 * MIB)).await;
    let body = broken.body.as_ref().unwrap();
    body.send(Err(std::io::ErrorKind::ConnectionReset.into()))
        .await
        .unwrap();
    // 408, so that no client takes it for a refused file.
    assert_eq!(answered(broken.answer).await.0, StatusCode::REQUEST_TIMEOUT);
    until_holds(&f, (0, 0)).await;

    // The server drops the request when the guest goes away.
    let abandoned = open(&f, token, "b", &[]);
    abandoned.chunk(b"half").await;
    until_holds(&f, (1, 8 * MIB)).await;
    abandoned.answer.abort();
    until_holds(&f, (0, 0)).await;

    assert_eq!(f.stored().await, (0, 0));
    assert_eq!(charged(&f).await, (0, 0));
}

#[tokio::test(flavor = "multi_thread")]
async fn no_transaction_is_open_while_bytes_arrive() {
    let f = submission_fixture().await;
    let sending = open(&f, &f.tokens[0], "a", &[]);
    sending.chunk(b"half").await;
    until_holds(&f, (1, 8 * MIB)).await;
    tokio::time::sleep(std::time::Duration::from_millis(300)).await;

    let mut tx = begin(f.db.db(), f.h).await;
    let open_elsewhere: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM pg_stat_activity WHERE datname = current_database() \
         AND pid <> pg_backend_pid() AND state LIKE 'idle in transaction%'",
    )
    .fetch_one(tx.conn())
    .await
    .unwrap();
    tx.commit().await.unwrap();

    assert_eq!(open_elsewhere, 0);
    assert_eq!(sending.finish().await.0, StatusCode::NO_CONTENT);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_link_takes_three_uploads_at_once_and_all_links_eight() {
    let f = submission_fixture().await;
    let mut tokens = vec![f.tokens[0].clone()];
    for _ in 0..2 {
        let created = create(
            &f.ctx,
            &f.api,
            &f.alice,
            &LinkRequest {
                object: gid(f.folder).to_string(),
                role: "uploader".into(),
                expires_at: None,
                password: None,
            },
        )
        .await
        .unwrap();
        let redeemed = redeem(
            &f.ctx,
            &f.api,
            &RedeemRequest {
                token: created.token,
                password: None,
            },
        )
        .await
        .unwrap();
        tokens.push(redeemed.access_token);
    }
    let mut running = Vec::new();
    for (count, token) in (1_i64..).zip([0, 0, 0, 1, 1, 1, 2, 2]) {
        let sending = open(&f, &tokens[token], &format!("f{count}"), &[]);
        sending.chunk(b"x").await;
        running.push(sending);
        until_holds(&f, (count, count * 8 * MIB)).await;
    }

    let fourth = open(&f, &tokens[0], "fourth", &[("content-length", "1")]);
    assert_eq!(
        answered(fourth.answer).await.0,
        StatusCode::TOO_MANY_REQUESTS
    );
    // The third link has room of its own, but the server has none.
    let ninth = open(&f, &tokens[2], "ninth", &[("content-length", "1")]);
    assert_eq!(
        answered(ninth.answer).await.0,
        StatusCode::TOO_MANY_REQUESTS
    );

    for sending in running {
        assert_eq!(sending.finish().await.0, StatusCode::NO_CONTENT);
    }
    assert_eq!(
        f.send(&tokens[2], "after", b"x").await.0,
        StatusCode::NO_CONTENT
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn nothing_is_published_when_the_link_or_folder_is_gone_at_the_end() {
    for case in ["revoked", "expired", "trashed", "reclaimed"] {
        let f = submission_fixture().await;
        let sending = open(&f, &f.tokens[0], "late.pdf", &[]);
        sending.chunk(b"late").await;
        until_holds(&f, (1, 8 * MIB)).await;
        match case {
            "revoked" => stube_authz::links::revoke(&f.ctx, &f.api, &f.alice, &f.id)
                .await
                .unwrap(),
            "expired" => {
                let mut tx = f.db.db().instance_tx().await.unwrap();
                sqlx::query("UPDATE core.share_links SET expires_at = now()")
                    .execute(tx.conn())
                    .await
                    .unwrap();
                tx.commit().await.unwrap();
                execute(
                    &f,
                    "UPDATE core.authz_tuples SET expires_at = now() \
                     WHERE subject_type = 'core/link'",
                )
                .await;
            }
            "trashed" => {
                let path = format!("/api/files/v1/nodes/{}", f.folder);
                let owner = app(&f.db, f.ctx.clone(), f.alice.clone(), "owner");
                let (status, body) = call(owner, Method::DELETE, &path, "owner", None, None).await;
                assert_eq!(status, StatusCode::NO_CONTENT, "{body}");
            }
            // Its lease ran out and another admission took the share back.
            _ => execute(&f, "DELETE FROM m_files.link_uploads").await,
        }

        let (status, problem) = sending.finish().await;

        let expected = if case == "reclaimed" {
            StatusCode::CONFLICT
        } else {
            StatusCode::NOT_FOUND
        };
        assert_eq!(status, expected, "{case}: {problem}");
        let mut tx = begin(f.db.db(), f.h).await;
        let files: i64 =
            sqlx::query_scalar("SELECT count(*) FROM m_files.nodes WHERE kind = 'file'")
                .fetch_one(tx.conn())
                .await
                .unwrap();
        tx.commit().await.unwrap();
        assert_eq!(files, 0, "{case}");
        until_holds(&f, (0, 0)).await;
        assert_eq!(charged(&f).await, (0, 0), "{case}");
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_retry_is_recognised_by_its_key() {
    let f = submission_fixture().await;
    let token = &f.tokens[0];
    let key = [("idempotency-key", "\"one\"")];

    let first = open(&f, token, "a", &key);
    first.chunk(b"photo").await;
    until_holds(&f, (1, 8 * MIB)).await;
    // The first attempt is still on the way.
    // It says to come back later than a silent first try takes to end.
    let during = open(&f, token, "a", &key);
    let (status, headers) = answered_with_headers(during.answer).await;
    assert_eq!(status, StatusCode::CONFLICT);
    assert_eq!(headers["retry-after"], "15");
    assert_eq!(first.finish().await.0, StatusCode::NO_CONTENT);

    // A full link still confirms what it has, without storing or charging it again.
    f.received(500, LINK_BYTES, 0).await;
    let again = open(&f, token, "a", &key);
    again.chunk(b"pho").await;
    again.chunk(b"to").await;
    assert_eq!(again.finish().await.0, StatusCode::NO_CONTENT);
    let other = open(&f, token, "a", &key);
    other.chunk(b"other").await;
    let (status, problem) = other.finish().await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{problem}");
    assert_eq!(problem["type"], "urn:stube:problem:idempotency-key-reused");

    // Neither does a lock on the folder keep a delivered file from being confirmed.
    let mut tx = begin(f.db.db(), f.h).await;
    sqlx::query(
        "INSERT INTO m_files.dav_locks \
         (household_id, node_id, token, depth_infinity, account_id, expires_at) \
         VALUES ($1, $2, $3, false, $4, now() + interval '1 hour')",
    )
    .bind(f.h.uuid())
    .bind(f.folder)
    .bind(Uuid::now_v7())
    .bind(f.alice.account_id().unwrap().uuid())
    .execute(tx.conn())
    .await
    .unwrap();
    tx.commit().await.unwrap();
    let locked = open(&f, token, "a", &key);
    locked.chunk(b"photo").await;
    assert_eq!(locked.finish().await.0, StatusCode::NO_CONTENT);

    assert_eq!(f.stored().await, (1, 1));
    assert_eq!(charged(&f).await, (500, LINK_BYTES));
    assert_eq!(holds(&f).await, (0, 0));

    // A repeat still counts towards the minute.
    f.received(1, 5, 60).await;
    let soon = open(&f, token, "a", &key);
    assert_eq!(answered(soon.answer).await.0, StatusCode::TOO_MANY_REQUESTS);
    let bad = open(&f, token, "a", &[("idempotency-key", "unquoted")]);
    assert_eq!(answered(bad.answer).await.0, StatusCode::BAD_REQUEST);
}

/// Until somebody waits for a lock that `holder` has.
async fn until_awaited(holder: &mut stube_sdk::HouseholdTx) {
    tokio::time::timeout(std::time::Duration::from_secs(10), async {
        loop {
            let waiting: bool = sqlx::query_scalar(
                "SELECT EXISTS (SELECT FROM pg_locks WHERE NOT granted \
                 AND pg_backend_pid() = ANY(pg_blocking_pids(pid)))",
            )
            .fetch_one(holder.conn())
            .await
            .unwrap();
            if waiting {
                break;
            }
            tokio::time::sleep(std::time::Duration::from_millis(20)).await;
        }
    })
    .await
    .expect("nobody waits for the lock");
}

/// The page gives a silent upload up and sends it again, while the server may still be
/// storing the first try.
#[tokio::test(flavor = "multi_thread")]
async fn a_file_sent_again_while_the_first_try_is_stored_arrives_once() {
    for (case, guest_left) in [("still connected", false), ("gone", true)] {
        let f = submission_fixture().await;
        let token = &f.tokens[0];
        let key = [("idempotency-key", "\"one\"")];
        let mut first = open(&f, token, "a.jpg", &key);
        first.chunk(b"photo").await;
        until_holds(&f, (1, 8 * MIB)).await;
        // Every byte is there, and storing the file waits for the folder.
        let mut slow = begin(f.db.db(), f.h).await;
        sqlx::query("SELECT id FROM m_files.nodes WHERE id = $1 FOR UPDATE")
            .bind(f.folder)
            .execute(slow.conn())
            .await
            .unwrap();
        first.body = None;
        until_awaited(&mut slow).await;
        if guest_left {
            first.answer.abort();
        }

        let again = open(&f, token, "a.jpg", &key);
        again.chunk(b"photo").await;
        slow.commit().await.unwrap();

        let mut status = again.finish().await.0;
        // The page comes back when it is told that the first try still runs.
        while status == StatusCode::CONFLICT {
            tokio::time::sleep(std::time::Duration::from_millis(50)).await;
            let next = open(&f, token, "a.jpg", &key);
            next.chunk(b"photo").await;
            status = next.finish().await.0;
        }
        assert_eq!(status, StatusCode::NO_CONTENT, "{case}");
        if !guest_left {
            assert_eq!(answered(first.answer).await.0, StatusCode::NO_CONTENT);
        }
        assert_eq!(f.stored().await, (1, 1), "{case}");
        assert_eq!(charged(&f).await, (1, 5), "{case}");
        until_holds(&f, (0, 0)).await;
    }
}

/// A publication locks the folder and then the link's budget row. An admission that took
/// them the other way round would deadlock with it.
#[tokio::test(flavor = "multi_thread")]
async fn an_admission_waits_for_the_folder_before_it_locks_the_budget() {
    let f = submission_fixture().await;
    f.received(0, 0, 0).await;
    let mut publication = begin(f.db.db(), f.h).await;
    sqlx::query("SELECT id FROM m_files.nodes WHERE id = $1 FOR UPDATE")
        .bind(f.folder)
        .execute(publication.conn())
        .await
        .unwrap();
    let sending = open(&f, &f.tokens[0], "a", &[]);
    until_awaited(&mut publication).await;

    // What the publication does next: it must not be held by the waiting admission.
    sqlx::query("SELECT 1 FROM m_files.link_budgets WHERE link_id = $1 FOR UPDATE NOWAIT")
        .bind(&f.id)
        .execute(publication.conn())
        .await
        .expect("the admission holds the budget row while it waits for the folder");

    publication.commit().await.unwrap();
    assert_eq!(sending.finish().await.0, StatusCode::NO_CONTENT);
}
