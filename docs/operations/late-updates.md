---
description: What to do when search and other updates arrive late because another program keeps PostgreSQL busy.
slug: updates-arrive-late
---

# Search and other updates arrive late

Stube does some work a moment after a change: it adds a new file to search, lists
it under activity and cleans up after someone who left. If this work falls more
than a minute behind, the server log says:

**events wait for an open transaction on the PostgreSQL server; search, activity
and clean-up are behind**

The line also says how many seconds the oldest change has waited and how many
changes wait. It comes back every ten minutes until the log says
**events are delivered again**.

Nothing is lost. Saving and opening files works as before. Who may see something
is checked at every request, so a person whose access ended is refused at once.

## What causes it

A program has started to write to the PostgreSQL server and has not finished. Stube
then waits, because it must not hand on changes in the wrong order. PostgreSQL
counts this for the whole server, so it can be a program with its own database
there, such as a large import. A program that only reads, such as `pg_dump`, does
not cause it.

## What to do

1. Wait a few minutes. A long import ends by itself, and Stube then catches up.
2. If the warning comes back, connect to PostgreSQL as its administrator and list
   the writes that are open for longest:

   ```sql
   SELECT pid, datname, usename, state, now() - xact_start AS open_for
   FROM pg_stat_activity
   WHERE backend_xid IS NOT NULL
   ORDER BY xact_start;
   ```

3. Finish or stop the program in the first line.

If it happens often, give Stube its own PostgreSQL server. The Compose file that
comes with Stube already does.

For monitoring, `stube_events_sequencer_lag_seconds` on the metrics listener is the
age of the oldest change that waits.
