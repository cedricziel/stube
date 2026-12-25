//! MCP mutation replay uses the same account, client and household store as REST.

use std::sync::Arc;

use rmcp::RoleServer;
use rmcp::model::{CallToolResponse, ErrorData};
use rmcp::service::RequestContext;
use serde_json::{Value, json};
use stube_sdk::mcp::{ToolCallCtx as _, ToolReplay};
use stube_sdk::{FieldError, IdemBegin, IdemKey, Idempotency, IdempotencyCompletion, Problem};

use crate::audit::{Audit, Verdict};
use crate::catalog::View;
use crate::pipeline::{CallCtx, Gate, Pipeline, PipelineError, settle};

type Answer = (Result<CallToolResponse, ErrorData>, Option<Verdict>);

pub(super) struct Call<'a> {
    pub(super) pipeline: &'a Pipeline,
    pub(super) name: &'a str,
    pub(super) view: &'a View,
    pub(super) ctx: &'a CallCtx,
    pub(super) audit: &'a Audit,
    pub(super) gate: Option<Gate<'a>>,
    pub(super) request: &'a RequestContext<RoleServer>,
}

impl Call<'_> {
    pub(super) async fn run(self, mut args: Value) -> Answer {
        let tool = self
            .pipeline
            .catalog
            .resolve(self.name, self.view)
            .and_then(crate::catalog::Entry::tool);
        let Some(tool) = tool.filter(|t| t.transactional_replay && !t.annotations.read_only) else {
            return settle(
                self.pipeline
                    .call(self.name, self.view, self.ctx, self.gate, args),
            )
            .await;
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
            return settle(
                self.pipeline
                    .call(self.name, self.view, self.ctx, self.gate, args),
            )
            .await;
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
        let mut ctx = self.ctx.clone();
        ctx.replay = Some(match begin {
            Err(problem) => return failure(problem).await,
            Ok(IdemBegin::Replay(saved)) => {
                let Ok(value) = serde_json::from_slice(&saved.body) else {
                    return internal().await;
                };
                ToolReplay::Stored(value)
            }
            Ok(IdemBegin::Execute(ticket)) => {
                ToolReplay::Execute(IdempotencyCompletion::new(Arc::clone(store), ticket))
            }
            _ => return internal().await,
        });
        let answer = settle(
            self.pipeline
                .call(self.name, self.view, &ctx, self.gate, args),
        )
        .await;
        let success = answer.0.as_ref().is_ok_and(
            |r| matches!(r, CallToolResponse::Complete(result) if result.is_error != Some(true)),
        );
        if let Some(ToolReplay::Execute(completion)) = ctx.replay()
            && (!success || !completion.is_completed())
        {
            completion.abandon().await;
            if success {
                return internal().await;
            }
        }
        answer
    }
}

async fn failure(p: Problem) -> Answer {
    settle(async { Err(PipelineError::Problem(p)) }).await
}

async fn internal() -> Answer {
    settle(async { Err(PipelineError::Internal) }).await
}
