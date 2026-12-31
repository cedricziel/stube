//! Content-hash lookup for device backup (photos design D7, task 10.2b): the service
//! `POST /assets/lookup` calls, and that `photos_lookup` will call, so both surfaces share one
//! authorization path.
//!
//! A phone hashes its camera roll with BLAKE3 and asks which hashes the member already has in
//! the library. "Has" is the `library` permission (`source->view`): an asset visible only
//! through an album or a direct share is not the member's backup, and its hash is not
//! revealed.

use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};
use stube_sdk::ModuleCtx;
use stube_sdk::authz::{MAX_BATCH, ObjectRef};
use stube_sdk::mcp::{IncompleteTool, OutputTrust, ToolAnnotations, ToolCallCtx, ToolSpec};
use stube_sdk::openapi::PartialSchema as _;
use stube_sdk::openapi::openapi::Components;
use stube_sdk::principal::{Principal, PrincipalKind};
use stube_sdk::problem::{CoreProblem, FieldError, Problem};
use stube_sdk::scope::TxScope;
use utoipa::ToSchema;
use uuid::Uuid;

/// The most hashes one lookup takes.
pub(crate) const MAX_HASHES: usize = 1000;

/// The hashes a device asks about.
#[derive(Debug, Deserialize, ToSchema)]
pub(crate) struct PhotosLookupRequest {
    /// At most 1000 BLAKE3 hashes, 64 hexadecimal characters each, in any letter case.
    blake3: Vec<String>,
}

/// The library assets that hold the asked-for content.
#[derive(Debug, Serialize, ToSchema)]
pub(crate) struct PhotosLookupResult {
    /// The lowercase hash and the global id (`stube:photos:asset:<uuid>`) of the asset the
    /// timeline lists for that content in the caller's library; hashes without a match, or
    /// with a copy the caller has hidden, are absent.
    found: BTreeMap<String, String>,
    /// The lowercase hash and the asset id of the caller's own copy: one that Stube stores in
    /// their home space. The video of a Live Photo answers its photo, which `found` leaves out.
    /// Copies that others share, that lie on an external mount, or that the caller has hidden
    /// are absent.
    own: BTreeMap<String, String>,
}

pub(crate) fn components() -> Components {
    let mut components = Components::new();
    for (name, schema) in [
        ("PhotosLookupRequest", PhotosLookupRequest::schema()),
        ("PhotosLookupResult", PhotosLookupResult::schema()),
    ] {
        components.schemas.insert(name.to_owned(), schema);
    }
    components
}

/// `photos_lookup`: the same lookup as `POST /assets/lookup`, over the same service.
pub(crate) fn tool() -> Result<ToolSpec, IncompleteTool> {
    ToolSpec::builder(
        "lookup",
        "Look up assets by content hash",
        "Maps BLAKE3 content hashes to the matching asset the caller's library lists, to tell \
         which files a device already has backed up. Hashes without a match, whose assets the \
         caller cannot see in their library, or with a copy the caller has hidden, are left \
         out. `own` maps those with a copy that Stube stores in the caller's own home space, also \
         for the video of a Live Photo, which answers its photo. Share-link callers are refused.",
    )
    .title_in("de", "Fotos anhand ihrer Prüfsumme suchen")
    .input_schema(serde_json::json!({
        "type": "object",
        "properties": {
            "blake3": {
                "type": "array",
                "description": "BLAKE3 hashes, 64 hexadecimal characters each, in any letter case.",
                "maxItems": MAX_HASHES,
                "items": {"type": "string", "pattern": "^[0-9a-fA-F]{64}$"},
            },
        },
        "required": ["blake3"],
        "additionalProperties": false,
    }))
    .output_schema(output_schema())
    .annotations(ToolAnnotations::new(true, false, true, false))
    // The keys are the caller's own hashes, lowercased, and the values are ids the server
    // made; no name, path or other text a user or an outside party wrote is in the output,
    // and the schema pins both shapes, so the host's own provenance applies.
    .output_trust(OutputTrust::Trusted)
    .rest_counterpart("POST", "/assets/lookup")
    .build()
}

/// The schema of [`PhotosLookupResult`], with the shapes of its keys and values pinned.
fn output_schema() -> serde_json::Value {
    let mut root = serde_json::to_value(PhotosLookupResult::schema()).unwrap_or_default();
    for field in ["/properties/found", "/properties/own"] {
        let Some(map) = root.pointer_mut(field).and_then(|v| v.as_object_mut()) else {
            continue;
        };
        map.insert(
            "propertyNames".to_owned(),
            serde_json::json!({"pattern": "^[0-9a-f]{64}$"}),
        );
        map.insert(
            "additionalProperties".to_owned(),
            serde_json::json!({"type": "string", "pattern": "^stube:photos:asset:[0-9a-f-]{36}$"}),
        );
    }
    root
}

/// Serves `lookup`: the arguments are the REST body, and the answer is the REST answer.
pub(crate) async fn call_tool(
    ctx: &ModuleCtx,
    tool: &dyn ToolCallCtx,
    args: serde_json::Value,
) -> Result<serde_json::Value, Problem> {
    let request: PhotosLookupRequest = serde_json::from_value(args)
        .map_err(|error| Problem::validation([FieldError::new("", error.to_string())]))?;
    let result = lookup(ctx, tool.scope(), tool.principal(), &request).await?;
    serde_json::to_value(result).map_err(|error| Problem::internal(&error))
}

/// Links see no library, so they cannot ask what it holds.
pub(crate) fn ensure_member(principal: &Principal) -> Result<(), Problem> {
    if principal.kind() == PrincipalKind::Link {
        return Err(Problem::core(CoreProblem::Forbidden));
    }
    Ok(())
}

fn nibble(digit: u8) -> Option<u8> {
    char::from(digit)
        .to_digit(16)
        .and_then(|value| u8::try_from(value).ok())
}

/// The 32 bytes of a 64-digit hexadecimal hash.
fn decode(hash: &str) -> Option<Vec<u8>> {
    if hash.len() != 64 {
        return None;
    }
    hash.as_bytes()
        .as_chunks::<2>()
        .0
        .iter()
        .map(|[high, low]| Some(nibble(*high)? << 4 | nibble(*low)?))
        .collect()
}

/// The distinct hashes of the request as bytes, or a validation problem naming each bad entry.
fn normalise(request: &PhotosLookupRequest) -> Result<Vec<Vec<u8>>, Problem> {
    if request.blake3.len() > MAX_HASHES {
        return Err(Problem::validation([FieldError::new(
            "/blake3",
            format!(
                "{} hashes given; at most {MAX_HASHES} are allowed",
                request.blake3.len()
            ),
        )]));
    }
    let mut distinct = BTreeSet::new();
    let mut invalid = Vec::new();
    for (index, hash) in request.blake3.iter().enumerate() {
        match decode(hash) {
            Some(bytes) => {
                distinct.insert(bytes);
            }
            None => invalid.push(FieldError::new(
                format!("/blake3/{index}"),
                "not a BLAKE3 hash: expected 64 hexadecimal characters",
            )),
        }
    }
    if invalid.is_empty() {
        Ok(distinct.into_iter().collect())
    } else {
        Err(Problem::validation(invalid))
    }
}

/// A live asset with the wanted content, and the live still it is the clip of, if any.
#[derive(sqlx::FromRow)]
struct Candidate {
    id: Uuid,
    hash: String,
    hidden: bool,
    /// Stube stores it in the caller's home space. A file on a mount there can change or go
    /// away without Stube.
    own: bool,
    still: Option<Uuid>,
    still_hidden: bool,
}

/// What the candidates of one hash gave so far.
#[derive(Default)]
struct Answer {
    /// The caller hid the photo, so no other copy counts.
    hidden: bool,
    found: Option<Uuid>,
    own: Option<Uuid>,
}

impl Answer {
    fn needs(&self, candidate: &Candidate) -> bool {
        !self.hidden && (self.found.is_none() || (candidate.own && self.own.is_none()))
    }
}

/// The listed asset of the caller's library for each hash in `request`: the oldest one whose
/// processing did not fail, as the timeline picks it.
///
/// Candidates are the live assets with the content; each counts only if the caller holds
/// `library` on it, so album and share access never count and other households are out of
/// sight through the row security. A hash with a counting copy the caller has hidden is left
/// out, since the photo is hidden.
///
/// A Live Photo clip follows the asset read's rule: it is withheld only while its still is
/// live and the caller may `view` that still, since the clip then belongs to the still. A
/// caller who cannot see the still finds the clip as the ordinary video it is for them, and
/// never learns of the pair.
///
/// `own` says which of them Stube stores in the caller's home space. A clip withheld for its still
/// answers that still there, unless the caller has hidden it.
pub(crate) async fn lookup(
    ctx: &ModuleCtx,
    scope: &TxScope,
    principal: &Principal,
    request: &PhotosLookupRequest,
) -> Result<PhotosLookupResult, Problem> {
    ensure_member(principal)?;
    let hashes = normalise(request)?;
    if hashes.is_empty() {
        return Ok(PhotosLookupResult {
            found: BTreeMap::new(),
            own: BTreeMap::new(),
        });
    }
    let authz = ctx.authz()?;
    let mut tx = ctx.begin(scope).await?;
    let rows: Vec<Candidate> = sqlx::query_as(concat!(
        "SELECT a.id, encode(a.content_blake3, 'hex') AS hash, \
           COALESCE(s.hidden, false) AS hidden, \
           home.space_id IS NOT NULL AND a.origin = 'managed' AS own, still.id AS still, COALESCE(t.hidden, false) AS still_hidden \
         FROM m_photos.assets a \
         LEFT JOIN m_photos.asset_account_state s \
           ON s.household_id = a.household_id AND s.asset_id = a.id AND s.account_id = $3 \
         LEFT JOIN m_photos.home_spaces home \
           ON home.household_id = a.household_id AND home.space_id = a.space_id \
          AND home.account_id = $3 \
         LEFT JOIN m_photos.assets still \
           ON still.household_id = a.household_id AND still.id = a.motion_of \
          AND still.trashed_at IS NULL AND ",
        crate::timeline::pair_holds!("a", "still"),
        " LEFT JOIN m_photos.asset_account_state t \
           ON t.household_id = still.household_id AND t.asset_id = still.id \
          AND t.account_id = $3 \
         WHERE a.household_id = $1 AND a.content_blake3 = ANY($2) \
           AND a.trashed_at IS NULL \
         ORDER BY a.content_blake3, COALESCE(s.hidden, false) DESC, ",
        crate::copies::rank!("a"),
        ", a.id"
    ))
    .bind(tx.household())
    .bind(&hashes)
    .bind(principal.account_id().map(|account| account.uuid()))
    .fetch_all(tx.conn())
    .await
    .map_err(|error| Problem::internal(&error))?;
    // The first eligible candidate of a hash decides it: a hidden one, which sorts first,
    // leaves the hash out, and otherwise it is the listed copy. The first in the caller's
    // home is their own.
    let mut pending: Vec<Candidate> = Vec::new();
    let mut answers: BTreeMap<String, Answer> = BTreeMap::new();
    for candidate in rows {
        if answers
            .get(&candidate.hash)
            .is_some_and(|answer| !answer.needs(&candidate))
        {
            continue;
        }
        pending.push(candidate);
        if pending.len() == MAX_BATCH {
            keep_eligible(authz, &mut tx, principal, &mut pending, &mut answers).await?;
        }
    }
    keep_eligible(authz, &mut tx, principal, &mut pending, &mut answers).await?;
    tx.rollback().await?;
    let ids = |pick: fn(&Answer) -> Option<Uuid>| {
        answers
            .iter()
            .filter_map(|(hash, answer)| Some((hash, pick(answer)?)))
            .map(|(hash, id)| {
                let global = stube_sdk::GlobalId::from_parts("photos", "asset", id)
                    .map_err(|error| Problem::internal(&error))?;
                Ok((hash.clone(), global.to_string()))
            })
            .collect::<Result<BTreeMap<_, _>, Problem>>()
    };
    Ok(PhotosLookupResult {
        found: ids(|answer| answer.found)?,
        own: ids(|answer| answer.own)?,
    })
}

/// Adds to the answer of its hash each candidate the caller holds `library` on. One that a
/// viewable still withholds only says that the caller has it.
async fn keep_eligible(
    authz: &dyn stube_sdk::authz::Authz,
    tx: &mut stube_sdk::scope::HouseholdTx,
    principal: &Principal,
    pending: &mut Vec<Candidate>,
    answers: &mut BTreeMap<String, Answer>,
) -> Result<(), Problem> {
    if pending.is_empty() {
        return Ok(());
    }
    let objects: Vec<ObjectRef> = pending
        .iter()
        .map(|candidate| ObjectRef::new("photos/asset", candidate.id))
        .collect();
    let library = authz
        .check_batch(tx, principal, "library", &objects)
        .await?;
    // One more batch for the stills of the clips that passed: a viewable still withholds its clip.
    let stills: Vec<Uuid> = pending
        .iter()
        .zip(&library)
        .filter(|(_, library)| **library)
        .filter_map(|(candidate, _)| candidate.still)
        .collect::<BTreeSet<_>>()
        .into_iter()
        .collect();
    let mut viewable = BTreeSet::new();
    for chunk in stills.chunks(MAX_BATCH) {
        let objects: Vec<ObjectRef> = chunk
            .iter()
            .map(|still| ObjectRef::new("photos/asset", *still))
            .collect();
        let views = authz.check_batch(tx, principal, "view", &objects).await?;
        viewable.extend(
            chunk
                .iter()
                .zip(views)
                .filter(|(_, view)| *view)
                .map(|(still, _)| *still),
        );
    }
    for (candidate, library) in pending.drain(..).zip(library) {
        if !library {
            continue;
        }
        let still = candidate.still.filter(|still| viewable.contains(still));
        let answer = answers.entry(candidate.hash.clone()).or_default();
        if !answer.needs(&candidate) {
            continue;
        }
        if let Some(still) = still {
            if candidate.own && !candidate.hidden && !candidate.still_hidden {
                answer.own.get_or_insert(still);
            }
            continue;
        }
        if candidate.hidden {
            answer.hidden = true;
            continue;
        }
        answer.found.get_or_insert(candidate.id);
        if candidate.own {
            answer.own.get_or_insert(candidate.id);
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use stube_sdk::authz::{ObjectRef, SubjectRef, TupleKey, TupleWrite};
    use stube_sdk::principal::Jti;
    use stube_sdk::{HouseholdId, Principal};
    use tower::ServiceExt as _;
    use uuid::Uuid;

    use crate::http::tests::{account, asset, gateway_app, live_photo};
    use crate::test_support::{begin, engine, household, member, migrated};

    type Response = (http::StatusCode, serde_json::Value);

    /// The 64 hex digits of one repeated byte.
    fn hash(byte: u8) -> String {
        format!("{byte:02x}").repeat(32)
    }

    async fn lookup_as(app: &axum::Router, bearer: Option<&str>, body: &str) -> Response {
        let mut request = http::Request::builder()
            .method(http::Method::POST)
            .uri("/api/photos/v1/assets/lookup")
            .header(http::header::CONTENT_TYPE, "application/json");
        if let Some(bearer) = bearer {
            request = request.header(http::header::AUTHORIZATION, format!("Bearer {bearer}"));
        }
        let response = app
            .clone()
            .oneshot(
                request
                    .body(axum::body::Body::from(body.to_owned()))
                    .unwrap(),
            )
            .await
            .unwrap();
        let status = response.status();
        let bytes = axum::body::to_bytes(response.into_body(), 1 << 20)
            .await
            .unwrap();
        let value = if bytes.is_empty() {
            serde_json::Value::Null
        } else {
            serde_json::from_slice(&bytes).unwrap()
        };
        (status, value)
    }

    async fn lookup(app: &axum::Router, hashes: &[String]) -> Response {
        lookup_as(
            app,
            Some("timeline-test"),
            &serde_json::json!({ "blake3": hashes }).to_string(),
        )
        .await
    }

    fn global(id: Uuid) -> String {
        format!("stube:photos:asset:{id}")
    }

    /// An asset `owner` can see in the library, whose content hash is `blake3`.
    async fn hashed(db: &stube_db::Db, home: HouseholdId, owner: &Principal, blake3: &str) -> Uuid {
        let mut tx = begin(db, home).await;
        let id = asset(&mut tx, owner, Uuid::now_v7(), "2026-07-12 10:00:00").await;
        tx.commit().await.unwrap();
        set_hash(db, home, id, blake3).await;
        id
    }

    async fn set_hash(db: &stube_db::Db, home: HouseholdId, id: Uuid, blake3: &str) {
        let mut tx = begin(db, home).await;
        sqlx::query("UPDATE m_photos.assets SET content_blake3 = decode($2, 'hex') WHERE id = $1")
            .bind(id)
            .bind(blake3)
            .execute(tx.conn())
            .await
            .unwrap();
        tx.commit().await.unwrap();
    }

    async fn sql(db: &stube_db::Db, home: HouseholdId, id: Uuid, statement: &'static str) {
        let mut tx = begin(db, home).await;
        sqlx::query(statement)
            .bind(id)
            .execute(tx.conn())
            .await
            .unwrap();
        tx.commit().await.unwrap();
    }

    async fn grant(
        db: &stube_db::Db,
        home: HouseholdId,
        actor: &Principal,
        tuples: Vec<(ObjectRef, &str, SubjectRef)>,
    ) {
        let mut tx = begin(db, home).await;
        let writes: Vec<_> = tuples
            .into_iter()
            .map(|(object, relation, subject)| {
                TupleWrite::permanent(TupleKey::new(object, relation, subject))
            })
            .collect();
        engine().write(&mut tx, actor, &writes, &[]).await.unwrap();
        tx.commit().await.unwrap();
    }

    #[tokio::test]
    async fn lookup_maps_visible_blake3_only() {
        let db = migrated().await;
        let home = household(db.db(), "Lookup visible").await;
        let admin = member(db.db(), home, "owner").await;
        let mine = member(db.db(), home, "member").await;
        let backed_up = hashed(db.db(), home, &mine, &hash(0xa1)).await;
        hashed(db.db(), home, &admin, &hash(0xb2)).await;
        let app = gateway_app(db.db(), mine);

        let (status, body) = lookup(
            &app,
            &[
                hash(0xa1).to_uppercase(),
                hash(0xb2).to_uppercase(),
                hash(0xc3),
                hash(0xa1),
            ],
        )
        .await;

        assert_eq!(status, http::StatusCode::OK, "{body}");
        assert_eq!(
            body,
            serde_json::json!({ "found": { hash(0xa1): global(backed_up) }, "own": {} })
        );
    }

    #[tokio::test]
    async fn hidden_copy_hides_the_hash() {
        let db = migrated().await;
        let home = household(db.db(), "Lookup hidden copy").await;
        let mine = member(db.db(), home, "member").await;
        hashed(db.db(), home, &mine, &hash(0xa1)).await;
        let hidden = hashed(db.db(), home, &mine, &hash(0xa1)).await;
        let mut tx = begin(db.db(), home).await;
        sqlx::query(
            "INSERT INTO m_photos.asset_account_state (household_id, asset_id, account_id, hidden) \
             VALUES (core.current_household(), $1, $2, true)",
        )
        .bind(hidden)
        .bind(mine.account_id().unwrap().uuid())
        .execute(tx.conn())
        .await
        .unwrap();
        tx.commit().await.unwrap();
        let app = gateway_app(db.db(), mine);

        let (status, body) = lookup(&app, &[hash(0xa1)]).await;

        assert_eq!(status, http::StatusCode::OK, "{body}");
        assert_eq!(body, serde_json::json!({ "found": {}, "own": {} }));
    }

    /// The answer is the copy the timeline lists.
    #[tokio::test]
    async fn lookup_answers_the_listed_copy() {
        let db = migrated().await;
        let home = household(db.db(), "Lookup listed copy").await;
        let mine = member(db.db(), home, "member").await;
        let failed = hashed(db.db(), home, &mine, &hash(0xa1)).await;
        let listed = hashed(db.db(), home, &mine, &hash(0xa1)).await;
        sql(
            db.db(),
            home,
            failed,
            "UPDATE m_photos.assets SET state = 'failed' WHERE id = $1",
        )
        .await;
        let app = gateway_app(db.db(), mine);

        let (status, body) = lookup(&app, &[hash(0xa1)]).await;

        assert_eq!(status, http::StatusCode::OK, "{body}");
        assert_eq!(
            body,
            serde_json::json!({ "found": { hash(0xa1): global(listed) }, "own": {} })
        );
    }

    #[tokio::test]
    async fn lookup_empty_list_is_empty_map() {
        let db = migrated().await;
        let home = household(db.db(), "Lookup empty").await;
        let mine = member(db.db(), home, "member").await;
        let app = gateway_app(db.db(), mine);

        let (status, body) = lookup(&app, &[]).await;

        assert_eq!(status, http::StatusCode::OK, "{body}");
        assert_eq!(body, serde_json::json!({ "found": {}, "own": {} }));
    }

    #[tokio::test]
    async fn lookup_over_1000_is_validation_problem() {
        let db = migrated().await;
        let home = household(db.db(), "Lookup many").await;
        let mine = member(db.db(), home, "member").await;
        let app = gateway_app(db.db(), mine);
        let many =
            |count: usize| -> Vec<String> { (0..count).map(|n| format!("{n:064x}")).collect() };

        let (status, body) = lookup(&app, &many(1000)).await;
        assert_eq!(status, http::StatusCode::OK, "1000 is allowed: {body}");

        let (status, body) = lookup(&app, &many(1001)).await;
        assert_eq!(status, http::StatusCode::BAD_REQUEST, "{body}");
        assert_eq!(body["type"], "urn:stube:problem:validation");
    }

    #[tokio::test]
    async fn lookup_malformed_hash_is_validation_problem() {
        let db = migrated().await;
        let home = household(db.db(), "Lookup malformed").await;
        let mine = member(db.db(), home, "member").await;
        let app = gateway_app(db.db(), mine);

        let (status, body) =
            lookup(&app, &[hash(1), "abc".to_owned(), "zz".repeat(32), hash(2)]).await;
        assert_eq!(status, http::StatusCode::BAD_REQUEST, "{body}");
        assert_eq!(body["type"], "urn:stube:problem:validation");
        let pointers: Vec<_> = body["errors"]
            .as_array()
            .unwrap()
            .iter()
            .map(|error| error["pointer"].as_str().unwrap())
            .collect();
        assert_eq!(pointers, ["/blake3/1", "/blake3/2"]);

        for raw in [
            "{}",
            r#"{"blake3": "nope"}"#,
            r#"{"blake3": [1]}"#,
            "not json",
        ] {
            let (status, body) = lookup_as(&app, Some("timeline-test"), raw).await;
            assert_eq!(status, http::StatusCode::BAD_REQUEST, "{raw}: {body}");
            assert_eq!(body["type"], "urn:stube:problem:validation", "{raw}");
        }
    }

    #[tokio::test]
    async fn lookup_ignores_album_only_access() {
        let db = migrated().await;
        let home = household(db.db(), "Lookup album").await;
        let admin = member(db.db(), home, "owner").await;
        let mine = member(db.db(), home, "member").await;
        let in_album = hashed(db.db(), home, &admin, &hash(0xd1)).await;
        let shared = hashed(db.db(), home, &admin, &hash(0xd2)).await;
        let album = Uuid::now_v7();
        grant(
            db.db(),
            home,
            &admin,
            vec![
                (
                    ObjectRef::new("photos/album", album),
                    "owner",
                    account(&admin),
                ),
                (
                    ObjectRef::new("photos/album", album),
                    "viewer",
                    account(&mine),
                ),
                (
                    ObjectRef::new("photos/asset", in_album),
                    "in_album",
                    SubjectRef::new("photos/album", album),
                ),
                (
                    ObjectRef::new("photos/asset", shared),
                    "in_album",
                    SubjectRef::new("photos/album", album),
                ),
            ],
        )
        .await;
        let mut tx = begin(db.db(), home).await;
        for id in [in_album, shared] {
            let object = ObjectRef::new("photos/asset", id);
            assert!(
                engine()
                    .check(&mut tx, &mine, "view", &object)
                    .await
                    .unwrap()
            );
            assert!(
                !engine()
                    .check(&mut tx, &mine, "library", &object)
                    .await
                    .unwrap()
            );
        }
        tx.commit().await.unwrap();
        let app = gateway_app(db.db(), mine);

        let (status, body) = lookup(&app, &[hash(0xd1), hash(0xd2)]).await;

        assert_eq!(status, http::StatusCode::OK, "{body}");
        assert_eq!(body, serde_json::json!({ "found": {}, "own": {} }));
    }

    /// A Live Photo pair made by `maker`: the still and the clip, each with its own file and
    /// hash, and no access for anyone else yet.
    struct Pair {
        still: Uuid,
        still_file: Uuid,
        clip: Uuid,
        clip_file: Uuid,
    }

    async fn pair(
        db: &stube_db::Db,
        home: HouseholdId,
        maker: &Principal,
        still_hash: &str,
        clip_hash: &str,
    ) -> Pair {
        let (still_file, clip_file) = (Uuid::now_v7(), Uuid::now_v7());
        let mut tx = begin(db, home).await;
        let still = asset(&mut tx, maker, still_file, "2026-07-12 10:00:00").await;
        let clip = asset(&mut tx, maker, clip_file, "2026-07-12 10:00:00").await;
        tx.commit().await.unwrap();
        sql(
            db,
            home,
            clip,
            "UPDATE m_photos.assets SET kind = 'video', media_type = 'video/quicktime' \
             WHERE id = $1",
        )
        .await;
        let mut tx = begin(db, home).await;
        sqlx::query("UPDATE m_photos.assets SET motion_of = $2 WHERE id = $1")
            .bind(clip)
            .bind(still)
            .execute(tx.conn())
            .await
            .unwrap();
        tx.commit().await.unwrap();
        for id in [still, clip] {
            sql(
                db,
                home,
                id,
                "UPDATE m_photos.assets SET space_id = '00000000-0000-0000-0000-00000000000a', \
                 file_etag = '\"e\"' WHERE id = $1",
            )
            .await;
        }
        set_hash(db, home, still, still_hash).await;
        set_hash(db, home, clip, clip_hash).await;
        Pair {
            still,
            still_file,
            clip,
            clip_file,
        }
    }

    /// Lets `friend` view `file` in Files, which is `library` on the asset made from it.
    async fn share_file(
        db: &stube_db::Db,
        home: HouseholdId,
        maker: &Principal,
        file: Uuid,
        friend: &Principal,
    ) {
        grant(
            db,
            home,
            maker,
            vec![(
                ObjectRef::new("files/file", file),
                "viewer",
                account(friend),
            )],
        )
        .await;
    }

    /// Puts the assets into `space`, and says it is the home of `owner` when there is one.
    async fn put_into(
        db: &stube_db::Db,
        home: HouseholdId,
        ids: &[Uuid],
        space: Uuid,
        owner: Option<&Principal>,
    ) {
        let mut tx = begin(db, home).await;
        sqlx::query("UPDATE m_photos.assets SET space_id = $2 WHERE id = ANY($1)")
            .bind(ids)
            .bind(space)
            .execute(tx.conn())
            .await
            .unwrap();
        if let Some(owner) = owner {
            sqlx::query(
                "INSERT INTO m_photos.home_spaces (household_id, space_id, account_id) \
                 VALUES (core.current_household(), $1, $2)",
            )
            .bind(space)
            .bind(owner.account_id().unwrap().uuid())
            .execute(tx.conn())
            .await
            .unwrap();
        }
        tx.commit().await.unwrap();
    }

    async fn hide(db: &stube_db::Db, home: HouseholdId, id: Uuid, who: &Principal) {
        let mut tx = begin(db, home).await;
        sqlx::query(
            "INSERT INTO m_photos.asset_account_state (household_id, asset_id, account_id, hidden) \
             VALUES (core.current_household(), $1, $2, true)",
        )
        .bind(id)
        .bind(who.account_id().unwrap().uuid())
        .execute(tx.conn())
        .await
        .unwrap();
        tx.commit().await.unwrap();
    }

    #[tokio::test]
    async fn own_leaves_out_what_others_share() {
        let db = migrated().await;
        let home = household(db.db(), "Lookup own").await;
        let admin = member(db.db(), home, "owner").await;
        let mine = member(db.db(), home, "member").await;
        // Shared by someone else, and older than the caller's copy of the second hash.
        let mut shared = Vec::new();
        for blake3 in [hash(0x70), hash(0x71)] {
            let file = Uuid::now_v7();
            let mut tx = begin(db.db(), home).await;
            let id = asset(&mut tx, &admin, file, "2026-07-12 10:00:00").await;
            tx.commit().await.unwrap();
            set_hash(db.db(), home, id, &blake3).await;
            share_file(db.db(), home, &admin, file, &mine).await;
            shared.push(id);
        }
        let own = hashed(db.db(), home, &mine, &hash(0x71)).await;
        // In a space that is nobody's home.
        let common = hashed(db.db(), home, &mine, &hash(0x72)).await;
        put_into(db.db(), home, &shared, Uuid::now_v7(), Some(&admin)).await;
        put_into(db.db(), home, &[own], Uuid::now_v7(), Some(&mine)).await;
        put_into(db.db(), home, &[common], Uuid::now_v7(), None).await;
        let app = gateway_app(db.db(), mine);

        let (status, body) = lookup(&app, &(0x70..=0x72).map(hash).collect::<Vec<_>>()).await;

        assert_eq!(status, http::StatusCode::OK, "{body}");
        assert_eq!(body["found"][&hash(0x71)], global(shared[1]));
        assert_eq!(body["found"].as_object().unwrap().len(), 3);
        assert_eq!(body["own"], serde_json::json!({ hash(0x71): global(own) }));
    }

    /// The files of an external mount are not Stube's, wherever the mount is attached.
    #[tokio::test]
    async fn own_leaves_out_an_external_mount_at_home() {
        let db = migrated().await;
        let home = household(db.db(), "Lookup own mount").await;
        let mine = member(db.db(), home, "member").await;
        let mounted = hashed(db.db(), home, &mine, &hash(0x73)).await;
        let twin = hashed(db.db(), home, &mine, &hash(0x74)).await;
        let stored = hashed(db.db(), home, &mine, &hash(0x74)).await;
        put_into(
            db.db(),
            home,
            &[mounted, twin, stored],
            Uuid::now_v7(),
            Some(&mine),
        )
        .await;
        for id in [mounted, twin] {
            sql(
                db.db(),
                home,
                id,
                "UPDATE m_photos.assets SET origin = 'external' WHERE id = $1",
            )
            .await;
        }
        let app = gateway_app(db.db(), mine);

        let (status, body) = lookup(&app, &[hash(0x73), hash(0x74)]).await;

        assert_eq!(status, http::StatusCode::OK, "{body}");
        assert_eq!(
            body,
            serde_json::json!({
                "found": { hash(0x73): global(mounted), hash(0x74): global(stored) },
                "own": { hash(0x74): global(stored) },
            })
        );
    }

    #[tokio::test]
    async fn own_answers_the_still_for_a_live_photo_clip() {
        let db = migrated().await;
        let home = household(db.db(), "Lookup own clip").await;
        let mine = member(db.db(), home, "member").await;
        let friend = member(db.db(), home, "member").await;
        let live = pair(db.db(), home, &mine, &hash(0x80), &hash(0x81)).await;
        put_into(
            db.db(),
            home,
            &[live.still, live.clip],
            Uuid::now_v7(),
            Some(&mine),
        )
        .await;
        share_file(db.db(), home, &mine, live.still_file, &friend).await;
        share_file(db.db(), home, &mine, live.clip_file, &friend).await;
        let hashes = [hash(0x80), hash(0x81)];

        let (status, body) = lookup(&gateway_app(db.db(), mine), &hashes).await;
        assert_eq!(status, http::StatusCode::OK, "{body}");
        assert_eq!(
            body,
            serde_json::json!({
                "found": { hash(0x80): global(live.still) },
                "own": { hash(0x80): global(live.still), hash(0x81): global(live.still) },
            })
        );

        // Denied: who only sees the pair learns nothing about the clip.
        let (_, body) = lookup(&gateway_app(db.db(), friend), &hashes).await;
        assert_eq!(
            body,
            serde_json::json!({ "found": { hash(0x80): global(live.still) }, "own": {} })
        );
    }

    #[tokio::test]
    async fn own_omits_hidden_and_trashed_copies() {
        let db = migrated().await;
        let home = household(db.db(), "Lookup own hidden").await;
        let mine = member(db.db(), home, "member").await;
        let live = pair(db.db(), home, &mine, &hash(0x90), &hash(0x91)).await;
        let trashed = hashed(db.db(), home, &mine, &hash(0x92)).await;
        put_into(
            db.db(),
            home,
            &[live.still, live.clip, trashed],
            Uuid::now_v7(),
            Some(&mine),
        )
        .await;
        hide(db.db(), home, live.still, &mine).await;
        sql(
            db.db(),
            home,
            trashed,
            "UPDATE m_photos.assets SET trashed_at = now() WHERE id = $1",
        )
        .await;

        let app = gateway_app(db.db(), mine);
        let (status, body) = lookup(&app, &(0x90..=0x92).map(hash).collect::<Vec<_>>()).await;

        assert_eq!(status, http::StatusCode::OK, "{body}");
        assert_eq!(body, serde_json::json!({ "found": {}, "own": {} }));
    }

    #[tokio::test]
    async fn lookup_clip_only_viewer_finds_clip() {
        let db = migrated().await;
        let home = household(db.db(), "Lookup clip only").await;
        let admin = member(db.db(), home, "owner").await;
        let friend = member(db.db(), home, "member").await;
        let live = pair(db.db(), home, &admin, &hash(0x10), &hash(0x11)).await;
        share_file(db.db(), home, &admin, live.clip_file, &friend).await;
        let app = gateway_app(db.db(), friend);

        let (status, body) = lookup(&app, &[hash(0x10), hash(0x11)]).await;

        assert_eq!(status, http::StatusCode::OK, "{body}");
        assert_eq!(
            body,
            serde_json::json!({ "found": { hash(0x11): global(live.clip) }, "own": {} })
        );
        assert!(!body.to_string().contains(&live.still.to_string()));
    }

    #[tokio::test]
    async fn lookup_viewer_of_both_omits_clip() {
        let db = migrated().await;
        let home = household(db.db(), "Lookup both").await;
        let admin = member(db.db(), home, "owner").await;
        let friend = member(db.db(), home, "member").await;
        let live = pair(db.db(), home, &admin, &hash(0x20), &hash(0x21)).await;
        share_file(db.db(), home, &admin, live.still_file, &friend).await;
        share_file(db.db(), home, &admin, live.clip_file, &friend).await;
        let app = gateway_app(db.db(), friend);

        let (status, body) = lookup(&app, &[hash(0x20), hash(0x21)]).await;

        assert_eq!(status, http::StatusCode::OK, "{body}");
        assert_eq!(
            body,
            serde_json::json!({ "found": { hash(0x20): global(live.still) }, "own": {} })
        );
    }

    #[tokio::test]
    async fn lookup_returns_a_clip_whose_pair_no_longer_holds() {
        let db = migrated().await;
        let home = household(db.db(), "Lookup stale pair").await;
        let admin = member(db.db(), home, "owner").await;
        let friend = member(db.db(), home, "member").await;
        let live = pair(db.db(), home, &admin, &hash(0x40), &hash(0x41)).await;
        share_file(db.db(), home, &admin, live.still_file, &friend).await;
        share_file(db.db(), home, &admin, live.clip_file, &friend).await;
        sql(
            db.db(),
            home,
            live.clip,
            "UPDATE m_photos.assets SET folder_path = 'Elsewhere' WHERE id = $1",
        )
        .await;
        let app = gateway_app(db.db(), friend);

        let (status, body) = lookup(&app, &[hash(0x40), hash(0x41)]).await;

        assert_eq!(status, http::StatusCode::OK, "{body}");
        assert_eq!(
            body,
            serde_json::json!({ "found": {
                hash(0x40): global(live.still),
                hash(0x41): global(live.clip),
            }, "own": {} })
        );
    }

    #[tokio::test]
    async fn lookup_clip_withheld_when_still_viewable_without_library() {
        let db = migrated().await;
        let home = household(db.db(), "Lookup still by share").await;
        let admin = member(db.db(), home, "owner").await;
        let friend = member(db.db(), home, "member").await;
        let live = pair(db.db(), home, &admin, &hash(0x30), &hash(0x31)).await;
        share_file(db.db(), home, &admin, live.clip_file, &friend).await;
        let mut tx = begin(db.db(), home).await;
        let view = crate::test_support::through_album(live.still, &friend);
        engine().write(&mut tx, &admin, &view, &[]).await.unwrap();
        tx.commit().await.unwrap();
        let mut tx = begin(db.db(), home).await;
        let still = ObjectRef::new("photos/asset", live.still);
        assert!(
            engine()
                .check(&mut tx, &friend, "view", &still)
                .await
                .unwrap()
        );
        assert!(
            !engine()
                .check(&mut tx, &friend, "library", &still)
                .await
                .unwrap()
        );
        tx.commit().await.unwrap();
        let app = gateway_app(db.db(), friend);

        let (status, body) = lookup(&app, &[hash(0x30), hash(0x31)]).await;

        assert_eq!(status, http::StatusCode::OK, "{body}");
        assert_eq!(body, serde_json::json!({ "found": {}, "own": {} }));
    }

    #[tokio::test]
    async fn lookup_clip_of_trashed_still_is_found() {
        let db = migrated().await;
        let home = household(db.db(), "Lookup trashed still").await;
        let admin = member(db.db(), home, "owner").await;
        let friend = member(db.db(), home, "member").await;
        let live = pair(db.db(), home, &admin, &hash(0x40), &hash(0x41)).await;
        share_file(db.db(), home, &admin, live.still_file, &friend).await;
        share_file(db.db(), home, &admin, live.clip_file, &friend).await;
        sql(
            db.db(),
            home,
            live.still,
            "UPDATE m_photos.assets SET trashed_at = now() WHERE id = $1",
        )
        .await;
        let app = gateway_app(db.db(), friend);

        let (status, body) = lookup(&app, &[hash(0x40), hash(0x41)]).await;

        assert_eq!(status, http::StatusCode::OK, "{body}");
        assert_eq!(
            body,
            serde_json::json!({ "found": { hash(0x41): global(live.clip) }, "own": {} })
        );
    }

    #[tokio::test]
    async fn lookup_clip_privacy() {
        let db = migrated().await;
        let home = household(db.db(), "Lookup clip privacy").await;
        let admin = member(db.db(), home, "owner").await;
        let friend = member(db.db(), home, "member").await;
        // Another member's private pair: nothing of it is the friend's.
        pair(db.db(), home, &admin, &hash(0x50), &hash(0x51)).await;
        // A clip the friend hid, and one only someone else hid.
        let mine = pair(db.db(), home, &admin, &hash(0x52), &hash(0x53)).await;
        let theirs = pair(db.db(), home, &admin, &hash(0x54), &hash(0x55)).await;
        for live in [&mine, &theirs] {
            share_file(db.db(), home, &admin, live.clip_file, &friend).await;
        }
        let mut tx = begin(db.db(), home).await;
        for (id, who) in [(mine.clip, &friend), (theirs.clip, &admin)] {
            sqlx::query(
                "INSERT INTO m_photos.asset_account_state (household_id, asset_id, account_id, \
                 hidden) VALUES (core.current_household(), $1, $2, true)",
            )
            .bind(id)
            .bind(who.account_id().unwrap().uuid())
            .execute(tx.conn())
            .await
            .unwrap();
        }
        tx.commit().await.unwrap();
        let app = gateway_app(db.db(), friend);

        let (status, body) = lookup(&app, &(0x50..=0x55).map(hash).collect::<Vec<_>>()).await;

        assert_eq!(status, http::StatusCode::OK, "{body}");
        assert_eq!(
            body,
            serde_json::json!({ "found": { hash(0x55): global(theirs.clip) }, "own": {} })
        );
    }

    #[tokio::test]
    async fn lookup_lowest_eligible_id_with_withheld_clip() {
        let db = migrated().await;
        let home = household(db.db(), "Lookup withheld duplicate").await;
        let admin = member(db.db(), home, "owner").await;
        let friend = member(db.db(), home, "member").await;
        let same = hash(0x60);
        let live = pair(db.db(), home, &admin, &hash(0x61), &same).await;
        share_file(db.db(), home, &admin, live.still_file, &friend).await;
        share_file(db.db(), home, &admin, live.clip_file, &friend).await;
        let ordinary = hashed(db.db(), home, &friend, &same).await;
        assert!(live.clip < ordinary);
        let app = gateway_app(db.db(), friend);

        let (status, body) = lookup(&app, std::slice::from_ref(&same)).await;

        assert_eq!(status, http::StatusCode::OK, "{body}");
        assert_eq!(body["found"][&same], global(ordinary));
    }

    #[tokio::test]
    async fn lookup_omits_trashed_clip_and_hidden() {
        let db = migrated().await;
        let home = household(db.db(), "Lookup omitted").await;
        let admin = member(db.db(), home, "owner").await;
        let mine = member(db.db(), home, "member").await;
        let kept = hashed(db.db(), home, &mine, &hash(0xe0)).await;
        let trashed = hashed(db.db(), home, &mine, &hash(0xe1)).await;
        sql(
            db.db(),
            home,
            trashed,
            "UPDATE m_photos.assets SET trashed_at = now() WHERE id = $1",
        )
        .await;
        let (_, clip, _) = live_photo(db.db(), home, &mine).await;
        set_hash(db.db(), home, clip, &hash(0xe2)).await;
        let hidden = hashed(db.db(), home, &mine, &hash(0xe3)).await;
        let hidden_elsewhere = hashed(db.db(), home, &mine, &hash(0xe4)).await;
        let mut tx = begin(db.db(), home).await;
        for (id, who) in [(hidden, &mine), (hidden_elsewhere, &admin)] {
            sqlx::query(
                "INSERT INTO m_photos.asset_account_state (household_id, asset_id, account_id, \
                 hidden) VALUES (core.current_household(), $1, $2, true)",
            )
            .bind(id)
            .bind(who.account_id().unwrap().uuid())
            .execute(tx.conn())
            .await
            .unwrap();
        }
        tx.commit().await.unwrap();
        let app = gateway_app(db.db(), mine);

        let (status, body) = lookup(&app, &(0xe0..=0xe4).map(hash).collect::<Vec<_>>()).await;

        assert_eq!(status, http::StatusCode::OK, "{body}");
        assert_eq!(
            body,
            serde_json::json!({ "found": {
                hash(0xe0): global(kept),
                hash(0xe4): global(hidden_elsewhere),
            }, "own": {} })
        );
    }

    #[tokio::test]
    async fn lookup_duplicate_content_returns_oldest_visible() {
        let db = migrated().await;
        let home = household(db.db(), "Lookup duplicates").await;
        let admin = member(db.db(), home, "owner").await;
        let mine = member(db.db(), home, "member").await;
        let same = hash(0xf0);
        let not_mine = hashed(db.db(), home, &admin, &same).await;
        let first = hashed(db.db(), home, &mine, &same).await;
        let second = hashed(db.db(), home, &mine, &same).await;
        assert!(not_mine < first && first < second);
        let app = gateway_app(db.db(), mine);

        let (_, body) = lookup(&app, std::slice::from_ref(&same)).await;
        assert_eq!(body["found"][&same], global(first));

        sql(
            db.db(),
            home,
            first,
            "UPDATE m_photos.assets SET trashed_at = now() WHERE id = $1",
        )
        .await;
        let (_, body) = lookup(&app, std::slice::from_ref(&same)).await;
        assert_eq!(body["found"][&same], global(second));
    }

    #[tokio::test]
    async fn lookup_other_household_is_absent() {
        let db = migrated().await;
        let home = household(db.db(), "Lookup home").await;
        let elsewhere = household(db.db(), "Lookup elsewhere").await;
        let mine = member(db.db(), home, "member").await;
        let stranger = member(db.db(), elsewhere, "owner").await;
        hashed(db.db(), elsewhere, &stranger, &hash(0x77)).await;
        let app = gateway_app(db.db(), mine);

        let (status, body) = lookup(&app, &[hash(0x77)]).await;

        assert_eq!(status, http::StatusCode::OK, "{body}");
        assert_eq!(body, serde_json::json!({ "found": {}, "own": {} }));
    }

    #[tokio::test]
    async fn lookup_link_principal_is_403_problem() {
        let db = migrated().await;
        let home = household(db.db(), "Lookup link").await;
        let owner = member(db.db(), home, "owner").await;
        let id = hashed(db.db(), home, &owner, &hash(0x55)).await;
        let link = Uuid::now_v7();
        let mut tx = db.db().instance_tx().await.unwrap();
        sqlx::query(
            "INSERT INTO core.share_links (id, household_id, object_type, object_id, relation, \
             token_hash, expires_at, created_by) VALUES ($1, $2, 'photos/asset', $3, 'viewer', \
             $4, now() + interval '1 day', $1)",
        )
        .bind(link)
        .bind(home)
        .bind(id)
        .bind(vec![7_u8; 32])
        .execute(tx.conn())
        .await
        .unwrap();
        tx.commit().await.unwrap();
        grant(
            db.db(),
            home,
            &owner,
            vec![(
                ObjectRef::new("photos/asset", id),
                "viewer",
                SubjectRef::new("core/link", link),
            )],
        )
        .await;
        let principal = Principal::mint_link(
            stube_sdk::GlobalId::from_parts("core", "link", link).unwrap(),
            home,
            Jti::new("link"),
            ["core:read", "photos:read"].into_iter().collect(),
        );
        let app = gateway_app(db.db(), principal);

        let (status, body) = lookup(&app, &[hash(0x55)]).await;

        assert_eq!(status, http::StatusCode::FORBIDDEN, "{body}");
        assert_eq!(body["type"], "urn:stube:problem:forbidden");
    }

    #[tokio::test]
    async fn lookup_anonymous_is_401_problem() {
        let db = migrated().await;
        let home = household(db.db(), "Lookup anonymous").await;
        let mine = member(db.db(), home, "member").await;
        let app = gateway_app(db.db(), mine);

        let (status, body) = lookup_as(&app, None, r#"{"blake3": []}"#).await;

        assert_eq!(status, http::StatusCode::UNAUTHORIZED, "{body}");
        assert_eq!(body["type"], "urn:stube:problem:unauthenticated");
    }

    #[test]
    fn lookup_tool_schema() {
        let tool = super::tool().unwrap();

        assert_eq!(tool.action, "lookup");
        assert_eq!(tool.title, "Look up assets by content hash");
        assert_eq!(
            tool.annotations,
            stube_sdk::mcp::ToolAnnotations::new(true, false, true, false)
        );
        let counterpart = tool.rest_counterpart.unwrap();
        assert_eq!(
            (counterpart.method.as_str(), counterpart.path.as_str()),
            ("POST", "/assets/lookup")
        );
        let input = &tool.input_schema;
        assert_eq!(input["properties"]["blake3"]["maxItems"], 1000);
        assert_eq!(
            input["properties"]["blake3"]["items"]["pattern"],
            "^[0-9a-fA-F]{64}$"
        );
        assert_eq!(input["required"], serde_json::json!(["blake3"]));
        assert_eq!(input["additionalProperties"], false);
        let found = &tool.output_schema["properties"]["found"];
        assert_eq!(found["propertyNames"]["pattern"], "^[0-9a-f]{64}$");
        assert_eq!(
            found["additionalProperties"]["pattern"],
            "^stube:photos:asset:[0-9a-f-]{36}$"
        );
        assert_eq!(
            &tool.output_schema["properties"]["own"]["propertyNames"],
            &found["propertyNames"]
        );
        assert_eq!(
            &tool.output_schema["properties"]["own"]["additionalProperties"],
            &found["additionalProperties"]
        );
        assert_eq!(tool.output_trust, stube_sdk::mcp::OutputTrust::Trusted);
    }

    #[test]
    fn lookup_route_is_a_read_post_in_the_contract() {
        let routes = crate::http::routes(&None);
        let route = routes
            .iter()
            .find(|route| route.path == "/assets/lookup")
            .expect("the lookup route exists");

        assert_eq!(route.method, http::Method::POST);
        assert_eq!(route.meta.scope, stube_sdk::route::ScopeLevel::Read);
        assert_eq!(route.meta.idempotency, stube_sdk::IdempotencyMode::None);
        let operation = serde_json::to_value(&route.op).unwrap();
        assert_eq!(operation["operationId"], "lookupAssets");
        assert_eq!(
            operation["requestBody"]["content"]["application/json"]["schema"]["$ref"],
            "#/components/schemas/PhotosLookupRequest"
        );
        assert!(route.components.schemas.contains_key("PhotosLookupResult"));
        for status in ["200", "400", "403"] {
            assert!(
                operation["responses"][status].is_object(),
                "documents {status}"
            );
        }
    }
}
