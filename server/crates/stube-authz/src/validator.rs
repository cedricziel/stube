//! Startup validation of `authz-type` contributions: compiles the schema from every
//! module's declarations and reports each error against its module.

use stube_sdk::authz::AuthzTypeDef;
use stube_sdk::contributions::{
    AllContributions, Contribution, ContributionError, ContributionValidator, DuplicateValidator,
    Validators,
};

use crate::schema::{self, CompiledSchema};

/// Validates `authz-type` contributions by compiling them.
#[derive(Debug, Clone, Copy, Default)]
pub struct AuthzTypeValidator;

impl AuthzTypeValidator {
    /// Registers the validator in `validators`.
    ///
    /// # Errors
    ///
    /// Another validator for the kind is already registered.
    pub fn register(validators: &mut Validators) -> Result<(), DuplicateValidator> {
        validators.register::<AuthzTypeDef>(Box::new(Self))
    }
}

/// Compiles the schema from every module's `authz-type` contributions.
///
/// # Errors
///
/// One [`ContributionError`] per schema error, naming its module.
pub fn compile(all: &AllContributions) -> Result<CompiledSchema, Vec<ContributionError>> {
    let declarations: Vec<(&'static str, &AuthzTypeDef)> = all.get::<AuthzTypeDef>().collect();
    schema::compile(declarations.iter().copied()).map_err(|errors| {
        errors
            .into_iter()
            .map(|error| {
                let module = declarations
                    .iter()
                    .map(|(module, _)| *module)
                    .find(|module| *module == error.module)
                    .unwrap_or("core");
                ContributionError {
                    modules: vec![module],
                    kind: AuthzTypeDef::KIND,
                    item: error.type_name,
                    reason: error.message,
                }
            })
            .collect()
    })
}

impl ContributionValidator for AuthzTypeValidator {
    fn validate(&self, all: &AllContributions) -> Result<(), Vec<ContributionError>> {
        compile(all).map(|_| ())
    }
}
