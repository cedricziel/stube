use super::{PATH, item};
use crate::summaries;
use crate::{Book, Card};
use axum::{
    Extension,
    body::Body,
    extract::State,
    response::Response,
    routing::{post, put},
};
use http::Method;
use serde::Deserialize;
use serde_json::{Value, json};
use stube_sdk::{
    Contributions, CoreProblem, FieldError, IdempotencyCompletion, ModuleCtx, ModuleError, Problem,
    RouteMeta, RouteSpec, StoredResponse,
    http::{HouseholdPrincipal, Json},
    mcp::{OutputTrust, ToolAnnotations, ToolCallCtx, ToolReplay, ToolSpec},
    route::IdempotencyMode,
};
use uuid::Uuid;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Create {
    name: String,
    phone: String,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Edit {
    href: String,
    revision: Uuid,
    phone: String,
}

fn invalid() -> Problem {
    Problem::validation([FieldError::new(
        "",
        "Check the contact name, number and revision.",
    )])
}

fn number(raw: &str) -> Result<&str, Problem> {
    let s = raw.trim();
    if s.len() > 64
        || !s.bytes().any(|b| b.is_ascii_digit())
        || !s
            .bytes()
            .all(|b| b.is_ascii_digit() || b"+ ()-.*#".contains(&b))
    {
        return Err(invalid());
    }
    Ok(s)
}

fn new_card(uid: Uuid, input: &Create) -> Result<String, Problem> {
    let name = input.name.trim();
    if name.is_empty() || name.chars().any(char::is_control) || name.chars().count() > 128 {
        return Err(invalid());
    }
    let name = name
        .replace('\\', "\\\\")
        .replace(',', "\\,")
        .replace(';', "\\;");
    let phone = number(&input.phone)?;
    Ok(format!(
        "BEGIN:VCARD\r\nVERSION:3.0\r\nUID:{uid}\r\nFN:{name}\r\nN:{name};;;;\r\nTEL:{phone}\r\nEND:VCARD\r\n"
    ))
}

fn corrected(card: &Card<'_>, phone: &str) -> Result<String, Problem> {
    let phone = number(phone)?;
    let mut source = card.source().to_owned();
    if let Some(line) = card.first_phone() {
        if line.params().any(|(key, value)| {
            key.eq_ignore_ascii_case("encoding")
                || (key.eq_ignore_ascii_case("value")
                    && !value.eq_ignore_ascii_case("phone-number"))
        }) {
            return Err(invalid());
        }
        let header = line.text.len() - line.value().ok_or_else(invalid)?.len();
        let end = source[line.range.clone()].trim_end().len();
        let span = line.range.start..line.range.start + end;
        source.replace_range(span, &format!("{}{phone}", &line.text[..header]));
    } else {
        let at = source.trim_end().len() - "END:VCARD".len();
        source.insert_str(at, &format!("TEL:{phone}\r\n"));
    }
    Ok(source)
}

async fn save(book: &mut Book, create: bool, input: Value) -> Result<Value, Problem> {
    let (href, revision, source) = if create {
        let input: Create = serde_json::from_value(input).map_err(|_| invalid())?;
        let uid = Uuid::now_v7();
        (format!("{uid}.vcf"), None, new_card(uid, &input)?)
    } else {
        let edit: Edit = serde_json::from_value(input).map_err(|_| invalid())?;
        let (_, original) = book
            .get(&edit.href)
            .await?
            .filter(|(tag, _)| *tag == edit.revision)
            .ok_or_else(|| Problem::core(CoreProblem::PreconditionFailed))?;
        let card = Card::parse(&original).ok_or_else(invalid)?;
        (
            edit.href,
            Some(edit.revision),
            corrected(&card, &edit.phone)?,
        )
    };
    let card = Card::parse(&source).ok_or_else(invalid)?;
    let tag = match revision {
        None => book.create(&href, &card).await?,
        Some(expected) => book.replace(&href, expected, &card).await?,
    };
    Ok(item(&href, tag, &summaries::of(&card)))
}

pub(super) async fn tool(
    ctx: &ModuleCtx,
    call: &dyn ToolCallCtx,
    action: &str,
    args: Value,
) -> Result<Value, Problem> {
    let create = match action {
        "create_card" => true,
        "update_phone" => false,
        _ => return Err(Problem::core(CoreProblem::NotFound)),
    };
    let mut book = Book::open(ctx, call.principal(), true).await?;
    if let Some(ToolReplay::Stored(value)) = call.replay() {
        book.commit().await?;
        return Ok(value.clone());
    }
    let value = save(&mut book, create, args).await?;
    if let Some(ticket) = call.replay() {
        ticket.complete(&mut book.tx, &value).await?;
    }
    book.commit().await?;
    Ok(value)
}

async fn write(
    State(ctx): State<ModuleCtx>,
    p: HouseholdPrincipal,
    method: Method,
    completion: Option<Extension<IdempotencyCompletion>>,
    replay: Option<Extension<StoredResponse>>,
    Json(input): Json<Value>,
) -> Result<Response, Problem> {
    let mut book = Book::open(&ctx, &p, true).await?;
    let stored = if let Some(Extension(stored)) = replay {
        stored
    } else {
        let create = method == Method::POST;
        let result = save(&mut book, create, input).await?;
        let stored = StoredResponse {
            status: if create { 201 } else { 200 },
            headers: vec![("content-type".into(), "application/json".into())],
            body: serde_json::to_vec(&result)
                .map_err(|e| Problem::internal(&e))?
                .into(),
        };
        if let Some(Extension(ticket)) = completion {
            ticket.complete(book.tx.conn(), &stored).await?;
        }
        stored
    };
    book.commit().await?;
    let mut response = Response::builder()
        .status(stored.status)
        .header("content-type", "application/json")
        .body(Body::from(stored.body.clone()))
        .map_err(|e| Problem::internal(&e))?;
    response.extensions_mut().insert(stored);
    Ok(response)
}

pub(super) fn contribute(out: &mut Contributions, item: &Value) -> Result<(), ModuleError> {
    let phone = json!({"type":"string","maxLength":64});
    let create = json!({"type":"object","additionalProperties":false,"required":["name","phone"],"properties":{
        "name":{"type":"string","maxLength":128},"phone":phone}});
    let edit = json!({"type":"object","additionalProperties":false,"required":["href","revision","phone"],"properties":{
        "href":{"type":"string"},"revision":{"type":"string","format":"uuid"},"phone":phone}});
    for (action, title, id, method, path, schema, status, handler) in [
        (
            "create_card",
            "Create shared contact",
            "createSharedContact",
            Method::POST,
            PATH,
            create,
            "201",
            post(write),
        ),
        (
            "update_phone",
            "Change first shared phone number",
            "updateSharedPhone",
            Method::PUT,
            "/cards/phone",
            edit,
            "200",
            put(write),
        ),
    ] {
        let op=serde_json::from_value(json!({"operationId":id,"tags":["contacts"],
            "requestBody":{"required":true,"content":{"application/json":{"schema":schema}}},
            "responses":{(status):{"description":title,"content":{"application/json":{"schema":item}}}}}))
            .map_err(|e|ModuleError(e.to_string()))?;
        let meta = RouteMeta::rest(&method).with_idempotency(IdempotencyMode::ReplayAuthorized);
        out.add(
            ToolSpec::builder(
                action,
                title,
                "Save a contact number visible to all household members except guests.",
            )
            .input_schema(schema)
            .output_schema(item.clone())
            .output_trust(OutputTrust::UserControlled)
            .transactional_replay()
            .annotations(ToolAnnotations::new(
                false,
                method == Method::PUT,
                false,
                false,
            ))
            .rest_counterpart(method.as_str(), path)
            .build()
            .map_err(|e| ModuleError(e.to_string()))?,
        );
        out.add(RouteSpec::new(1, method, path, handler, op).with_meta(meta));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn corrects_only_the_first_number() {
        let source = "BEGIN:VCARD\r\nVERSION:3.0\r\nUID:1\r\nFN:Shop\r\nN:Shop;;;;\r\nitem.TEL;X-LABEL=\"a:b\":123\r\n 45\r\nTEL:456\r\nX-KEEP:abc\r\n def\r\nEND:VCARD\r\n";
        let card = Card::parse(source).unwrap();
        assert_eq!(
            corrected(&card, "789").unwrap(),
            source.replace("123\r\n 45", "789")
        );
        assert!(corrected(&card, "123\r\nNOTE:injected").is_err());
        let uri = source.replace("item.TEL;", "item.TEL;VALUE=uri;");
        let imported = Card::parse(&uri).unwrap();
        assert!(corrected(&imported, "789").is_err());
        assert_eq!(imported.source(), uri);
        let missing = source.replace("TEL", "X-TEL");
        let card = Card::parse(&missing).unwrap();
        assert_eq!(
            corrected(&card, "789").unwrap(),
            missing.replace("END:VCARD", "TEL:789\r\nEND:VCARD")
        );
    }

    #[test]
    fn create_escapes_text_and_rejects_an_extra_field() {
        let mut input = Create {
            name: "Shop; West, \\ Main".into(),
            phone: "123".into(),
        };
        let source = new_card(Uuid::nil(), &input).unwrap();
        let card = Card::parse(&source).unwrap();
        assert_eq!(card.summary().name, input.name);
        input.name = "Shop\nNOTE:injected".into();
        assert!(new_card(Uuid::nil(), &input).is_err());
    }
}
