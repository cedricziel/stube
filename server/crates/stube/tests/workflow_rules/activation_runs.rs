//! An activated rule adds one item for a real downward crossing (household-workflows 13d).

use super::*;

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn activation_runs_end_to_end() {
    let w = World::new().await;
    let mut row = w.row;
    let input = w.input("Oat milk");
    let made = w.f.rest(&w.user, "POST", ROOT, Some(input.clone()));
    assert_status(&made, 201);
    let rule = local_id(&made.body["id"]);

    // Stock is already low when the rule is turned on: activation adds nothing.
    assert_eq!(w.table.patch(&mut row, "2").await, 2);
    let on = rest_enable(&w, rule, 1, &input);
    assert_status(&on, 200);
    assert_eq!(on.body["enabled"], true);
    let stored = w.stored_rule(rule).await.unwrap();
    let binding = stored.binding.unwrap();
    assert_eq!(stored.generation, 2);
    assert_eq!(w.crossing_count(binding).await, 0);
    assert_eq!(w.run_count(rule).await, 0);
    assert_eq!(item_rows(&w, &w.list).await.len(), 0);

    let worker = Worker::start(&w.f);

    // Recover above the minimum, then drop through a real edit: one item appears.
    assert_eq!(w.table.patch(&mut row, "5").await, 3);
    assert_eq!(w.table.patch(&mut row, "2").await, 4);
    let runs = wait_runs(&w, rule, 1).await;
    let first = runs[0].0;
    let finished = w.wait_job_terminal(first).await;
    assert_eq!(finished.0, "succeeded", "{finished:?}");
    assert_eq!(
        item_rows(&w, &w.list).await,
        vec![("Oat milk".to_owned(), false)]
    );

    // Staying below the minimum adds none.
    assert_eq!(w.table.patch(&mut row, "1").await, 5);
    wait_events_delivered(&w).await;
    assert_eq!(w.run_count(rule).await, 1);
    assert_eq!(item_rows(&w, &w.list).await.len(), 1);

    // Another recovery and drop adds the second item.
    assert_eq!(w.table.patch(&mut row, "4").await, 6);
    assert_eq!(w.table.patch(&mut row, "2").await, 7);
    let runs = wait_runs(&w, rule, 2).await;
    let second = runs
        .iter()
        .find(|(id, _, _)| *id != first)
        .map(|(id, _, _)| *id)
        .unwrap();
    let finished = w.wait_job_terminal(second).await;
    worker.stop().await;
    assert_eq!(finished.0, "succeeded", "{finished:?}");
    assert_eq!(
        item_rows(&w, &w.list).await,
        vec![
            ("Oat milk".to_owned(), false),
            ("Oat milk".to_owned(), false)
        ]
    );
    let final_runs = w.runs(rule).await;
    assert_eq!(final_runs.len(), 2);
    assert!(
        final_runs
            .iter()
            .all(|(_, status, _)| status == "succeeded")
    );
}
