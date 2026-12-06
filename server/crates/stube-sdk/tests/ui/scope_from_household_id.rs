// A module holding a household id (e.g. from a request body) cannot turn it into a
// transaction scope: there is no conversion and no public constructor from an id.
use stube_sdk::{HouseholdId, TxScope};

fn main() {
    let household = HouseholdId::new();
    let _scope: TxScope = household.into();
}
