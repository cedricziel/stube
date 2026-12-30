//! Shared typed query inputs for HTTP and MCP.
use super::{CoreProblem, FieldKind, Problem, Uuid};
use serde::Deserialize;
use stube_sdk::records::{Query, Value};

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Filters {
    filter_field: Option<Uuid>,
    filter_kind: Option<FieldKind>,
    filter_value: Option<String>,
    sort_field: Option<Uuid>,
    #[serde(default)]
    descending: bool,
    limit: Option<u16>,
    cursor: Option<String>,
}

impl Filters {
    pub(super) fn query(self) -> Result<Query, Problem> {
        let invalid = || Problem::core(CoreProblem::Validation);
        let filter = match (self.filter_field, self.filter_kind, self.filter_value) {
            (None, None, None) => None,
            (Some(id), Some(kind), Some(value)) => Some((
                id,
                match kind {
                    FieldKind::Text => Value::Text(value),
                    FieldKind::Decimal => Value::Decimal(value),
                    FieldKind::Date => Value::Date(value),
                    FieldKind::Boolean => Value::Boolean(value.parse().map_err(|_| invalid())?),
                },
            )),
            _ => return Err(invalid()),
        };
        Ok(Query {
            filter,
            sort_field: self.sort_field,
            descending: self.descending,
            limit: self.limit,
            cursor: self.cursor,
        })
    }
}
