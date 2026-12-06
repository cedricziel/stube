// A module holding a household id (e.g. from a request body) cannot turn it into a
// transaction scope: the fields are private and there is no public constructor.
use stube_sdk::{HouseholdId, TxScope};

fn main() {
    let household = HouseholdId::new();
    let _scope = TxScope { household };
}
