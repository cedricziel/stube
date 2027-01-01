//! Names tables when another part of Stube resolves a collection ID.

use stube_sdk::{
    Actor, BoxFuture, CoreProblem, GlobalId, ModuleCtx, ObjectResolver, ObjectSummary, Problem,
    TxScope, records::Role, time::OffsetDateTime,
};
use uuid::Uuid;

pub(crate) struct Resolver;

impl ObjectResolver for Resolver {
    fn object_type(&self) -> &'static str {
        "tables/collection"
    }

    fn resolve<'a>(
        &'a self,
        ctx: &'a ModuleCtx,
        scope: &'a TxScope,
        ids: &'a [GlobalId],
    ) -> BoxFuture<'a, Result<Vec<ObjectSummary>, Problem>> {
        Box::pin(async move {
            let Actor::Principal(caller) = scope.actor() else {
                return Ok(Vec::new());
            };
            if !caller.scopes().has("tables:read") {
                return Ok(Vec::new());
            }
            let wanted: Vec<Uuid> = ids
                .iter()
                .filter(|id| id.module() == "tables" && id.type_name() == "collection")
                .map(GlobalId::uuid)
                .collect();
            if wanted.is_empty() {
                return Ok(Vec::new());
            }
            let records = ctx.records().map_err(|error| Problem::internal(&error))?;
            let mut summaries = Vec::with_capacity(wanted.len());
            for id in wanted {
                let collection = match records.open(caller, id).await {
                    Ok(collection) => collection,
                    Err(error) if error.type_uri() == CoreProblem::NotFound.type_uri() => continue,
                    Err(error) => return Err(error),
                };
                let global = GlobalId::from_parts("tables", "collection", id)
                    .map_err(|error| Problem::internal(&error))?;
                summaries.push(
                    ObjectSummary::new(
                        global,
                        self.object_type(),
                        collection.title,
                        "grid",
                        // Records collections carry no stored update time.
                        OffsetDateTime::UNIX_EPOCH,
                        format!("/tables/table/{id}"),
                    )
                    .with_by_others(collection.role != Role::Owner),
                );
            }
            Ok(summaries)
        })
    }
}
