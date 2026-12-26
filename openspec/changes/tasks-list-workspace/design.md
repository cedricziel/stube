## Decisions

Open new windows at 880 × 600, matching Files and Photos, so the list sidebar is visible on a laptop. Select by stable list ID. Resolve older links by legacy origin even after a rename. Combine both paged reads in one view. Clear the previous selection before loading another and discard late reads. Keep unresolved writes bound to the same list and request key. Use a sidebar in wide windows and a compact list picker in narrow ones.

The client owns no tables, migrations, CloudEvents or disk format. It changes no SDK contract. Ship after list-aware server operations. Rolling back the web bundle leaves named lists on the server.
