# Spec Delta

## Purpose

Durable background work for the core and modules: jobs are enqueued transactionally, run at least once by registered handlers in the server or in worker processes, retried, dead-lettered, scheduled, served fairly across households, and administrable over REST and MCP.

## ADDED Requirements

### Requirement: Transactional enqueue

The system SHALL persist a job only if the caller's transaction commits. A job has a kind registered by a module, a JSON payload, the queue and priority its kind declares, and the caller's household; a household-scoped caller can only enqueue into its own household.

#### Scenario: Enqueue commits with the caller

- **WHEN** a module enqueues a `files.thumbnail` job in a transaction that commits
- **THEN** the job exists in the caller's household, due at once, and becomes `pending` (claimable) without waiting for a poll

#### Scenario: Enqueue rolls back with the caller

- **WHEN** a module enqueues a job in a transaction that rolls back
- **THEN** no job exists and no handler ever runs for it

#### Scenario: Unknown kind rejected

- **WHEN** a module enqueues a kind that no module registered
- **THEN** enqueue fails with an unknown-kind error and nothing is written

#### Scenario: Module disabled for the household

- **WHEN** a module disabled for household H enqueues a job in H
- **THEN** enqueue fails with error `module-disabled` and nothing is written

### Requirement: Typed payload validation

The system SHALL deserialize a job's payload into the handler's declared payload type before running it, and SHALL move a job whose payload does not deserialize directly to `dead` without retrying.

#### Scenario: Invalid payload is not retried

- **WHEN** a claimed job's payload does not match its handler's payload type
- **THEN** the job becomes `dead` after one attempt with error code `payload-invalid`

### Requirement: Exclusive claim

The system SHALL hand each pending job to exactly one worker at a time, so that concurrent workers on any number of processes never run the same job attempt twice.

#### Scenario: Two workers race for one job

- **WHEN** two workers claim from a queue holding one pending job
- **THEN** exactly one receives it and the other receives nothing

### Requirement: Jobs follow their kind to a new queue

A waiting job whose kind runs on another queue than the one it was written for SHALL move to the queue of its kind, so that an update that changes a kind's queue strands no job.

#### Scenario: Update with waiting jobs

- **WHEN** a server that runs a kind on its own queue starts while jobs of that kind wait on `default`
- **THEN** those jobs run

### Requirement: Leases and heartbeats

The system SHALL grant each claim a lease (default 60 s, configurable per kind) and a unique claim token; the worker extends the lease by heartbeat. Any heartbeat, completion or failure whose claim token is no longer current SHALL change nothing and stop the handler.

#### Scenario: Long job keeps its lease

- **WHEN** a handler runs for five minutes with a 60 s lease and its worker is healthy
- **THEN** heartbeats keep the job `running` and no other worker claims it

#### Scenario: Stale completion is discarded

- **WHEN** a worker finishes attempt 1 after its lease expired and the job was reclaimed as attempt 2, even by the same process
- **THEN** attempt 1's completion changes nothing and the job stays `running` for attempt 2

### Requirement: Lease expiry recovery

The system SHALL return a `running` job whose lease expired to the retry path within 30 s of expiry, counting the lost run as a failed attempt with error code `lease-expired`.

#### Scenario: Worker process dies

- **WHEN** the process running a job is killed and its lease expires
- **THEN** the job is rescheduled with its attempt counted and later runs on another worker

### Requirement: Isolated lease-expiry handling
The system SHALL handle each expired job in its own transaction, publishing the dead-letter event for household jobs within that household's transaction, so that a failure on one expired job does not prevent the others from being recovered.

#### Scenario: One bad job in a reaped batch
- **WHEN** 20 jobs' leases expire and recording the failure of one of them errors
- **THEN** the other 19 are rescheduled or dead-lettered and the error is counted

#### Scenario: Reaped job reaches max attempts
- **WHEN** the reaper handles a household job's final attempt
- **THEN** the job is `dead` and `dev.stube.core.job.dead-lettered` is published for its household

### Requirement: Retries with backoff and jitter

The system SHALL reschedule a failed attempt after `min(1 h, 10 s × 2^(attempt−1))` multiplied by a random factor in [0.5, 1.0], unless the handler requested a specific delay. A handler MAY mark a failure permanent, which skips retries.

#### Scenario: Transient failure is retried later

- **WHEN** attempt 3 of a job fails with a transient error
- **THEN** the job is `scheduled` to run between 20 s and 40 s later

#### Scenario: Permanent failure

- **WHEN** a handler returns a permanent failure
- **THEN** the job becomes `dead` immediately with the handler's error code

### Requirement: Error codes instead of error text

The system SHALL record a failed attempt only as a machine-readable error code (lowercase slug), never as free text; error detail SHALL go to logs and traces only.

#### Scenario: Handler error mentions a file name

- **WHEN** a handler fails with message "cannot read holiday.jpg" and code `exif-unreadable`
- **THEN** the job's stored and returned error is `exif-unreadable` and no API response contains the file name

### Requirement: Dead-letter state

The system SHALL move a job to `dead` when an attempt fails and the attempt count has reached `max_attempts` (default 10), keep it until retried or pruned after 30 days, and publish `dev.stube.core.job.dead-lettered` for household jobs.

#### Scenario: Attempts exhausted

- **WHEN** the tenth attempt of a job with `max_attempts` 10 fails
- **THEN** the job is `dead`, never runs again on its own, and a `dev.stube.core.job.dead-lettered` event with subject `stube:core:job:<id>` is published

### Requirement: Deduplication keys

For a keyed enqueue the system SHALL return the existing scheduled or pending job id without changes when household, kind, key and host-stamped automation parent match. Only the host assigns a parent. Two absent parents match. Running jobs do not block new ones. A job requested again SHALL NOT start before the requesting transaction ends. Steady requests SHALL NOT starve the job.

#### Scenario: The same key belongs to distinct work

- **WHEN** a module enqueues ordinary work and work from two different automation roots with the same household, kind and key in any order
- **THEN** three jobs exist and a duplicate enqueue for each returns only its own job id

#### Scenario: Duplicate enqueue

- **WHEN** a module enqueues `photos.embed` with dedup key `photo:123` twice while the first is pending
- **THEN** one job exists and both calls return its id

#### Scenario: Re-enqueue while running

- **WHEN** the `photo:123` job is running and the photo is edited, enqueueing the same key
- **THEN** a second job is created and runs after the first

#### Scenario: Asked for again in an open transaction

- **WHEN** a transaction changes a song, asks for the album refresh that is already pending, and a worker picks that job up before the transaction commits
- **THEN** the job's handler starts only after the transaction ended, so it sees the song, and a request made after the pick-up creates a second job

#### Scenario: Duplicate does not cost fairness

- **WHEN** household A's duplicate enqueue is a no-op
- **THEN** the position of A's next new job in the fair order is unchanged

### Requirement: Delayed jobs

The system SHALL not run a job before its `run_at` time and SHALL make it claimable within 2 s after `run_at`.

#### Scenario: Job scheduled for later

- **WHEN** a job is enqueued with `run_at` ten minutes ahead
- **THEN** no worker claims it before then and a worker claims it within 2 s after

### Requirement: Recurring jobs

The system SHALL run recurring schedules declared by modules or created at runtime from a 5-field cron expression in an IANA time zone, enqueueing one job per occurrence, coalescing missed occurrences into one run, and never enqueueing an occurrence twice across processes.

#### Scenario: Nightly schedule

- **WHEN** a schedule `0 3 * * *` in `Europe/Berlin` exists and it is 03:00 Berlin time
- **THEN** exactly one job of its kind is enqueued even with three server processes running

#### Scenario: Downtime coalesces

- **WHEN** the server was down for three occurrences of an hourly schedule and starts again
- **THEN** one catch-up job is enqueued and the next run is the following full hour

#### Scenario: Per-household fan-out

- **WHEN** an occurrence of a per-household schedule fires on an instance with 3 active households, one of which disabled the module
- **THEN** one job is enqueued in each of the 2 households where the module is enabled

### Requirement: Priority within a household's share

The system SHALL let a job kind declare priority -1, 0 or 1; a higher-priority job SHALL overtake its own household's lower-priority backlog, but SHALL NOT let one household take more than one fair share per priority level.

#### Scenario: Urgent job overtakes own backlog

- **WHEN** household A has 1000 priority-0 jobs pending and enqueues a priority-1 job
- **THEN** the priority-1 job is claimed next

#### Scenario: Priority spam cannot starve others

- **WHEN** household A has 1000 priority-1 and 1000 priority-0 jobs pending and household B enqueues one priority-0 job
- **THEN** B's job is claimed within the next three claims

### Requirement: Per-household fairness

The system SHALL interleave jobs from different households in a queue so that a household with a backlog of N jobs delays another household's newly enqueued job by at most one job per other backlogged household and priority level, not by N.

#### Scenario: Large backlog does not starve a small household

- **WHEN** household A has 10,000 pending jobs in queue `ml` and household B enqueues one job there
- **THEN** B's job is claimed before A's second-next job

#### Scenario: Bursts interleave

- **WHEN** households A and B each enqueue 100 jobs of the same priority at the same moment into an empty queue
- **THEN** claims alternate between A and B

#### Scenario: Cancelled backlog does not penalise

- **WHEN** household A's 10,000 pending jobs are cancelled and A then enqueues one job
- **THEN** A's job is claimed as early as an idle household's job would be

### Requirement: Disabled modules are skipped

The system SHALL not run jobs of a module disabled for the job's household; those jobs SHALL stay pending until the module is enabled again or its household data is purged.

#### Scenario: Module disabled with pending jobs

- **WHEN** household H disables Photos while 50 `photos.embed` jobs are pending
- **THEN** none of them run, other households' Photos jobs run, and the 50 run after H re-enables Photos

### Requirement: Queues and worker processes

The system SHALL run every queue in the server process by default, and SHALL let an operator move named queues to worker processes started with `stube worker --queues <q,…>`, which claim only those queues and serve no public HTTP.

#### Scenario: ML queue in a worker

- **WHEN** config sets queue `ml` to `run_in = "worker"` and `stube worker --queues ml` is running
- **THEN** only the worker process claims `ml` jobs and the server process claims the other queues

#### Scenario: Worker without handler

- **WHEN** a worker process lacks the handler for a kind in its queue
- **THEN** it does not claim jobs of that kind

### Requirement: Graceful shutdown

The system SHALL on SIGTERM stop claiming, signal cancellation to running handlers, wait up to the configured grace period (default 30 s), and return unfinished jobs to `pending` without counting the interrupted attempt.

#### Scenario: Shutdown mid-job

- **WHEN** a process receives SIGTERM while a job runs and the handler does not finish within the grace period
- **THEN** the job is `pending` again with the same attempt count it had before the claim

### Requirement: Cancellation

The system SHALL cancel a `scheduled` or `pending` job immediately and SHALL request cancellation of a `running` job, which the handler observes within one heartbeat; the running job ends `cancelled` unless the handler had already succeeded, in which case it stays `succeeded`.

#### Scenario: Cancel running job

- **WHEN** a household admin cancels a running job and the handler stops
- **THEN** the handler's cancellation signal fires within one heartbeat interval and the job ends `cancelled` with error code `cancelled`

#### Scenario: Cancel races success

- **WHEN** a cancel request arrives after the handler returned success but before the result was recorded
- **THEN** the job ends `succeeded`

#### Scenario: Running-job cancellation response

- **WHEN** a household admin cancels a running job before its handler observes the request
- **THEN** the response is 200 with the job still `running` and cancellation requested; the job becomes `cancelled` when the handler stops

### Requirement: Household job administration

The system SHALL let principals with `manage` on their household and scope `core:admin` list jobs of their household (filtered by state, queue and kind, with sealed cursors) and read one job, showing kind, queue, state, attempts, timestamps and error code, never the payload. Timestamps use RFC 3339 where representable; otherwise they use a signed expanded-year ISO 8601 UTC form so existing rows remain administrable.

#### Scenario: Admin lists dead jobs

- **WHEN** a household admin calls `GET /api/v1/jobs?state=dead`
- **THEN** the response is `{ items, next_cursor }` with only that household's dead jobs and no `payload` field

#### Scenario: Member is denied the list

- **WHEN** a household member with role `member` calls `GET /api/v1/jobs`
- **THEN** the response is 403 with problem type `urn:stube:problem:forbidden`

#### Scenario: Token without household

- **WHEN** an instance-admin token without a household calls `GET /api/v1/jobs`
- **THEN** the response is 403 with problem type `urn:stube:problem:household-required`

#### Scenario: Job of another household

- **WHEN** a household admin calls `GET /api/v1/jobs/{id}` for a job of another household
- **THEN** the response is 404 with problem type `urn:stube:problem:not-found`

#### Scenario: Member reads one job

- **WHEN** a household member with role `member` calls `GET /api/v1/jobs/{id}` for a job of their household
- **THEN** the response is 403 with problem type `urn:stube:problem:forbidden` because the member token lacks `core:admin`

### Requirement: Household jobs are those that people asked for

The household's job list and single-job routes SHALL cover only kinds that declare themselves visible to the household: work that a person starts as such. Every other kind is absent in every state, and a job of it answers like one that does not exist. The list does not tell others about private entries. A server administrator's list covers all kinds.

#### Scenario: Work that people asked for is listed

- **WHEN** a household admin lists jobs after somebody started a scan of the music library and somebody else saved a private note
- **THEN** the scan is in the list and no job for the note is, in any state or with any filter

#### Scenario: Job of a kind that is not visible

- **WHEN** a household admin reads, retries or cancels a job of their household whose kind does not declare itself visible
- **THEN** the response is 404 with problem type `urn:stube:problem:not-found`, the same as for an ID that does not exist

#### Scenario: Server administrator sees every kind

- **WHEN** a server administrator lists the jobs of a household and retries a dead one of a kind that the household does not see
- **THEN** the job is in the list and the retry answers 200

### Requirement: Retry and cancel over REST

The system SHALL let household admins retry a `dead` or `cancelled` job (attempts reset, state `scheduled` for immediate fair promotion) and cancel a `scheduled`, `pending` or `running` job. Other transitions fail with 409. A retry keeps the job's ID and kind. Both accept `Idempotency-Key`.

#### Scenario: Retry dead job

- **WHEN** a household admin calls `POST /api/v1/jobs/{id}/retry` on a dead job
- **THEN** the response is 200 with the job in state `scheduled` and attempt 0

#### Scenario: Retry a running job

- **WHEN** a household admin calls `POST /api/v1/jobs/{id}/retry` on a running job
- **THEN** the response is 409 with problem type `urn:stube:problem:conflict`

### Requirement: Deduplication-safe retries

Retries SHALL return 409 and leave the target unchanged when any same-household, same-kind job with the same deduplication key and host-stamped automation parent is scheduled or pending, or a newer matching job is running. REST retries and runner retry finalizers SHALL serialize on that combination before locking job rows. A retry SHALL retain its original parent and SHALL NOT supersede a job from a different root or mix ordinary and automation work.

#### Scenario: A different automation root does not block retry

- **WHEN** an authorized household or instance administrator retries a dead job and the only live job with the same household, kind and key has a different automation parent
- **THEN** the retry is scheduled with its original parent and the other job remains unchanged

#### Scenario: Retry conflicts with a newer live deduplication key

- **WHEN** a household admin retries a dead job whose deduplication key is already used by a newer scheduled, pending or running job of the same kind in the same household with the same automation parent
- **THEN** the response is 409 with problem type `urn:stube:problem:conflict` and the dead job remains unchanged

#### Scenario: Retry conflicts with an older scheduled deduplication key

- **WHEN** a household admin retries a dead job whose deduplication key is already used by an older scheduled or pending job of the same kind in the same household with the same automation parent
- **THEN** the response is 409 with problem type `urn:stube:problem:conflict` and the dead job remains unchanged

#### Scenario: REST-first retry serializes with an older running job finalizer

- **WHEN** a household admin acquires the deduplication lock to retry a newer dead job before an older matching running job finalizes with a retry
- **THEN** the REST retry schedules the newer job and the older job is cancelled as superseded

#### Scenario: Runner-first retry finalizer keeps the older job

- **WHEN** an older matching running job acquires the deduplication lock and schedules itself before a household admin retries a newer dead job
- **THEN** the REST retry returns 409 with problem type `urn:stube:problem:conflict` and leaves the newer dead job unchanged

#### Scenario: Retry replayed with same Idempotency-Key

- **WHEN** a household admin repeats `POST /api/v1/jobs/{id}/retry` with the same `Idempotency-Key` after the job already ran again
- **THEN** the stored first response is returned and the job is not re-queued a second time

#### Scenario: Cancel replayed with same Idempotency-Key

- **WHEN** a household admin repeats `POST /api/v1/jobs/{id}/cancel` with the same `Idempotency-Key`
- **THEN** the stored first response is returned and no 409 is produced for the already-cancelled job

#### Scenario: Job admin replay record cannot be stored

- **WHEN** storing the successful response for an idempotent retry or cancellation fails
- **THEN** the transaction rolls back both the replay record and the job mutation, so a later request may safely execute the retry once

#### Scenario: Member cannot cancel

- **WHEN** a household member with role `member` calls `POST /api/v1/jobs/{id}/cancel`
- **THEN** the response is 403 with problem type `urn:stube:problem:forbidden` because the member token lacks `core:admin`, and the job is unchanged

### Requirement: Job administration over MCP

The system SHALL expose `core_list_jobs`, `core_get_job`, `core_retry_job` and `core_cancel_job` as MCP tools requiring scope `core:admin` that call the same service functions and checks as the household REST endpoints; `core_cancel_job` is destructive and requires confirmation and an idempotency key.

#### Scenario: List parity

- **WHEN** the same household admin lists dead jobs via `GET /api/v1/jobs?state=dead` and via `core_list_jobs` with `state: dead`
- **THEN** both return the same jobs with the same fields

#### Scenario: Get, retry and cancel parity

- **WHEN** the same household admin gets, retries and cancels jobs via REST and via `core_get_job`, `core_retry_job` and `core_cancel_job`
- **THEN** each pair returns the same job representation and leaves the job in the same state

#### Scenario: MCP denied for member

- **WHEN** an agent acting for a household member calls `core_retry_job`
- **THEN** the tool returns an error carrying problem type `urn:stube:problem:not-found` and the job is unchanged

#### Scenario: MCP without core:admin

- **WHEN** an agent token for a household admin without scope `core:admin` calls `core_retry_job`
- **THEN** the tool returns an error carrying problem type `urn:stube:problem:forbidden` and the job is unchanged

#### Scenario: MCP retry replayed with same idempotency key

- **WHEN** an agent repeats `core_retry_job` with the same `idempotency_key`
- **THEN** the stored first result is returned and the job is retried once

### Requirement: Instance job administration

The system SHALL let instance admins with scope `instance:admin` list jobs across all households and retry or cancel them via `/api/v1/admin/jobs`, showing household id, kind, queue, state, attempts, timestamps and error code, never payloads; mutations require recent authentication.

#### Scenario: Instance admin sees metadata only

- **WHEN** an instance admin calls `GET /api/v1/admin/jobs?state=dead`
- **THEN** jobs of every household are listed with `household_id` and `error_code` and without `payload`

#### Scenario: Non-admin calls instance endpoint

- **WHEN** a household owner without the instance-admin flag calls `GET /api/v1/admin/jobs`
- **THEN** the response is 403 with problem type `urn:stube:problem:forbidden`

#### Scenario: Stale authentication

- **WHEN** an instance admin who authenticated 30 minutes ago calls `POST /api/v1/admin/jobs/{id}/retry`
- **THEN** the response is 401 with problem type `urn:stube:problem:step-up-required`

#### Scenario: Instance retry replayed with same Idempotency-Key

- **WHEN** an instance admin repeats `POST /api/v1/admin/jobs/{id}/retry` with the same `Idempotency-Key`
- **THEN** the stored first response is returned and the job is retried once

#### Scenario: Instance cancel replayed with same Idempotency-Key

- **WHEN** an instance admin repeats `POST /api/v1/admin/jobs/{id}/cancel` with the same `Idempotency-Key`
- **THEN** the stored first response is returned and the job is cancelled once

### Requirement: Household deletion purge

The system SHALL, on `dev.stube.core.household.deleted`, cancel and delete the household's household-scoped jobs and schedules without touching instance jobs and without deleting the household's events, which expire only through event retention. The purge SHALL request cancellation of the household's running jobs, SHALL refuse enqueue, promotion and claim of household jobs once the household is soft-deleted, and SHALL repeat until the household has no scheduled, pending or running household job.

#### Scenario: Household deleted

- **WHEN** household H with pending jobs and a schedule is deleted
- **THEN** no household job of H runs afterwards and H's schedules are gone, while household K's jobs remain

#### Scenario: Running job is cancelled

- **WHEN** a handler of household H is running when H is deleted and later returns `Retry`
- **THEN** the job ends `cancelled`, is never claimed again, and the purge finishes only after it has stopped

#### Scenario: Follow-up enqueue after deletion

- **WHEN** a running handler of household H enqueues a follow-up job after H's `deleted_at` is set
- **THEN** enqueue fails with error `household-deleted` and nothing is written

#### Scenario: Racing follow-up is still purged

- **WHEN** a handler commits a follow-up job for H whose enqueue read H before the delete committed
- **THEN** the job is never claimed and the purge's next quiescence pass cancels and deletes it

#### Scenario: Other purge work survives

- **WHEN** another crate's instance purge job for H is pending as H is deleted
- **THEN** that job still runs

#### Scenario: Deletion event stays available

- **WHEN** a Files subscriber's lane for H has not yet handled `household.deleted` and the purge has run
- **THEN** Files still receives the `household.deleted` event

### Requirement: Module purge

The system SHALL, when household H purges module M, stop and delete M's jobs and schedules in H before deleting M's data, and SHALL NOT delete that data while a job of M in H still runs.

#### Scenario: Photos purged

- **WHEN** household H purges Photos while `photos.embed` jobs are pending in H
- **THEN** those jobs never run and are deleted, and other modules' jobs in H are untouched

#### Scenario: A job is running

- **WHEN** household H purges Photos while a `photos.embed` job runs in H
- **THEN** the job is asked to stop and H's Photos data is deleted only after it has stopped

#### Scenario: Photos is turned on again after the purge

- **WHEN** household H purges Photos, turns it on again and Photos enqueues a job with a dedup key it used before the purge
- **THEN** a new job is created and stays
