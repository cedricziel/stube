//! What the `{id}` in a Files path is, for the `OpenAPI` document. Mounts are named by
//! their full ID and everything else by its UUID, and the wrong form is refused, so the
//! document says which one a path takes.

use stube_sdk::RouteSpec;
use stube_sdk::openapi::openapi::Required;
use stube_sdk::openapi::openapi::path::{Parameter, ParameterIn};
use stube_sdk::openapi::openapi::schema::{ObjectBuilder, Schema, Type};

/// `route` with its `{id}` described, unless it describes the parameter itself.
pub(crate) fn describe(mut route: RouteSpec) -> RouteSpec {
    if route.instance_admin || !route.path.contains("{id}") {
        return route;
    }
    let description = match route.path.split('/').nth(1) {
        Some("files") => "The file's UUID, not its full ID `stube:files:file:<uuid>`",
        Some("folders") => "The folder's UUID, not its full ID `stube:files:folder:<uuid>`",
        Some("mounts") => {
            "The attachment's full ID, `stube:files:mount:<uuid>`; its UUID alone is not found"
        }
        Some("notebooks") => "The notebook folder's UUID, not its full ID",
        Some("nodes") => "The UUID of the folder or file, not its full ID",
        Some("spaces") => "The space's UUID, not a full ID",
        Some("trash") => "The UUID of the deleted folder or file, not its full ID",
        _ => return route,
    };
    let mut id = Parameter::new("id");
    id.parameter_in = ParameterIn::Path;
    id.required = Required::True;
    id.description = Some(description.to_owned());
    id.schema = Some(Schema::Object(ObjectBuilder::new().schema_type(Type::String).build()).into());
    route
        .op
        .parameters
        .get_or_insert_default()
        .insert(0, id.into());
    route
}
