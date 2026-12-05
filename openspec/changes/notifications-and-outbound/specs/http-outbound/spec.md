# Spec Delta

## Purpose

Gives modules and core crates one HTTP client for reaching the internet, with protection against server-side request forgery (SSRF): restricted schemes, ports and credentials, refusal of private and other non-global addresses unless the instance allow-lists them, a defence against DNS rebinding, bounded redirects, and size, time and concurrency limits.

## ADDED Requirements

### Requirement: Capability and manifest allowlist

A module SHALL reach `HttpOutbound` only through `ctx.http_outbound()`, which SHALL fail unless its manifest declares `HttpOutbound`. `Hosts::Allow` patterns (an exact host, or `*.<suffix>`, which matches subdomains at any depth but not the bare suffix; compared case-insensitively on the A-label form) SHALL restrict every request and redirect hop, and IP literals match only `Hosts::Any`. Startup SHALL fail for a malformed pattern or an empty `Allow`.

#### Scenario: Undeclared capability

- **WHEN** a module whose manifest does not declare `HttpOutbound` calls `ctx.http_outbound()`
- **THEN** the call returns a capability error naming the module and `http_outbound`, and no request is made

#### Scenario: Host outside the allowlist

- **WHEN** a module declared with `Hosts::Allow(&["*.example.org"])` requests `https://example.net/feed`
- **THEN** the call fails with `DestinationNotAllowed`, which maps to 422 with problem type `urn:stube:problem:egress:destination-not-allowed`, before any DNS lookup

#### Scenario: Suffix wildcard excludes the bare suffix

- **WHEN** the same module requests `https://example.org/` and `https://a.b.example.org/`
- **THEN** the first fails with `DestinationNotAllowed` and the second proceeds to address checks

#### Scenario: Malformed pattern

- **WHEN** a manifest declares `Hosts::Allow(&["https://example.org"])` or `Hosts::Allow(&[])`
- **THEN** startup fails naming the module and the pattern

#### Scenario: Redirect leaves the allowlist

- **WHEN** an allowed host answers `302` with `Location: https://other.example.net/`
- **THEN** the call fails with `DestinationNotAllowed` and the second host is never resolved

### Requirement: Scheme, port and credential restrictions

The client SHALL accept only schemes in `[http_outbound] schemes` (default `["https"]`) and ports in `ports` (default `[443]`), SHALL accept a per-request `options.ports` only as a subset of the configured ports, and SHALL refuse a URL containing userinfo. A redirect from `https` to `http` SHALL be refused.

#### Scenario: Plain HTTP by default

- **WHEN** a module requests `http://example.org/`
- **THEN** the call fails with `DestinationNotAllowed` with no network activity

#### Scenario: Port not allowed

- **WHEN** a module requests `https://example.org:8443/` and `ports` is `[443]`
- **THEN** the call fails with `DestinationNotAllowed`

#### Scenario: Request narrows the ports

- **WHEN** `ports` is `[443, 8443]` and a request passes `options.ports = [443]` for `https://example.org:8443/`
- **THEN** the call fails with `DestinationNotAllowed`

#### Scenario: Options cannot widen

- **WHEN** a request passes `options.ports = [22]` while `ports` is `[443]`
- **THEN** the effective ports remain `[443]` and a request to port 22 fails with `DestinationNotAllowed`

#### Scenario: Credentials in the URL

- **WHEN** a module requests `https://user:secret@example.org/`
- **THEN** the call fails with `DestinationNotAllowed` and neither the log nor the span contains `secret`

#### Scenario: HTTPS downgrade by redirect

- **WHEN** `schemes` is `["https","http"]` and an HTTPS response redirects to `http://example.org/`
- **THEN** the call fails with `DestinationNotAllowed`

### Requirement: Address policy

The client SHALL connect only to global unicast addresses and SHALL refuse every special-purpose range of the IANA registries (RFC 6890 and successors), listed in design D2: private, loopback, link-local, shared (CGNAT), documentation, benchmarking, multicast, reserved, unique-local, NAT64, 6to4, Teredo and everything outside `2000::/3`. It SHALL judge IPv4-mapped and IPv4-compatible IPv6 addresses by their embedded IPv4 address and SHALL classify host literals directly after URL normalization.

#### Scenario: Name resolves to a private address

- **WHEN** a module requests `https://intranet.example.org/` and the name resolves only to `10.0.0.5`
- **THEN** the call fails with `DestinationNotAllowed` and no connection is attempted

#### Scenario: Cloud metadata address

- **WHEN** a module requests `https://169.254.169.254/latest/meta-data/`
- **THEN** the call fails with `DestinationNotAllowed`

#### Scenario: Encoded loopback literals

- **WHEN** a module requests `https://2130706433/`, `https://0x7f.1/`, `https://[::ffff:127.0.0.1]/` or `https://[::1]/`
- **THEN** each call fails with `DestinationNotAllowed`

#### Scenario: Carrier-grade NAT, NAT64 and 6to4

- **WHEN** a name resolves only to `100.64.1.1`, `64:ff9b::808:808` or `2002:c000:204::1`
- **THEN** each call fails with `DestinationNotAllowed`

#### Scenario: Mixed answers keep only the allowed addresses

- **WHEN** a name resolves to `203.0.114.7` and `127.0.0.1`, and `203.0.114.7` is global
- **THEN** the client connects to `203.0.114.7` only and never to `127.0.0.1`

#### Scenario: Blocked-reason metric

- **WHEN** a request is refused for its address
- **THEN** `stube_egress_blocked_total{reason="address"}` increases by one and the returned problem does not contain the resolved address

### Requirement: Instance allow-list for private ranges

The instance configuration MAY allow a private, loopback or link-local range for named callers through `[[http_outbound.private_allow]]` entries with `cidr`, non-empty `callers` (module ids or `core/<component>`) and optional `ports`. An address inside an entry SHALL be allowed for the listed callers on the listed ports only. Loopback and link-local ranges SHALL be allowed only by an entry that contains them. Startup SHALL fail on a malformed CIDR or an empty `callers`.

#### Scenario: Listed caller reaches its LAN service

- **WHEN** `private_allow` lists `192.168.1.0/24` for `core/notify` and that caller requests `https://ntfy.lan/` resolving to `192.168.1.20`
- **THEN** the request proceeds

#### Scenario: Other caller is still refused

- **WHEN** module `calendar`, not listed, requests the same URL
- **THEN** the call fails with `DestinationNotAllowed`

#### Scenario: Port outside the entry

- **WHEN** the entry lists `ports = [443]` and the listed caller requests `https://ntfy.lan:8443/`
- **THEN** the call fails with `DestinationNotAllowed`

#### Scenario: A range does not imply its neighbours

- **WHEN** only `192.168.1.0/24` is listed and a name resolves to `192.168.2.5`
- **THEN** the call fails with `DestinationNotAllowed`

#### Scenario: Loopback needs an explicit entry

- **WHEN** `private_allow` lists `10.0.0.0/8` and a caller requests `https://localhost/`
- **THEN** the call fails with `DestinationNotAllowed`

#### Scenario: Invalid entry

- **WHEN** an entry has `callers = []` or `cidr = "10.0.0.0/33"`
- **THEN** startup fails naming `http_outbound.private_allow[0]`

### Requirement: DNS rebinding defence

For each hop the client SHALL resolve a domain name once, classify the answers, and connect only to addresses from that answer, using the host name for TLS server name indication, certificate verification and the `Host` header. After the connection is established and before any request byte is written, the client SHALL verify that the peer address is one of the checked addresses and passes the policy. The client SHALL ignore `HTTP_PROXY` and `HTTPS_PROXY`.

#### Scenario: Answer changes between lookups

- **WHEN** a test resolver answers `203.0.114.7` for the first lookup of `rebind.example.org` and `127.0.0.1` for any later lookup
- **THEN** the client performs one lookup, connects to `203.0.114.7`, and performs no second lookup

#### Scenario: Peer differs from the checked list

- **WHEN** a transparent intermediary makes the established connection's peer address `127.0.0.1` although the checked address was `203.0.114.7`
- **THEN** the call fails with `DestinationNotAllowed` and no request byte was written to the connection

#### Scenario: Proxy variables ignored

- **WHEN** `HTTPS_PROXY` is set to a local proxy and a module makes a request
- **THEN** the client connects to the target directly

### Requirement: Redirects

The client SHALL follow redirects itself, at most `min(max_redirects, options.max_redirects)` times (default 3), re-validating scheme, port, allowlist, resolution and address policy on every hop. It SHALL change `POST` to `GET` and drop the body on `301`, `302` and `303`, keep method and body on `307` and `308` only for a buffered body, and drop `Authorization`, `Cookie` and `Proxy-Authorization` when the origin changes.

#### Scenario: Limit exceeded

- **WHEN** a server redirects four times and `max_redirects` is 3
- **THEN** the call fails with `TooManyRedirects`, which maps to 502 with problem type `urn:stube:problem:egress:too-many-redirects`

#### Scenario: Redirect to a private address

- **WHEN** a public host answers `302` with `Location: https://10.0.0.5/admin`
- **THEN** the call fails with `DestinationNotAllowed` and no connection to `10.0.0.5` is attempted

#### Scenario: Request lowers the redirect limit

- **WHEN** a request passes `options.max_redirects = 0` and the server answers `302`
- **THEN** the `302` response is returned to the caller without following it

#### Scenario: Credentials do not follow a cross-origin redirect

- **WHEN** a request with `Authorization: Bearer t` is redirected to another origin
- **THEN** the second request carries no `Authorization` header

### Requirement: Size, time and concurrency limits

The client SHALL enforce `timeout` (default 10 s, covering all hops), `connect_timeout` (5 s per hop), `max_response_bytes` (default 5 MiB), `max_request_bytes` (default 1 MiB) and `max_concurrent_per_caller` (default 16), and SHALL let a request lower but never raise any of them. The response size SHALL be checked against `Content-Length` first and again while streaming.

#### Scenario: Declared length too large

- **WHEN** a response declares `Content-Length: 10485760` and the limit is 5 MiB
- **THEN** the call fails with `ResponseTooLarge`, mapped to 502 with problem type `urn:stube:problem:egress:response-too-large`, before the body is read

#### Scenario: Undeclared length too large

- **WHEN** a chunked response exceeds `max_response_bytes`
- **THEN** the read is aborted at the limit and the call fails with `ResponseTooLarge`

#### Scenario: Slow upstream

- **WHEN** an upstream accepts the connection and never answers
- **THEN** the call fails with `UpstreamTimeout` after `timeout`, mapped to 504 with problem type `urn:stube:problem:egress:upstream-timeout`

#### Scenario: Request lowers the limits

- **WHEN** a request passes `options.max_response_bytes = 1024` and receives a 2 KiB body
- **THEN** the call fails with `ResponseTooLarge`

#### Scenario: Request cannot raise the limits

- **WHEN** a request passes `options.timeout = 120s` and `timeout` is 10 s
- **THEN** the call fails with `UpstreamTimeout` after 10 s

#### Scenario: Concurrency exhausted

- **WHEN** a caller already has `max_concurrent_per_caller` requests in flight and another waits for `timeout`
- **THEN** the waiting call fails with `Busy`, mapped to 503 with problem type `urn:stube:problem:egress:busy`

#### Scenario: Other callers are unaffected

- **WHEN** module A has all its slots in use
- **THEN** module B's requests proceed

### Requirement: Request and response hygiene

The client SHALL NOT keep cookies or return `Set-Cookie`, SHALL send `Accept-Encoding: identity`, SHALL refuse caller-set `Host`, `Content-Length`, `Transfer-Encoding`, `Connection`, `Upgrade` and `Proxy-*` headers, SHALL default `User-Agent` to `Stube/<version>` without the instance URL, SHALL verify TLS certificates against the bundled roots plus the optional `extra_ca_file` with no way to disable verification, and SHALL record neither paths, query strings nor headers in spans or logs.

#### Scenario: Cookie not retained

- **WHEN** a server answers with `Set-Cookie: s=1` and the module makes a second request
- **THEN** the second request carries no `Cookie` header and the first response exposes no `set-cookie` header

#### Scenario: Forbidden header

- **WHEN** a module sets `Host: internal.example` on its request
- **THEN** the call fails with `DestinationNotAllowed` with reason `header`

#### Scenario: Invalid certificate

- **WHEN** the upstream presents a certificate for another name
- **THEN** the call fails with `UpstreamFailed` mapped to 502 with problem type `urn:stube:problem:egress:upstream-failed`

#### Scenario: Secrets in the query are not recorded

- **WHEN** a module requests `https://example.org/hook?token=abc123`
- **THEN** no span attribute or log line contains `abc123` or the path, and the span records `server.address` `example.org`

### Requirement: Identity's fetches use the shared client

Identity's client-metadata, upstream discovery and JWKS fetches SHALL use this client under the caller `core/identity`, with `options.ports = [443]` and `max_redirects = 0` for client-metadata documents, and the identity crate SHALL contain no separate egress guard.

#### Scenario: Client metadata host resolves to a private address

- **WHEN** an authorization request names a `client_id` URL whose host resolves to `10.0.0.5`
- **THEN** the server shows the `invalid_client` page and sends no request to that address

#### Scenario: Moved tests still pass

- **WHEN** identity's former egress tests (`private_address_is_refused_before_connect`, `ipv4_mapped_and_cgnat_refused`) run against `stube-egress`
- **THEN** they pass unchanged

### Requirement: Observability

Every call SHALL increase `stube_egress_requests_total{caller,outcome}` and record `stube_egress_request_duration_seconds{caller}`, and a refusal SHALL increase `stube_egress_blocked_total{reason}` with `reason` one of `scheme`, `port`, `host`, `address`, `userinfo`, `redirect`, `header`.

#### Scenario: Outcome counted

- **WHEN** a module makes one successful and one refused request
- **THEN** the counter shows one `outcome="ok"` and one `outcome="blocked"` for that caller
