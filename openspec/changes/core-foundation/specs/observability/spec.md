# Spec Delta

## Purpose

Lets an operator see whether the server is alive and ready, and follow what it does through logs, traces and metrics without exposing household data.

## ADDED Requirements

### Requirement: Liveness does not depend on the database

`GET /healthz` SHALL return `200` with `{"status": "ok"}` while the process is running, including during startup and while the database is unreachable.

#### Scenario: Database down

- **WHEN** the database is unreachable and a client sends `GET /healthz`
- **THEN** the response is `200` with `{"status": "ok"}`

### Requirement: Readiness reports whether the server can serve requests

`GET /readyz` SHALL return `200` with `{"status": "ready"}` only when startup has completed (migrations applied and modules started) and a database round trip succeeds within 2 seconds. A successful database probe is cached for 1 second.

#### Scenario: Ready server

- **WHEN** startup has completed and the database answers
- **THEN** `GET /readyz` returns `200` with `{"status": "ready"}`

#### Scenario: Database lost after startup

- **WHEN** startup has completed, the database stops answering and the cached successful probe has expired (at most 1 second after the loss)
- **THEN** `GET /readyz` returns `503` with problem type `urn:stube:problem:not-ready` and a `checks` member with `database` = `"failing"`

### Requirement: Listeners accept connections before startup completes

The server SHALL bind its listeners after configuration is valid and before migrations run. Until startup completes, `/healthz` and `/readyz` SHALL answer normally and every other route on the public listener SHALL return `503` with problem type `urn:stube:problem:not-ready` and a `Retry-After` header.

#### Scenario: Request during migrations

- **WHEN** migrations are running and a client sends `GET /.well-known/stube`
- **THEN** the response is `503` with problem type `urn:stube:problem:not-ready` and a `Retry-After` header

#### Scenario: Readiness during migrations

- **WHEN** migrations are running and a client sends `GET /readyz`
- **THEN** the response is `503` with problem type `urn:stube:problem:not-ready` and `checks.migrations` = `"pending"`

### Requirement: Metrics are served only on the admin listener

The server SHALL serve Prometheus text-format metrics at `GET /metrics` on the admin listener (`observability.admin_listen`, default `127.0.0.1:9464`) and SHALL NOT serve them on the public listener. The admin listener SHALL also serve `/healthz` and `/readyz`. `/metrics` is exempt from the startup `503`: during startup the admin listener answers it normally and the public listener answers `404`.

#### Scenario: Metrics on the admin listener

- **WHEN** an operator sends `GET /metrics` to the admin listener, also while migrations are still running
- **THEN** the response is `200` in Prometheus text format and includes `stube_build_info`

#### Scenario: Metrics not on the public listener

- **WHEN** a client sends `GET /metrics` to the public listener, also while migrations are still running
- **THEN** the response is `404` with problem type `urn:stube:problem:not-found`

#### Scenario: Admin listener disabled

- **WHEN** `[observability] admin_enabled = false`
- **THEN** no admin port is bound and the public listener still serves `/healthz` and `/readyz`

### Requirement: HTTP metrics use route templates and no tenant labels

The server SHALL record request count and duration per HTTP method, matched route template and status code. Metric labels SHALL NOT contain raw paths, IDs, household IDs or account IDs.

#### Scenario: Request with an ID in the path

- **WHEN** a client calls `GET /api/files/v1/items/stube:files:item:0193a4f2-7c1e-7b3a-9f00-4d2c1a7e5b10`
- **THEN** the duration histogram is labelled with route `/api/files/v1/items/{id}` and the exposition contains no UUID

#### Scenario: Unmatched path

- **WHEN** a client calls a path no route matches
- **THEN** the request is recorded with route `unmatched`

### Requirement: Module metrics are namespaced

Metrics a module registers through its context SHALL be exposed with the prefix `stube_<module>_`, with hyphens in the module id replaced by underscores. The server SHALL refuse to start when two registrations expose the same name, naming both modules and the exposed name.

#### Scenario: Module counter

- **WHEN** the `files` module registers a counter named `uploads`
- **THEN** `/metrics` exposes it as `stube_files_uploads_total`

#### Scenario: Colliding exposed names

- **WHEN** module `a` registers a counter `b_x` and module `a-b` registers a counter `x`
- **THEN** startup fails naming `a`, `a-b` and `stube_a_b_x_total`

### Requirement: Every request runs in a trace span with W3C trace context

The server SHALL create a span per request, continue the trace from an incoming W3C `traceparent` header when present, and include the trace ID in every log line emitted while handling the request.

#### Scenario: Incoming traceparent

- **WHEN** a request arrives with `traceparent: 00-4bf92f3577b34da6a3ce929d0e0e4736-00f067aa0ba902b7-01`
- **THEN** the request span and its log lines carry trace ID `4bf92f3577b34da6a3ce929d0e0e4736`

#### Scenario: No incoming context

- **WHEN** a request arrives without `traceparent`
- **THEN** a new trace ID is generated and logged with the request

### Requirement: Trace export is opt-in

The server SHALL export traces over OTLP only when an OTLP endpoint is configured (`observability.otlp_endpoint` or `OTEL_EXPORTER_OTLP_ENDPOINT`), and SHALL open no telemetry network connections otherwise.

#### Scenario: No endpoint configured

- **WHEN** neither setting is present
- **THEN** the server makes no outbound telemetry connections

#### Scenario: Endpoint configured

- **WHEN** `[observability] otlp_endpoint = "http://collector:4317"`
- **THEN** request spans are exported to that collector with `service.name` = `stube`

### Requirement: Logs are structured and configurable

The server SHALL write logs to standard output in the format set by `observability.log_format` (`text` or `json`) at the level set by `observability.log_filter`; `RUST_LOG`, when set, SHALL override `observability.log_filter`.

#### Scenario: JSON logs

- **WHEN** `[observability] log_format = "json"` and a request is handled
- **THEN** each log line is one JSON object with `timestamp`, `level`, `message` and `trace_id`

### Requirement: Sensitive request data is never logged

The server SHALL NOT log or record in spans the values of the `Authorization`, `Cookie` and `Set-Cookie` headers, query strings, or request and response bodies.

#### Scenario: Request with a bearer token

- **WHEN** a request with `Authorization: Bearer abc.def.ghi` and query `?token=secret` is handled at `debug` level
- **THEN** no log line or exported span contains `abc.def.ghi` or `secret`
