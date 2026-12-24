//! MCP mutation replay uses the same account, client and household store as REST.

use std::sync::Arc;

use axum::response::IntoResponse as _;
use rmcp::RoleServer;
use rmcp::model::{CallToolResult, ErrorData};
use rmcp::service::RequestContext;
use serde_json::{Value, json};
use stube_sdk::mcp::ToolCallCtx as _;
use stube_sdk::{FieldError, IdemBegin, IdemKey, Idempotency, Problem, StoredResponse};

use crate::audit::{Audit, Outcome, Verdict};
use crate::catalog::View;
use crate::pipeline::{CallCtx, Pipeline, PipelineError, settle};

type Answer = (Result<CallToolResult, ErrorData>, Option<Verdict>);

pub(super) struct Call<'a> {
    pub(super) pipeline: &'a Pipeline,
    pub(super) name: &'a str,
    pub(super) view: &'a View,
    pub(super) ctx: &'a CallCtx,
    pub(super) audit: &'a Audit,
    pub(super) request: &'a RequestContext<RoleServer>,
}

impl Call<'_> {
    pub(super) async fn run(self, mut args: Value) -> Answer {
        let tool = self
            .pipeline
            .catalog
            .resolve(self.name, self.view)
            .and_then(crate::catalog::Entry::tool);
        let Some(tool) = tool.filter(|t| !t.annotations.read_only) else {
            return settle(self.pipeline.call(self.name, self.view, self.ctx, args)).await;
        };
        let argument = args
            .as_object_mut()
            .and_then(|obj| obj.remove("idempotency_key"));
        let key = self
            .request
            .meta
            .get("dev.stube/idempotencyKey")
            .or(argument.as_ref());
        if key.is_none() && !tool.annotations.destructive {
            return settle(self.pipeline.call(self.name, self.view, self.ctx, args)).await;
        }
        let Some(key) = key
            .and_then(Value::as_str)
            .filter(|k| !k.is_empty() && k.len() <= 255)
        else {
            return failure(Problem::validation([FieldError::new(
                "/idempotency_key",
                "expected a key of 1 to 255 bytes",
            )]))
            .await;
        };
        let Some(store) = self
            .request
            .extensions
            .get::<http::request::Parts>()
            .and_then(|p| p.extensions.get::<Arc<dyn Idempotency>>())
        else {
            return internal().await;
        };
        let Some(fingerprint) = self.audit.arguments_hmac(&json!(["mcp", self.name, args])) else {
            return internal().await;
        };
        let begin = store
            .begin(IdemKey {
                principal: self.ctx.principal(),
                key,
                fingerprint,
                sealed: true,
            })
            .await;
        match begin {
            Err(problem) => failure(problem).await,
            Ok(IdemBegin::Replay(saved)) => replay(&saved).await,
            Ok(IdemBegin::Execute(ticket)) => {
                let mut status = 200;
                let mut can_store = true;
                let answer = settle(async {
                    let result = self
                        .pipeline
                        .call(self.name, self.view, self.ctx, args)
                        .await;
                    if let Err(PipelineError::Problem(p)) = &result {
                        status = p.status().as_u16();
                        can_store = status < 500
                            && !matches!(status, 401 | 403 | 404)
                            && p.clone()
                                .into_response()
                                .extensions()
                                .get::<stube_sdk::problem::NotReplayable>()
                                .is_none();
                    }
                    result
                })
                .await;
                if let Ok(result) = &answer.0
                    && can_store
                {
                    let Ok(bytes) = serde_json::to_vec(result) else {
                        return internal().await;
                    };
                    let saved = StoredResponse {
                        status,
                        headers: vec![],
                        body: bytes.into(),
                    };
                    if let Err(p) = store.complete(ticket, &saved).await {
                        return failure(p).await;
                    }
                } else {
                    store.abandon(ticket).await;
                }
                answer
            }
            _ => internal().await,
        }
    }
}

async fn failure(p: Problem) -> Answer {
    settle(async { Err(PipelineError::Problem(p)) }).await
}

async fn internal() -> Answer {
    settle(async { Err(PipelineError::Internal) }).await
}

async fn replay(saved: &StoredResponse) -> Answer {
    let Ok(result) = serde_json::from_slice::<CallToolResult>(&saved.body) else {
        return internal().await;
    };
    let problem_type = result
        .meta
        .as_ref()
        .and_then(|m| m.get(crate::pipeline::PROBLEM_META))
        .and_then(|p| p["type"].as_str())
        .map(str::to_owned);
    let outcome = if problem_type.is_some() {
        Outcome::ToolError
    } else {
        Outcome::Ok
    };
    (
        Ok(result),
        Some(Verdict {
            outcome,
            problem_type,
        }),
    )
}
