//! `GET /files/{id}/text` and `files_read_text`: the text of an office document (change
//! `files-open-known-types`, design D4).
//!
//! The file is copied to scratch and read by `stube-document-text` in the sandbox launcher.
//! Nothing of it is parsed in the server, stored or logged. One document is read at a time; who
//! comes meanwhile is told to ask again. The job in [`crate::pdf_text`] runs the same reader for
//! search.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use axum::Json;
use axum::extract::{Path as UrlPath, State};
use axum::response::{IntoResponse as _, Response};
use axum::routing::get;
use futures_util::StreamExt as _;
use http::header::RETRY_AFTER;
use http::{HeaderValue, Method, StatusCode};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use stube_sandbox::{Failure, Limits, Request};
use stube_sdk::mcp::{IncompleteTool, OutputTrust, ToolAnnotations, ToolSpec};
use stube_sdk::openapi::openapi::path::OperationBuilder;
use stube_sdk::openapi::openapi::{ComponentsBuilder, ContentBuilder, Ref, ResponseBuilder};
use stube_sdk::openapi::{PartialSchema as _, ToSchema};
use stube_sdk::scope::TxScope;
use stube_sdk::{
    ByteRange, ByteStream, CoreProblem, ModuleCtx, Principal, PrincipalKind, Problem, RouteMeta,
    RouteSpec,
};
use tokio::io::AsyncWriteExt as _;
use tokio::sync::{OwnedSemaphorePermit, Semaphore, oneshot};
use uuid::Uuid;

use crate::config::FilesConfig;
use crate::content_text::MAX_TEXT_BYTES;
use crate::download::{authorized_file, essence, owner_of, safety};

/// The largest file that is read.
const MAX_FILE: u64 = crate::content_text::MAX_OFFICE_BYTES.unsigned_abs();
const LIMITS: Limits = Limits {
    timeout: Duration::from_secs(10),
    memory_bytes: 256 * 1024 * 1024,
    // The reader stops at 1 MiB; this leaves room for the end of its JSON.
    output_bytes: 1024 * 1024 + 64 * 1024,
    allow_weak_sandbox: false,
};
/// How long a client waits before it asks again, in seconds.
const RETRY: HeaderValue = HeaderValue::from_static("3");
const PROGRAM: &str = "stube-document-text";

/// Lets one document be read at a time on this server.
#[derive(Debug, Clone)]
pub(crate) struct Gate(Arc<Semaphore>);

impl Default for Gate {
    fn default() -> Self {
        Self(Arc::new(Semaphore::new(1)))
    }
}

/// The text of a document. Pictures, page layout and list numbers are missing. A sheet of a
/// workbook is a heading with its name and a table; the title of a slide is a heading.
#[derive(Debug, Serialize, Deserialize, ToSchema)]
#[schema(as = FilesDocumentText)]
struct DocumentText {
    /// Its parts, in reading order.
    blocks: Vec<Block>,
    /// The document goes on after the last part.
    truncated: bool,
}

/// One part of a document.
#[derive(Debug, Serialize, Deserialize, ToSchema)]
#[schema(as = FilesDocumentBlock)]
#[serde(tag = "kind", rename_all = "lowercase")]
enum Block {
    /// A heading; level 1 is the highest.
    Heading { level: u8, text: String },
    /// A paragraph.
    Paragraph { text: String },
    /// An item of a list; level 1 is the outermost list.
    Item { level: u8, text: String },
    /// A table, row by row.
    Table { rows: Vec<Vec<String>> },
}

/// What a request gets.
enum Answer {
    Text(DocumentText),
    /// Another document is being read.
    Waiting,
}

/// The one service behind the route and the tool.
async fn read(
    ctx: &ModuleCtx,
    gate: &Gate,
    principal: &Principal,
    id: Uuid,
) -> Result<Answer, Problem> {
    // The text is for signed-in members: a link visitor gets the file as it is.
    if principal.kind() == PrincipalKind::Link {
        return Err(Problem::core(CoreProblem::NotFound));
    }
    let scope = TxScope::from_principal(principal)?;
    let (node, hash) = authorized_file(ctx, principal, &scope, id).await?;
    if !readable(node.media_type(), &node.name) {
        return Err(no_text());
    }
    let reader = ctx
        .config::<FilesConfig>()
        .ok()
        .and_then(|config| Reader::from_config(&config))
        .ok_or_else(no_text)?;
    let Ok(permit) = Arc::clone(&gate.0).try_acquire_owned() else {
        return Ok(Answer::Waiting);
    };
    let blob = ctx
        .blobs()
        .map_err(|error| Problem::internal(&error))?
        .read(&scope, &owner_of(id)?, &hash, ByteRange::Full)
        .await
        .map_err(Problem::from)?;
    if blob.meta.size > MAX_FILE {
        return Err(no_text());
    }
    // A task of its own, so that it can stop the program and clean up when the caller leaves:
    // dropping `_stay` tells it.
    let (_stay, left) = oneshot::channel();
    tokio::spawn(run(ctx.clone(), reader, blob.body, left, permit))
        .await
        .map_err(|error| Problem::internal(&error))?
        .map(Answer::Text)
}

/// The types there is a reader for, and the names files of an unknown type have.
/// `content_text::pending_at` asks for the same ones.
pub(crate) const TYPES: [&str; 6] = [
    "application/vnd.openxmlformats-officedocument.wordprocessingml.document",
    "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet",
    "application/vnd.openxmlformats-officedocument.presentationml.presentation",
    "application/vnd.oasis.opendocument.text",
    "application/vnd.oasis.opendocument.spreadsheet",
    "application/vnd.oasis.opendocument.presentation",
];
pub(crate) const EXTENSIONS: [&str; 6] = ["docx", "xlsx", "pptx", "odt", "ods", "odp"];

/// Whether there is a reader for this type. The program looks at the content itself.
pub(crate) fn readable(media_type: &str, name: &str) -> bool {
    TYPES.contains(&essence(media_type).as_str())
        || Path::new(name).extension().is_some_and(|extension| {
            EXTENSIONS
                .iter()
                .any(|known| extension.eq_ignore_ascii_case(known))
        })
}

/// Reads `body` in a scratch directory of its own, and removes that.
async fn run(
    ctx: ModuleCtx,
    reader: Reader,
    body: ByteStream,
    left: oneshot::Receiver<()>,
    permit: OwnedSemaphorePermit,
) -> Result<DocumentText, Problem> {
    let scratch = ctx.scratch().map_err(|error| Problem::internal(&error))?;
    let directory = format!("files-document-text-{}", Uuid::now_v7());
    let result = copy_and_read(scratch, &directory, &reader, body, left).await;
    let _ = scratch.remove(&directory).await;
    drop(permit);
    result
}

async fn copy_and_read(
    scratch: &dyn stube_sdk::scratch::Scratch,
    directory: &str,
    reader: &Reader,
    mut body: ByteStream,
    left: oneshot::Receiver<()>,
) -> Result<DocumentText, Problem> {
    let no_room = |_| Problem::core(CoreProblem::InsufficientStorage);
    let source = format!("{directory}/source");
    let mut file = scratch
        .create(&source)
        .await
        .map_err(|_| Problem::core(CoreProblem::InsufficientStorage))?;
    while let Some(chunk) = body.next().await {
        let chunk = chunk.map_err(|error| Problem::internal(&error))?;
        file.write_all(&chunk).await.map_err(no_room)?;
    }
    file.flush().await.map_err(no_room)?;
    drop(file);
    let work = scratch.dir().join(directory).join("work");
    tokio::fs::create_dir(&work).await.map_err(no_room)?;
    let left = async {
        // Only ever ends by being dropped.
        let _ = left.await;
    };
    let json = reader
        .read(&scratch.dir().join(&source), &work, left)
        .await
        .map_err(|failure| match failure {
            Failure::Scratch { .. } | Failure::Retry("scratch-pressure") => {
                Problem::core(CoreProblem::InsufficientStorage)
            }
            _ => no_text(),
        })?;
    serde_json::from_slice(&json).map_err(|_| no_text())
}

/// `stube-document-text`, run through the sandbox launcher.
#[derive(Debug)]
pub(crate) struct Reader {
    runner: PathBuf,
    program: PathBuf,
    allow_weak_sandbox: bool,
}

impl Reader {
    /// `None` when the launcher or the program is not installed.
    pub(crate) fn from_config(config: &FilesConfig) -> Option<Self> {
        let runner = stube_sandbox::resolve_runner(config.sandbox_runner_path.as_deref())?;
        // The image and a build put the program beside the launcher.
        let program = config
            .document_text_path
            .clone()
            .unwrap_or_else(|| runner.with_file_name(PROGRAM));
        stube_sandbox::executable_file(&program).then_some(Self {
            runner,
            program,
            allow_weak_sandbox: config.allow_weak_sandbox,
        })
    }

    pub(crate) async fn read(
        &self,
        input: &Path,
        work: &Path,
        left: impl Future<Output = ()>,
    ) -> Result<Vec<u8>, Failure> {
        let limits = Limits {
            allow_weak_sandbox: self.allow_weak_sandbox,
            ..LIMITS
        };
        let input = input.canonicalize().map_err(|error| Failure::Scratch {
            stage: "input-canonicalize",
            kind: error.kind(),
        })?;
        let request = Request {
            executable: &self.program,
            stage: "document-text",
            input: &input,
            output_dir: work,
            arguments: vec![input.to_string_lossy().into_owned()],
            thumbhash_image: None,
            thumbhash_output: None,
            quiet: true,
        };
        stube_sandbox::run(&self.runner, limits, left, request).await
    }
}

/// The answer for a type without a reader and for a protected, broken or too large file.
fn no_text() -> Problem {
    Problem::module(
        crate::MODULE_ID,
        "no-text",
        StatusCode::NOT_FOUND,
        "There is no text of this file",
    )
}

/// The words of the reader's answer for search, at most [`MAX_TEXT_BYTES`] of them; `None` when
/// it is no answer. Where the text was cut, the word it was cut in is left out: half a word or
/// half a number would be found and be wrong.
pub(crate) fn words(answer: &[u8]) -> Option<String> {
    let document: DocumentText = serde_json::from_slice(answer).ok()?;
    let mut cut = document.truncated;
    let mut words = String::new();
    let texts = document.blocks.into_iter().flat_map(|block| match block {
        Block::Heading { text, .. } | Block::Paragraph { text } | Block::Item { text, .. } => {
            vec![text]
        }
        Block::Table { rows } => rows.into_iter().flatten().collect(),
    });
    for text in texts.filter(|text| !text.trim().is_empty()) {
        if !words.is_empty() {
            // An empty line, so that no word is joined across two paragraphs.
            words.push_str("\n\n");
        }
        words.push_str(&text);
        if words.len() > MAX_TEXT_BYTES {
            crate::pdf_text::cut(&mut words, MAX_TEXT_BYTES);
            cut = true;
            break;
        }
    }
    if cut && let Some(end) = words.rfind(char::is_whitespace) {
        words.truncate(end);
    }
    Some(words)
}

fn waiting() -> Value {
    json!({"waiting": true})
}

/// `files_read_text`.
pub(crate) async fn call(
    ctx: &ModuleCtx,
    gate: &Gate,
    principal: &Principal,
    args: &Value,
) -> Result<Value, Problem> {
    let id = crate::mcp::file_id(args)?;
    match read(ctx, gate, principal, id.uuid()).await? {
        Answer::Text(text) => serde_json::to_value(text).map_err(|e| Problem::internal(&e)),
        Answer::Waiting => Ok(waiting()),
    }
}

pub(crate) fn tool() -> Result<ToolSpec, IncompleteTool> {
    let text = json!({"type":"string"});
    ToolSpec::builder("read_text","Read document text","Reads the text of a DOCX, XLSX, PPTX, ODT, ODS or ODP file by global file ID: headings, paragraphs, list items and tables in order, without pictures and layout. A sheet is a heading with its name and a table of its stored values; the title of a slide is a heading. Hidden sheets are left out. truncated says that the document goes on. waiting says that another document is being read; ask again after a few seconds. Use files_read for other files.")
        .input_schema(json!({"type":"object","required":["id"],"additionalProperties":false,
          "properties":{"id":text}}))
        .output_schema(json!({"type":"object","additionalProperties":false,
          "oneOf":[{"required":["blocks","truncated"]},{"required":["waiting"]}],
          "properties":{"truncated":{"type":"boolean"},"waiting":{"const":true},
          "blocks":{"type":"array","items":{"type":"object","required":["kind"],
            "properties":{"kind":{"enum":["heading","paragraph","item","table"]},
            "level":{"type":"integer"},"text":text,
            "rows":{"type":"array","items":{"type":"array","items":text}}}}}}}))
        .annotations(ToolAnnotations::new(true,false,true,false))
        .output_trust(OutputTrust::UserControlled)
        .rest_counterpart("GET","/files/{id}/text").build()
}

/// The text route of `/api/files/v1`.
pub(crate) fn routes(gate: &Gate) -> Vec<RouteSpec> {
    let gate = gate.clone();
    let handler = move |State(ctx): State<ModuleCtx>,
                        principal: Principal,
                        UrlPath(id): UrlPath<Uuid>| async move {
        let mut answer: Response = match read(&ctx, &gate, &principal, id).await? {
            Answer::Text(text) => Json(text).into_response(),
            Answer::Waiting => (
                StatusCode::ACCEPTED,
                [(RETRY_AFTER, RETRY)],
                Json(waiting()),
            )
                .into_response(),
        };
        safety(answer.headers_mut());
        Ok::<_, Problem>(answer)
    };
    let ok = ResponseBuilder::new()
        .description("The text of the document")
        .content(
            "application/json",
            ContentBuilder::new()
                .schema(Some(Ref::from_schema_name("FilesDocumentText")))
                .build(),
        )
        .build();
    let op = OperationBuilder::new()
        .operation_id(Some("fileText"))
        .summary(Some("Read the text of an office document"))
        .tag("files")
        .response("200", ok)
        .response(
            "202",
            ResponseBuilder::new()
                .description("Another document is being read; ask again after `Retry-After`"),
        )
        .response(
            "404",
            ResponseBuilder::new().description("Not visible, or `urn:stube:problem:files:no-text`"),
        )
        .build();
    let schemas = ComponentsBuilder::new()
        .schema("FilesDocumentText", DocumentText::schema())
        .schema("FilesDocumentBlock", Block::schema())
        .build();
    let route = RouteSpec::new(1, Method::GET, "/files/{id}/text", get(handler), op);
    vec![
        route
            .with_meta(RouteMeta::rest(&Method::GET))
            .with_components(schemas),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    fn answer(blocks: &Value, truncated: bool) -> Vec<u8> {
        json!({"blocks": blocks, "truncated": truncated})
            .to_string()
            .into_bytes()
    }

    #[test]
    fn the_words_of_every_part_are_there_in_order() {
        let blocks = json!([
            {"kind": "heading", "level": 1, "text": "Mietvertrag-"},
            {"kind": "paragraph", "text": "über den Garten"},
            {"kind": "item", "level": 1, "text": "Zaun"},
            {"kind": "table", "rows": [["Miete", ""], ["84,20", "Mai"]]},
        ]);
        let words = crate::pdf_text::clean(&words(&answer(&blocks, false)).unwrap());
        assert_eq!(words, "Mietvertrag- über den Garten Zaun Miete 84,20 Mai");
    }

    #[test]
    fn a_cut_text_ends_with_a_whole_word() {
        let blocks = json!([{"kind": "paragraph", "text": "Die Miete ist 1200"}]);
        assert_eq!(words(&answer(&blocks, true)).unwrap(), "Die Miete ist");
        assert_eq!(
            words(&answer(&blocks, false)).unwrap(),
            "Die Miete ist 1200"
        );

        let long = json!([{"kind": "paragraph", "text": "Bäume ".repeat(MAX_TEXT_BYTES / 6)}]);
        let words = words(&answer(&long, false)).unwrap();
        assert!(words.len() <= MAX_TEXT_BYTES && words.len() > MAX_TEXT_BYTES - 16);
        assert!(words.ends_with(" Bäume"));
    }

    #[test]
    fn an_answer_that_is_none_has_no_words() {
        assert_eq!(words(b"{}"), None);
    }
}
