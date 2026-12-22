//! The shipped core moves a purged module's lanes (jobs-and-events task 15.2).

use stube::server;
use stube_jobs::module_purge::SUBSCRIBER;
use stube_sdk::events::EventSubscriber;

#[test]
fn the_shipped_core_subscribes_to_a_module_purge() {
    let contributions = server::contributions_for(Vec::new()).unwrap();

    assert!(
        contributions
            .get::<EventSubscriber>()
            .any(|(_, subscriber)| subscriber.name == SUBSCRIBER
                && subscriber.patterns == ["dev.stube.core.module.purged"])
    );
}
