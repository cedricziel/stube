//! `CalDAV` for tasks: the lists as collections of files, so that the phone's own app shows
//! them. The names and limits are those of `/dav/calendar/`.
//!
//! A list that the caller cannot use is missing, as if it had never been there. That comes
//! before any `ETag` is looked at, so an old one tells nothing after access ended.

mod report;
mod write;

use axum::{
    Extension,
    body::{Body, to_bytes},
    extract::State,
    response::{IntoResponse, Response},
    routing::any,
};
use http::{
    HeaderMap, Method, StatusCode as Status, Uri,
    header::{CONTENT_LENGTH, CONTENT_TYPE},
};
use stube_dav::{
    Depth, Multistatus, PropFindMode, PropName, PropStat, Property, Response as Entry, Write,
    need_privileges, parse_depth, parse_propfind, privileges,
};
use stube_ical::Timestamp;
use stube_sdk::{
    ETag, IfMatch, IfNoneMatch, ModuleCtx, Principal, PrincipalKind, Problem, ProtocolSpec,
    db::sqlx,
};
use uuid::Uuid;

use crate::{
    deletions::Kind,
    phone::on_one_line,
    store::{Hold, Store, failed},
};

const HOME: &str = "/dav/tasks/";
const ME: &str = "/dav/tasks/me/";
/// Everyone's own list has this address. Whose it is depends on who asks.
const PRIVATE: &str = "/dav/tasks/private/";
const CAL: &str = "urn:ietf:params:xml:ns:caldav";
const ICAL: &str = "text/calendar; charset=utf-8";
/// So many tasks of one list fit on a phone.
const MAX_TASKS: usize = 5_000;

pub(super) fn routes() -> [ProtocolSpec; 2] {
    [
        ProtocolSpec::new(HOME, any(handle)),
        ProtocolSpec::new("/dav/tasks/{*path}", any(handle)),
    ]
}

/// A list that the caller may use, at its address.
struct Folder {
    id: Uuid,
    name: String,
    /// Which tasks name no list and belong to this one: `shopping` or `chores`.
    legacy: Option<String>,
    path: String,
    /// Whether this person and the phone's password may change it.
    writes: bool,
}

impl Folder {
    /// The name of a file in this list, whether or not there is one.
    fn name<'a>(&self, path: &'a str) -> Option<&'a str> {
        let name = path.strip_prefix(self.path.as_str())?;
        let plain = |byte: u8| byte.is_ascii_alphanumeric() || b"-_.~".contains(&byte);
        let fits = (5..=255).contains(&name.len()) && name.bytes().all(plain);
        (fits && name.strip_suffix(".ics").is_some()).then_some(name)
    }
}

/// The task that a file is about.
fn task_of(name: &str) -> Option<Uuid> {
    let id = Uuid::parse_str(name.strip_suffix(".ics")?).ok()?;
    (file_name(id) == name).then_some(id)
}

/// A task as a phone gets it.
struct File {
    kind: Kind,
    id: Uuid,
    revision: i64,
    href: String,
    uid: String,
    title: String,
    /// `None` when the answer has no room for it.
    text: Option<String>,
}

impl File {
    fn tag(&self) -> String {
        tag(self.id, self.revision)
    }
}

fn file_name(id: Uuid) -> String {
    format!("{id}.ics")
}

/// Every change of a task raises its revision, and a moved one has another ID.
fn tag(id: Uuid, revision: i64) -> String {
    format!("{id}-{revision}")
}

/// The files of one list. Tasks in the household's first two lists can name none. One that no
/// phone has written is called like its ID.
const LISTING: &str = "SELECT coalesce(p.href,t.id || '.ics') AS href,t.id,t.revision
      FROM shopping_items t LEFT JOIN phone_tasks p
        ON p.household_id=t.household_id AND p.item_id=t.id
      WHERE t.deleted_at IS NULL AND (t.list_id=$1 OR ($2='shopping' AND t.list_id IS NULL))
    UNION ALL SELECT coalesce(p.href,t.id || '.ics'),t.id,t.revision
      FROM chores t LEFT JOIN phone_tasks p
        ON p.household_id=t.household_id AND p.chore_id=t.id
      WHERE t.deleted_at IS NULL AND (t.list_id=$1 OR ($2='chores' AND t.list_id IS NULL))
    ORDER BY href LIMIT $3";

/// The named files, `$3`, or the tasks in `$4` that have no other name. The texts together
/// are not longer than `$5`. One that is made from its fields is always short.
const FILES: &str = "SELECT weekly,id,revision,href,uid,title,done,due,changed,total<=$5,
        CASE WHEN total<=$5 THEN ical END
      FROM (SELECT *,sum(coalesce(octet_length(ical),1500)) OVER (ORDER BY href) AS total FROM (
        SELECT false AS weekly,t.id,t.revision,coalesce(p.href,t.id || '.ics') AS href,
          coalesce(p.uid,t.id::text) AS uid,t.label AS title,t.checked AS done,
          NULL::text AS due,extract(epoch FROM t.updated_at)::bigint AS changed,p.ical
        FROM shopping_items t LEFT JOIN phone_tasks p
          ON p.household_id=t.household_id AND p.item_id=t.id
        WHERE t.deleted_at IS NULL AND (t.list_id=$1 OR ($2='shopping' AND t.list_id IS NULL))
          AND (p.href=ANY($3) OR (p.href IS NULL AND t.id=ANY($4)))
        UNION ALL SELECT true,t.id,t.revision,coalesce(p.href,t.id || '.ics'),
          coalesce(p.uid,t.id::text),t.title,false,
          t.due_on::text,extract(epoch FROM t.updated_at)::bigint,p.ical
        FROM chores t LEFT JOIN phone_tasks p
          ON p.household_id=t.household_id AND p.chore_id=t.id
        WHERE t.deleted_at IS NULL AND (t.list_id=$1 OR ($2='chores' AND t.list_id IS NULL))
          AND (p.href=ANY($3) OR (p.href IS NULL AND t.id=ANY($4)))
      ) AS found) AS measured ORDER BY href";

impl Store {
    /// The lists that the caller may use now, without deleted ones.
    async fn folders(&mut self, writes: bool) -> Result<Vec<Folder>, Problem> {
        let rows: Vec<(Uuid, String, Option<String>)> = sqlx::query_as(
            "SELECT id,name,legacy FROM lists WHERE id=ANY($1) AND deleted_at IS NULL ORDER BY id",
        )
        .bind(self.lists().to_vec())
        .fetch_all(self.tx.conn())
        .await
        .map_err(failed)?;
        let folder = |(id, name, legacy)| Folder {
            path: if self.is_private(id) {
                PRIVATE.to_owned()
            } else {
                format!("{HOME}{id}/")
            },
            id,
            name,
            legacy,
            writes: writes && self.changes(Some(id)),
        };
        Ok(rows.into_iter().map(folder).collect())
    }

    /// The names and versions of the files in a list.
    async fn listing(&mut self, folder: &Folder) -> Result<Vec<(String, String)>, Status> {
        let most = i64::try_from(MAX_TASKS).unwrap_or(i64::MAX);
        let rows: Vec<(String, Uuid, i64)> = sqlx::query_as(LISTING)
            .bind(folder.id)
            .bind(folder.legacy.as_deref())
            .bind(most + 1)
            .fetch_all(self.tx.conn())
            .await
            .map_err(|_| Status::INTERNAL_SERVER_ERROR)?;
        if rows.len() > MAX_TASKS {
            return Err(Status::INSUFFICIENT_STORAGE);
        }
        let named = |(href, id, revision)| (href, tag(id, revision));
        Ok(rows.into_iter().map(named).collect())
    }

    /// The named files, with not more than `room` bytes of text together.
    async fn files(
        &mut self,
        folder: &Folder,
        names: &[String],
        room: usize,
    ) -> Result<Vec<File>, Status> {
        type Row = (
            bool,
            Uuid,
            i64,
            String,
            String,
            String,
            bool,
            Option<String>,
            i64,
            bool,
            Option<String>,
        );
        let tasks: Vec<_> = names.iter().filter_map(|name| task_of(name)).collect();
        let rows: Vec<Row> = sqlx::query_as(FILES)
            .bind(folder.id)
            .bind(folder.legacy.as_deref())
            .bind(names)
            .bind(tasks)
            .bind(i64::try_from(room).unwrap_or(i64::MAX))
            .fetch_all(self.tx.conn())
            .await
            .map_err(|_| Status::INTERNAL_SERVER_ERROR)?;
        let file = |row: Row| {
            let (weekly, id, revision, href, uid, title, done, due, changed, fits, ical) = row;
            let text = match ical {
                None if fits => {
                    let day = due.as_deref().and_then(stube_ical::day);
                    let at = Timestamp::from_second(changed).ok()?;
                    let title = on_one_line(&title);
                    Some(stube_ical::create_task(&uid, at, &title, done, day).ok()?)
                }
                ical => ical,
            };
            Some(File {
                kind: if weekly { Kind::Chore } else { Kind::Item },
                id,
                revision,
                href,
                uid,
                title,
                text,
            })
        };
        let files: Option<Vec<_>> = rows.into_iter().map(file).collect();
        files.ok_or(Status::INTERNAL_SERVER_ERROR)
    }

    /// Changes with every name and version in a list, so that a phone need not list one that
    /// is as it was. The caller goes in, so that two people cannot compare what they see.
    async fn ctag(&mut self, folder: &Folder) -> Result<Property, Status> {
        let mut seen = self.caller.to_string();
        for (href, tag) in self.listing(folder).await? {
            for part in ["\n", &href, " ", &tag] {
                seen.push_str(part);
            }
        }
        let digest = blake3::hash(seen.as_bytes()).to_hex();
        Ok(Property::text(ctag_name(), digest.as_str()))
    }
}

async fn handle(
    State(ctx): State<ModuleCtx>,
    Extension(principal): Extension<Principal>,
    method: Method,
    uri: Uri,
    (headers, matching, none): (HeaderMap, IfMatch, IfNoneMatch),
    body: Body,
) -> Response {
    let request = Request {
        method,
        uri,
        headers,
        matching,
        none,
    };
    match answer(&ctx, &principal, request, body).await {
        Ok(response) => response,
        Err(status) => status.into_response(),
    }
}

struct Request {
    method: Method,
    uri: Uri,
    headers: HeaderMap,
    matching: IfMatch,
    none: IfNoneMatch,
}

async fn answer(
    ctx: &ModuleCtx,
    principal: &Principal,
    request: Request,
    body: Body,
) -> Result<Response, Status> {
    if principal.kind() != PrincipalKind::User || !principal.scopes().has("tasks:read") {
        return Err(Status::FORBIDDEN);
    }
    let method = request.method.as_str();
    let writes = principal.scopes().has("tasks:write");
    if matches!(method, "PUT" | "DELETE") && !writes {
        return Err(Status::FORBIDDEN);
    }
    let limit = match method {
        "PUT" => stube_ical::MAX_BYTES,
        // Room for 200 names.
        "REPORT" => 64 << 10,
        _ => 4 << 10,
    };
    let body = to_bytes(body, limit)
        .await
        .map_err(|_| Status::PAYLOAD_TOO_LARGE)?;
    let refused = |problem: Problem| problem.status();
    let hold = if matches!(method, "PUT" | "DELETE") {
        Hold::Together
    } else {
        Hold::Nothing
    };
    let mut store = Store::holding(ctx, principal, hold)
        .await
        .map_err(refused)?;
    // Lists are added in Stube, which says who sees them. The answer comes before the
    // address, so that it does not tell which ones are taken.
    if matches!(method, "MKCALENDAR" | "MKCOL") {
        return Err(Status::FORBIDDEN);
    }
    let path = request.uri.path();
    if method == "PROPFIND" && path == HOME && store.household {
        crate::lists::originals(ctx, &mut store.tx)
            .await
            .map_err(refused)?;
        // They were made now, so the caller's lists are read again.
        store.tx.commit().await.map_err(refused)?;
        store = Store::open(ctx, principal).await.map_err(refused)?;
    }
    let mut folders = store.folders(writes).await.map_err(refused)?;
    let above = matches!(path, HOME | ME);
    let folder = if above {
        None
    } else {
        let at = folders
            .iter()
            .position(|folder| path.starts_with(&folder.path));
        Some(folders.swap_remove(at.ok_or(Status::NOT_FOUND)?))
    };
    if let Some(folder) = folder.as_ref().filter(|folder| !folder.writes)
        && let Some(refusal) = only_seen(&mut store, folder, method, path).await?
    {
        return Ok(refusal);
    }
    let response = match (method, &folder) {
        ("OPTIONS", _) => options(),
        ("PROPFIND", None) => above_lists(&mut store, &request, &folders, &body).await?,
        ("PROPFIND", Some(folder)) => find(&mut store, &request, folder, &body).await?,
        ("REPORT", Some(folder)) if folder.path == path => {
            report::report(&mut store, folder, &body).await?
        }
        // The name of a list is changed in Stube.
        ("PROPPATCH", Some(folder)) if folder.path == path => return Err(Status::FORBIDDEN),
        ("GET" | "HEAD", Some(folder)) => download(&mut store, folder, &request).await?,
        ("GET" | "HEAD", None) => return Err(Status::NOT_FOUND),
        ("PUT", Some(folder)) => write::upload(ctx, &mut store, folder, &request, &body).await?,
        ("DELETE", Some(folder)) => write::remove(ctx, &mut store, folder, &request).await?,
        ("DELETE", None) => return Err(Status::FORBIDDEN),
        _ => return Err(Status::METHOD_NOT_ALLOWED),
    };
    store.tx.commit().await.map_err(refused)?;
    Ok(response)
}

/// Why a change is refused in a list that the caller can only see.
async fn only_seen(
    store: &mut Store,
    folder: &Folder,
    method: &str,
    path: &str,
) -> Result<Option<Response>, Status> {
    let (write, at) = match method {
        "DELETE" => (Write::Unbind, folder.path.as_str()),
        "PUT" => {
            folder.name(path).ok_or(Status::NOT_FOUND)?;
            match found(store, folder, path).await {
                Ok(_) => (Write::Content, path),
                Err(Status::NOT_FOUND) => (Write::Bind, folder.path.as_str()),
                Err(status) => return Err(status),
            }
        }
        _ => return Ok(None),
    };
    Ok(Some(task_error(&need_privileges(write, at))))
}

fn options() -> Response {
    (
        Status::NO_CONTENT,
        [
            ("dav", "1, calendar-access"),
            ("allow", "OPTIONS, PROPFIND, REPORT, GET, HEAD, PUT, DELETE"),
        ],
    )
        .into_response()
}

fn xml(result: &Multistatus) -> Response {
    (
        Status::MULTI_STATUS,
        [(CONTENT_TYPE, "application/xml; charset=utf-8")],
        result.render(),
    )
        .into_response()
}

fn task_error(element: &str) -> Response {
    (
        Status::FORBIDDEN,
        [(CONTENT_TYPE, "application/xml; charset=utf-8")],
        format!(r#"<D:error xmlns:D="DAV:" xmlns:C="{CAL}">{element}</D:error>"#),
    )
        .into_response()
}

fn ctag_name() -> PropName {
    PropName::new("http://calendarserver.org/ns/", "getctag")
}

fn asks_ctag(mode: &PropFindMode) -> bool {
    matches!(mode, PropFindMode::Prop(names) if names.contains(&ctag_name()))
}

/// What a phone needs to find its way, for a page or a list.
fn page(label: &str, kind: &str) -> Vec<Property> {
    let link = |name, path: &str| Property::xml(name, format!("<D:href>{path}</D:href>"));
    vec![
        Property::xml(PropName::dav("resourcetype"), kind),
        Property::text(PropName::dav("displayname"), label),
        link(PropName::dav("current-user-principal"), ME),
        link(PropName::dav("principal-URL"), ME),
        link(PropName::new(CAL, "calendar-home-set"), HOME),
    ]
}

/// A list with its name and what the caller may do there.
fn collection(folder: &Folder) -> Vec<Property> {
    let kind = format!(r#"<D:collection/><C:calendar xmlns:C="{CAL}"/>"#);
    let mut props = page(&on_one_line(&folder.name), &kind);
    let reports = ["calendar-query", "calendar-multiget"].map(|name| {
        format!(
            r#"<D:supported-report><D:report><C:{name} xmlns:C="{CAL}"/></D:report></D:supported-report>"#
        )
    });
    props.push(Property::xml(
        PropName::dav("supported-report-set"),
        reports.concat(),
    ));
    props.push(Property::xml(
        PropName::new(CAL, "supported-calendar-component-set"),
        format!(r#"<C:comp xmlns:C="{CAL}" name="VTODO"/>"#),
    ));
    props.push(Property::text(
        PropName::new(CAL, "max-resource-size"),
        stube_ical::MAX_BYTES.to_string(),
    ));
    props.push(privileges(folder.writes));
    props
}

fn properties(tag: &str) -> Vec<Property> {
    vec![
        Property::empty(PropName::dav("resourcetype")),
        Property::text(PropName::dav("getetag"), format!("\"{tag}\"")),
        Property::text(PropName::dav("getcontenttype"), ICAL),
    ]
}

fn entry(path: &str, mut props: Vec<Property>, mode: &PropFindMode) -> Entry {
    let mut absent = Vec::new();
    match mode {
        PropFindMode::AllProp => {}
        PropFindMode::PropName => props.iter_mut().for_each(|prop| prop.value = None),
        PropFindMode::Prop(names) => {
            let known = |name: &PropName| props.iter().any(|prop| prop.name == *name);
            absent.extend(names.iter().filter(|name| !known(name)).cloned());
            props.retain(|prop| names.contains(&prop.name));
        }
    }
    let mut stats = Vec::new();
    if !props.is_empty() || absent.is_empty() {
        stats.push(PropStat::ok(props));
    }
    if !absent.is_empty() {
        let absent = absent.into_iter().map(Property::empty).collect();
        stats.push(PropStat::failed(Status::NOT_FOUND, absent));
    }
    Entry::props(path, stats)
}

/// What is asked for, and whether also for what is inside.
fn asked(headers: &HeaderMap, body: &[u8]) -> Result<(PropFindMode, bool), Status> {
    let depth = headers.get("depth").and_then(|value| value.to_str().ok());
    let depth = parse_depth(depth).map_err(|_| Status::BAD_REQUEST)?;
    if depth == Depth::Infinity {
        return Err(Status::FORBIDDEN);
    }
    let mode = parse_propfind(body).map_err(|_| Status::BAD_REQUEST)?.mode;
    let long = |name: &PropName| name.namespace.len() + name.name.len() > 256;
    if matches!(&mode, PropFindMode::Prop(names) if names.len() > 32 || names.iter().any(long)) {
        return Err(Status::PAYLOAD_TOO_LARGE);
    }
    Ok((mode, depth == Depth::One))
}

async fn list_entry(
    store: &mut Store,
    folder: &Folder,
    mode: &PropFindMode,
) -> Result<Entry, Status> {
    let mut props = collection(folder);
    if asks_ctag(mode) {
        props.push(store.ctag(folder).await?);
    }
    Ok(entry(&folder.path, props, mode))
}

async fn above_lists(
    store: &mut Store,
    request: &Request,
    folders: &[Folder],
    body: &[u8],
) -> Result<Response, Status> {
    let (mode, deep) = asked(&request.headers, body)?;
    let mut result = Multistatus::new();
    if request.uri.path() == ME {
        result.push(entry(ME, page("Me", "<D:principal/>"), &mode));
        return Ok(xml(&result));
    }
    result.push(entry(HOME, page("Tasks", "<D:collection/>"), &mode));
    if deep {
        for folder in folders {
            result.push(list_entry(store, folder, &mode).await?);
        }
    }
    Ok(xml(&result))
}

async fn find(
    store: &mut Store,
    request: &Request,
    folder: &Folder,
    body: &[u8],
) -> Result<Response, Status> {
    let path = request.uri.path();
    let (mode, deep) = asked(&request.headers, body)?;
    let mut result = Multistatus::new();
    if folder.path != path {
        let file = found(store, folder, path).await?;
        result.push(entry(path, properties(&file.tag()), &mode));
        return Ok(xml(&result));
    }
    result.push(list_entry(store, folder, &mode).await?);
    if deep {
        for (href, tag) in store.listing(folder).await? {
            let path = format!("{path}{href}");
            result.push(entry(&path, properties(&tag), &mode));
        }
    }
    Ok(xml(&result))
}

async fn found(store: &mut Store, folder: &Folder, path: &str) -> Result<File, Status> {
    let name = folder.name(path).ok_or(Status::NOT_FOUND)?.to_owned();
    let mut files = store.files(folder, &[name], usize::MAX).await?;
    files.pop().ok_or(Status::NOT_FOUND)
}

async fn download(
    store: &mut Store,
    folder: &Folder,
    request: &Request,
) -> Result<Response, Status> {
    let file = found(store, folder, request.uri.path()).await?;
    let tag = ETag::new(file.tag()).ok_or(Status::INTERNAL_SERVER_ERROR)?;
    let refused = |problem: Problem| problem.status();
    request.matching.check(&tag).map_err(refused)?;
    if let Err(unchanged) = request.none.check(&tag) {
        return Ok(unchanged.into_response());
    }
    let text = file.text.ok_or(Status::INTERNAL_SERVER_ERROR)?;
    let length = text.len().to_string();
    let head = request.method == Method::HEAD;
    let text = if head { String::new() } else { text };
    let headers = [(CONTENT_TYPE, ICAL), (CONTENT_LENGTH, &length)];
    Ok((tag, headers, text).into_response())
}
