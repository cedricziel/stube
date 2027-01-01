# Design

## Context

[`several-calendars`](../several-calendars/design.md) gives a person added calendars with a
name, a colour, shares, hiding, deletion for 30 days and rules for an owner who leaves.
`Store::open` is the one way to a calendar for REST, MCP, CalDAV and import. Import already
splits a calendar file into one stored text for each `UID`, with its changed days, compares
it with what is stored and writes the difference in one transaction.

What is missing, as of `8692ab675` on December 31, 2026:

- **A way out.** `Capability::HttpOutbound(Hosts)` exists in `stube-sdk` and no service
  provides it, so a module that declares it stops the start. Only groups for notifications of
  [`notifications-and-outbound`](../notifications-and-outbound/tasks.md) are built. Its groups
  1, 2 and 4 to 7 are open.
- **One guard exists elsewhere.** `stube-identity/src/egress.rs` fetches documents of sign-in
  providers with checked addresses. It follows no redirect and is not open to modules.
- **Cancelled events.** Nothing in Calendar reads `STATUS`. A cancelled event looks normal.
- **Numbers.** The module contract is 1.58, so this change takes 1.59. The last migration of
  Calendar is 0010.

## Goals / Non-Goals

Goals: a family trusts a school calendar in Stube, its address stays secret, and no feed can
reach into the home or overload the server. Non-goals are in the proposal.

## Decisions

### 1. The smallest part of the guarded client

Calendar gets no client of its own. This change builds the part of `http_outbound` that one
module needs to read one public document. The rest stays open in its change.

| Open there | Taken here | Stays there |
| --- | --- | --- |
| 1.1 Host patterns | Nothing. A manifest with `Hosts::Allow` stops the start, so that no module believes in a list that nobody enforces | Patterns |
| 1.2 Request types | `OutboundRequest::get`, `OutboundResponse`, `EgressError` | Methods, headers, body, problem types |
| 1.3 Trait and accessor | All, with the WIT interface and contract 1.59 | – |
| 1.4 Check patterns at the start | Only the refusal above | The check |
| 2 Mail contract | Nothing | All |
| 4.1, 4.2 Crate and address rules | All, moved from Identity | – |
| 4.3 Address rules of a URL | HTTPS, port 443, no user name, IP literals in any spelling | Narrower ports for a request |
| 5.1 Checked lookup | All, moved from Identity | – |
| 5.2 Connect only to checked addresses | Yes | The second look at the peer |
| 5.3 TLS, no proxy, no cookies | All | – |
| 6.1 Allowlist and headers | A fixed user agent without the address of the instance | Allowlist, header rules |
| 6.2 Redirects | At most 3, also to another server, each checked anew, never to `http:` | Rules for methods and credentials: a request has neither |
| 6.3 Limits | Time and size, which a request can only lower | A limit for each caller |
| 7.1 Configuration | `[http_outbound] deny` | Everything else |
| 7.2 Private ranges for named callers | Nothing | All |
| 7.3 Records | No path or query in any record, and the service registered | Metrics, `for_core` |

Group 3 there is about notifications and built. Group 8, Identity on the shared client, stays
open. Only its address rules move now, because two lists of special addresses would drift
apart.

```rust
pub trait HttpOutbound: Send + Sync {
    /// Says without any request whether the rules for a URL allow it.
    fn check(&self, url: &str) -> Result<(), EgressError>;
    fn send(&self, req: OutboundRequest) -> BoxFuture<'_, Result<OutboundResponse, EgressError>>;
}
#[non_exhaustive] pub struct OutboundRequest { pub url: String,
    pub accept: Cow<'static, str>, pub timeout: Option<Duration>, pub max_response_bytes: Option<u64> }
#[non_exhaustive] pub struct OutboundResponse { pub status: u16, pub body: Bytes,
    pub host: String }  // the final answering server, ASCII only, complete bounded response
#[non_exhaustive] pub enum EgressError { DestinationNotAllowed(Reason), UpstreamFailed,
    UpstreamTimeout, ResponseTooLarge, TooManyRedirects }
```

`check` lets Calendar refuse a wrong address while the person still looks at the form,
without a second copy of the rules. `OutboundRequest::get(url, accept)` takes
`impl Into<Cow<'static, str>>`, so a WIT guest passes an owned string without a leak. Every
type is `#[non_exhaustive]`, so the open parts can follow as additions. `Reason::Invalid`
separates a malformed or hostless URL from a refused destination; a private redirect
destination is `Address`, and a missing or malformed redirect `Location` is `Redirect`. Each
hop is checked before that hop is sent, so a later refusal still leaves earlier hops already
sent. `Debug` and `Display` of a request hide the URL and `Accept` value; of a response hide
the body and host, and `Debug` shows only status and body length; no error carries a URL.
The redaction covers `Accept` because a media type may carry a secret, the body because it is
untrusted content, and the answering host because a name can itself carry a secret. A final
answer is a complete HTTP response within the limits, including `4xx` or `5xx`; an aborted,
oversized or timed-out transfer gives no new host, so consumers keep the earlier name. Text
instead of a parsed URL keeps the SDK free of a new dependency and maps to WIT as it is:

```wit
interface http-outbound {
  check: func(url: string) -> result<_, egress-error>;
  send: func(request: outbound-request) -> result<outbound-response, egress-error>;
}
```

**Which addresses.** The rules of Identity, with one difference from the plan of
`notifications-and-outbound`: they also refuse the server's own networks. A home with public
IPv6 has a NAS at a global address, and a list of private ranges alone would let a feed reach
it. The rule reads each interface at every lookup and refuses its address and, for IPv6, its
/64.

**The limit of that rule: it knows only the interfaces that the server process sees.** In a
container on a bridge network these are the container's own. The home's public /64 is on the
host, so the rule does not find it, and a feed could name a NAS there. The same holds behind a
reverse proxy on another machine, for a second /64 of the home and for the router's public
IPv4 address. Stube cannot tell from inside that something is missing. `[http_outbound] deny`
closes the gap: the operator lists the prefix that the provider gave the home, often a /56.
With host networking the /64 is visible and needs no entry. When the provider changes the
prefix, the entry has to change too. The operator guide must say all of this, with an example
and a way to look the prefix up, in the pull request that brings the client. Private and
unique-local ranges are refused everywhere and need no entry. The host adds
`identity.egress_deny` to the list, so an operator who has set that one is protected here too.

**Which client.** `reqwest` with a resolver that returns only checked addresses, as in
Identity. It connects to nothing else, so a second answer of a name server is never used. The
plan names `hyper-util`, to compare the peer before the first byte. The kernel reports the
address that was dialled, so this finds a mistake in our connector and no intermediary. It
stays open there as a second line. System root certificates replace `webpki-roots`, as today.

**Redirects** are followed by our own loop. Each step parses, checks, looks up and connects as
if it were the first. Publishers move feeds often and to other servers, so following none, or
only those within one server, would fail many.

Each step is a new request with `Host`, `User-Agent`, `Accept` and `Accept-Encoding`, and nothing
else. There is no `Referer`, `Origin`, cookie or credential. The next address is the `Location`
alone, resolved as RFC 9110 says. A relative one stays on the server that sent it. No path or
query of an earlier step is added, and a fragment is never sent. A publisher that writes its
own secret into the `Location` has sent it on itself. The answer names the server that sent it,
as `host`, and never its URL.

**Limits.** 10 seconds for everything, 5 MiB after any decoding. The request asks for
`identity` encoding and the client decodes nothing, so a small body cannot grow.

Alternatives: a client in Calendar repeats the guard for one module. Building groups 1 to 7
as planned costs four options that nobody uses yet. Opening Identity's client to modules would
put a core crate's internals into the contract.

### 2. A subscription is an added calendar with one more row

```sql
-- 0011_subscriptions.sql
CREATE TABLE subscriptions (
    household_id uuid NOT NULL,
    calendar_id uuid NOT NULL,
    address bytea,            -- sealed. null: nobody's address is there
    asked_at timestamptz NOT NULL DEFAULT now(), -- since when this address is to be read
    attempt uuid,             -- the read that may store its result
    attempted_at timestamptz,
    refreshed_at timestamptz, -- the last success
    problem text,             -- one of the fixed reasons. null: none
    answered_by bytea,        -- sealed. the server of the last answer, if another one
    skipped integer NOT NULL DEFAULT 0,  -- events that could not be read
    withheld integer NOT NULL DEFAULT 0, -- private events, of which nothing is kept
    PRIMARY KEY (household_id, calendar_id),
    FOREIGN KEY (household_id, calendar_id) REFERENCES calendars (household_id, id)
        ON DELETE CASCADE
);
SELECT core.enable_tenant_isolation('subscriptions');
-- When a person asked for a read, for the limit of an hour. It hangs on their private
-- calendar and not on the subscription, so that deleting one gives nothing back.
CREATE TABLE subscription_requests (
    household_id uuid NOT NULL,
    id uuid NOT NULL,
    private_id uuid NOT NULL,
    asked_at timestamptz NOT NULL,
    PRIMARY KEY (household_id, id),
    FOREIGN KEY (household_id, private_id) REFERENCES calendars (household_id, id)
        ON DELETE CASCADE
);
CREATE INDEX subscription_requests_recent
    ON subscription_requests (household_id, private_id, asked_at);
SELECT core.enable_tenant_isolation('subscription_requests');
```

The calendar keeps the type `calendar/added` and its row in `calendars`, so shares, colours,
hiding, search, CalDAV addresses, deletion and the rules for leavers apply without new code.
Clients know its `kind` (`added`) and the `subscription` field that only a subscription has.
A new kind would break lists of kinds that they hold on to, as `calendar-birthdays` found. A
calendar is a subscription from its first moment or never.

`GET /calendars` adds, only for a subscription:

| Field of `subscription` | Who gets it | Meaning |
| --- | --- | --- |
| `state` | All who see it | `waiting` for the first read, `current`, `failing`, `stopped` when nobody's address is in use |
| `refreshed_at` | All who see it | The last success, or null |
| `server` | Owner | The host name of the address, in ASCII form |
| `answered_by` | Owner | The host name of the last answer, only when it is another one than `server` |
| `problem` | Owner | `address`, `unreachable`, `answer`, `not_calendar`, `too_large`, `damaged`, `no_uid`, `private`, `empty`, `delayed` or `sealed` |
| `skipped` | Owner | How many events could not be read |
| `private` | Owner | How many events the feed marks as private. They are not stored |

`asked_at` is since when this address is to be read: subscribing sets it, restoring and
entering a new address set it again, and **Refresh now** does not. When an address is stored,
no problem is stored, and `greatest(refreshed_at, asked_at)` is more than three hours old, the
state is `failing` for everyone and the owner sees `delayed`, meaning "Stube could not read this
calendar for some time. It tries again every hour." A stored problem comes first, and a good
read ends it. It is derived while reading, never stored, so a full disk that turns a read into
a dead job cannot hide behind `current` or `waiting`. The same holds for a first read that never
ended. While the owner may not read, because they are a guest, have left or have no owner, the
state is `stopped` and the owner sees no stored reason and no `delayed`, even when either would
otherwise apply; becoming a member again brings the usual state back.

**Read-only.** `Place` gets `subscribed`. `edits()` and `editable()` are then false for
everyone, and every write asks one of them. A caller who may write and not read finds no
subscription at all, because they could change none. The checks for who shares, renames and
ends it stay on the owner. The core still accepts the role "can change" for the object. It
grants nothing here, and a subscription never becomes a normal calendar, so it never will.

### 3. The address, and who may enter it

It is sealed with `ctx.sealer()` for the purpose `stube/calendar/feed-address/v1` and the
household and calendar as context. A copy of the row in another calendar does not open. It is
opened in the job, and for the server name in the owner's list.

Only the owner sees the servers, and nobody sees more. The address is never returned, also not
to its owner. A person who has lost it finds it at the school. An unreadable or unknown body
field gets one fixed validation answer and never the sent text. The lists carry `server` and
`answered_by`; every answer to a change leaves both out over REST and MCP.
A screen or a screenshot could otherwise carry it on. The path and the
query never appear in a route of ours, so no access log has them. The job's payload is the
calendar ID. The replay of REST keeps a plain SHA-256 of the request until it expires, which does not reveal a secret
that is long enough to be one.

**The server that answered.** A redirect can end at another server. `answered_by` is its name,
sealed for the purpose `stube/calendar/feed-server/v1`, because a name can carry a secret too. It
is stored with the result of a read that got a final answer, meaning a complete HTTP response
within the limits, including `4xx` or `5xx`, and is null when that server is the one in the
address. An aborted, oversized or timed-out transfer, or one refused before an answer, is no
final answer and leaves it. A new address and the deletion of an address clear it. A restored
calendar keeps it, since its address is the same. No export has it.

**Only a person enters an address.** `POST /subscriptions` and `PUT /calendars/{id}/address` have
no MCP tool. This exemption is only written down: at the top of their file, as in
`stube-calendar/src/save.rs`, and tests show that no tool takes an address. Nothing is
registered. `ParityExemption::new(tool, reason)` of the SDK is for the other direction, a tool
without a route, and the start refuses one that names a tool which does not exist. Two reasons:

- The address is a secret. In a tool call it would pass through the assistant and its provider.
- An address is an outgoing request. An assistant that follows planted text could put what it
  has read into the path or the query, and Stube would send it every hour. A question that hides
  the address, as it must, cannot show that.

An API token of an assistant's client could do the same without a tool. So both routes accept
one kind of caller: `principal.kind()` is `User` **and** `principal.client_id()` is exactly
`stube-web`. The check uses only what the gateway has authenticated, needs nothing new in the
core or the SDK, and was compared with the code at `c8d2e1502`:

| Caller | Kind and client | Answer |
| --- | --- | --- |
| Web session | `User`, `stube-web` | Accepted |
| Module view in Hub | `User`, `stube-web`. The handoff starts a session of its own for that client | Accepted |
| API grant of a registered client or one with a metadata document | `User`, its own ID | 403 |
| The same after a token exchange | `User`, its own ID. An exchange needs a token of the same client | 403 |
| Personal access token | `User`, `pat:<id>` | 403 |
| Stube's apps, TV and command line | `User`, `stube-app` and others | 403 |
| Service account, share link | `Service`, `Link` | 403 |
| Token for `/mcp`, app password | – | 401 from the gateway, as today |

`User` alone is not enough: every token for `/api` that a person grants to a client has it. The
name `stube-web` cannot be borrowed. It is a confidential client without a secret, so
`/oauth/token` refuses it, and only the token service inside the server issues its tokens
(`stube-identity/src/web.rs`). Hub reaches it through `stube-web/src/bff/handoff.rs`, which takes
only a `User` token of `stube-app`. `stube-app` itself is refused, because no native screen
needs the routes. A header such as `Origin` or `Sec-Fetch-Site` is no proof and is not asked.

The check runs at the start of the handler, before the body is parsed and before the calendar
is looked up. The gateway reads and fingerprints a body only when the request carries an
`Idempotency-Key`; a refusal is marked not replayable, so no row stays. A refused caller learns
nothing about an ID, and nothing is stored, counted or queued. It is one function, and both
routes name it.

**What an assistant does instead.** The descriptions of `calendar_create_calendar` and
`calendar_list_calendars` say: to subscribe, send the person to `/app/calendar/subscribe` on
their own Stube server, and for a new address to the calendar's menu in Calendar. They also say
to add no name, address or query and not to ask for the address. The route is fixed. The form ignores a query, a fragment and anything a
window was opened with, and replaces the address bar with the bare route. A link that filled it
in would let an assistant choose the address and leave only a press to the person. All other
tools work on a subscription as on any calendar, and `calendar_refresh_calendar` reads only an
address that a person entered.

Alternative: a tool with a question each time. The person would agree to a server's name and not
to what is sent there.

### 4. When it is read

`calendar.feeds` is a recurring job for each household, once an hour. It adds one
`calendar.feed` job for each subscription that is due, at a minute that follows from the
calendar's ID. So no publisher gets every Stube at the same second. Subscribing, a new
address, a restore and **Refresh now** add the same job without delay. The two have different
dedup keys: with one key, a button press would find the job that waits for its minute and do
nothing. The jobs have a queue of their own, so a slow school delays no other work. At most
four requests run at once by default, each holding at most 5 MiB.

A read has three steps, and no transaction is open while it waits for the network:

1. A short transaction checks that the calendar is not deleted, that it has an address, and
   that its owner holds `view` now. A guest and a leaver do not. It writes a new `attempt`.
2. The job fetches and reads the feed.
3. One transaction locks the calendar's row, checks all of step 1 again and that `attempt` is
   still its own, takes the lock for new events, and stores the result with the job's end. This
   holds for a failure as for a success.

**A change ends the reads under way.** A new address, a deletion, a restore, taking over and
the deletion of an address lock the same row and set `attempt` to null in their own transaction.
They do not wait for the next job to replace it. An `attempt` that is null matches no read. So a
read that began before stores no event, state, reason, time, count or server, whether it ends
before or after the next one begins. Without that, a calendar that is deleted and restored
within a read would pass every check of step 1 again, and a new address would get the events of
the old one. A new address also clears `problem` and `answered_by`. A newer read replaces
`attempt` in step 1 and has the same effect.

An owner who becomes a guest changes no row of Calendar. Step 3 asks for their access again. If
they are a member again by then, the address and the events are still theirs, and the result is
right. The lock order of `several-calendars` decision 5 holds: the job never takes the household lock.

When a calendar loses its owner, the same statement that clears `account_id` fires a trigger on
`calendars` that deletes the address, the server that answered, the problem, the attempt and both
counts of its subscription, also while Calendar is switched off. Taking a calendar over calls the
same reset again. A failed read is not repeated before the next hour. Only a failure of our
own database is. If that failure repeats until the job is dead, nothing is written: the reason
`delayed` is derived when the list is read from `greatest(refreshed_at, asked_at)` older than
three hours, for a first read that never ended too. While the owner may not read, the state is
`stopped` and neither a stored reason nor `delayed` is shown. For `delayed` the owner sees "Stube
could not read this calendar for some time. It tries again every hour."; the next good read ends
it.

**Ten requests in an hour.** Subscribing, a new address, a restore and **Refresh now** each make
the server send a request to a place that a person chose. One rule covers the four, in one
function that each calls after access and input are checked and before it changes or queues
anything:

1. The transaction holds the household lock, as every change of a calendar does. So two
   requests of one person count one after the other.
2. It deletes the person's rows that are older than 60 minutes and counts the rest. With 10
   it answers 429 `rate-limited`, with `Retry-After` until the oldest is 60 minutes old. The
   time is the clock after the lock and not the start of the transaction.
3. Otherwise it adds a row, in the same transaction as the change, the job and the kept answer.

A refused or failed request rolls back and counts nothing. A repeated one gets the kept answer
before this rule is asked. The 429 itself is not kept, so the same key works later. **Refresh
now** within a minute of the last attempt asks for no read, so it answers as usual and counts
nothing. Later it counts, also when the read before it still waits in a busy queue. A restore of
a calendar without an address, such as one that somebody took over, asks for no read and counts
nothing. The hourly job never counts and is never
stopped by the limit. It also deletes old rows of people who did not come back. After a night
without power, or when a guest becomes a member again, a calendar can show `failing` for up to
two hours until its next read; that is true and accepted.

The rows belong to the person and not to a calendar, so deleting and subscribing again resets
nothing. The limit holds for a person in one household, because each transaction acts in one.
Someone in two households has it in each. MCP has no header for the wait, so the text of the
problem names it too. The limit of the gateway stays as it is: it counts requests to Stube, and
this one counts requests that Stube sends.

### 5. What a refresh does with the events

The code of the import splits the feed and compares each event by a digest that ignores
`DTSTAMP`. It moves from `Store` to functions over a household transaction, because a job has
no caller.

| In the feed | In Stube |
| --- | --- |
| New `UID` | A new event |
| Known `UID`, other text | The same event and ID, new text and revision |
| Known `UID`, same text | Nothing |
| A changed day (`RECURRENCE-ID`) | Part of the text of its `UID`, which is replaced as a whole |
| `STATUS:CANCELLED` | Stays, and is shown as cancelled, see decision 6 |
| A stored `UID` that no event has, in a feed whose structure is sound and where every event has one | The event is deleted, and search forgets it |
| Any part of a `UID` is private | Nothing is stored. A stored event of that `UID` is deleted like a missing one. Counts once in `private` |
| A closed event with a line fault, invalid text or too large, not private, and one usable `UID` | The stored event stays and counts in `skipped` |
| A repeated event or day (`Reason::Repeated`) | The first one stays stored; the repeated one counts in `skipped` |
| Structure damage: a line cannot be tied to one event | A failure, `damaged`. Nothing changes |
| A closed event without one usable `UID`, including two different `UID` lines | A failure, `no_uid`. Nothing changes |
| Only private events | A success. The stored events are deleted |
| No event at all, private ones included, and Stube has some | A failure, `empty` |

**A closed event without a usable `UID`** fails the whole refresh with `no_uid`, also when it
has two different `UID` lines. A `UID` whose line is directly followed by a malformed line is
unusable to a feed for its whole group, so a cut folded `UID` cannot name the wrong event. An
event without an end is structure damage and fails as `damaged` before this. It may be a new
event or any stored one. If skipped, Stube would think the feed dropped it and delete it. The
import makes up a `UID` from a hash, which in a feed would change with every edit; so nothing
is stored, the last good events and their time stay, and the owner reads that the feed has an
event without a usable ID. Tasks and other parts that are no events do not count. A closed
private event without a usable `UID` fails earlier as `private` when its mark cannot be
assigned. The import keeps its rule.

**When structure is damaged.** `CalendarFile::structure_is_damaged()` is true only when a line
cannot be tied to one event: a wrong or unexpected `END`, a part left open, a part of `PARTS`
inside another part, a `BEGIN` without a value, a valid line with a name and a colon outside
every calendar, a bare CR directly in the calendar, a `BEGIN` or `END` line read differently
(trimmed value, leading byte order mark, or indented after a blank physical line), `DTSTART`,
`DTEND`, `DURATION`, `RRULE`, `RDATE`, `EXDATE` or `RECURRENCE-ID` directly in the calendar, or
a faulty closed `VTIMEZONE` with no readable `TZID`. An `End` line inside an open part whose
trimmed value is neither an open name nor a known component (`VCALENDAR`, `PARTS`, `VALARM`,
`STANDARD`, `DAYLIGHT`) is only a line fault of that part. `Begin: 9am`
inside a part stays structure damage, because the reader cannot know what follows it. A closed
part of an unknown kind inside an event is no damage. A line without a colon or with an invalid name, a bare CR inside a part, a
second once-only property, an unknown top-level part and too many inner UIDs are not structure
damage. Nor are a line without a colon after `END:VCALENDAR`, trailing blank lines, blank
lines before a normal line, a byte order mark at the start of the file, an unknown valid
property name or an unreadable rule value; the text is stored as it came.

Such damage fails the whole refresh with `damaged`: nothing is stored, changed or deleted; the
last good events and their time stay; and only the owner sees "This calendar cannot be read
fully". A line fault belongs to the event whose part or used time zone contains it; a fault in
a repeated part also belongs to the event it repeats. An event that names a zone neither
defined nor known to `Clock::named` gets the line fault when its calendar has a faulty zone.
`FileEvent::has_line_fault()` reports it, recorded once per top-level part. An event with a
line fault, invalid text or too large, with one usable `UID`, is skipped, and the other events
refresh. A repeated once-only property is no line fault. Checks run: `private` (the wider
privacy damage flag, unchanged), then `damaged`, then `no_uid`, then the rest. A damaged file
with a private mark still fails as `private`.

For the events left out, `LeftOut` of `stube-ical` learns the `UID`, or that there is no usable
one, whether it was an event, and whether it is private. A feed that shrinks without being empty
counts as true: a new school year looks like that. An empty one is kept until the feed has
events again or the owner unsubscribes. No time limit decides that for them.

Everything is stored in one transaction with statements of 500 rows, as for an import. The
rule of 500 rows for each transaction would show half a feed. The limits of 5 MiB and 5,000
events keep it short. One feed is parsed and stored at a time in each process, beside the two
places for imports, so an import never waits for a school.

**Repetition** is not unrolled when it is stored. The limits of `stube-ical` for one event and
the budget of each answer hold, as for an imported event.

**Private events.** They are never stored, whoever sees the calendar. Otherwise a later share
would show them, and a rule at that moment would come too late for search and phones. A missing
`CLASS`, or a `CLASS` of `PUBLIC` in any case, is public. Any `CLASS` line whose value is not
`PUBLIC` is a private mark, so repeated `CLASS` lines are not public when any of them is not.
RFC 5545, section 3.8.1.3, asks to treat an unknown value as private.

For a sound file the choice is made for a whole `UID`, before anything is compared: a UID is
private when any part with it is private, and a trailing space makes a different UID. One
private day says that the series has something to hide, and leaving out only that day would show
the original time of it. The reader of `stube-ical` must therefore remember "private" for each
part it closes: also for a part that it drops as repeated. A file that cannot be read fully, or
in which a private mark cannot be assigned to one event, and that has any mark other than
`PUBLIC`, makes every event of it private. A file without any mark other than `PUBLIC` behaves as
before. A byte order mark at the start of any line is stripped. A read that fails as a whole
tells nothing about single events, so the last good ones stay, also one that has become private
in the meantime. The next good read removes it.

**A feed cannot ask.** Nobody can consent to a feed with a file that cannot be read fully, or in
which a private mark cannot be assigned to one event, and that has any mark other than `PUBLIC`.
Such a refresh fails as a whole: no event is stored or removed, the stored events stay as they
are, and the owner sees the reason `private`. This applies to groups 4 onwards.

**No old copy stays in Stube.** The event is deleted in the transaction that stores the read, and
search forgets it in the same one and not in a later job. REST, MCP and web read that table.
CalDAV answers 404 for its address, and the changed tag of the collection makes a phone load the
list again and drop its copy. An export reads the table when it runs. No answer that is kept for
a repeated request holds an event of a feed. What Stube cannot call back is named in the guide:
an archive that somebody made before, a backup, and a phone that has not been online since.

The number tells the owner why something is missing, and nothing else about it. Others do not
get it, because it says that there is something to ask about.

**The question before a share** says that all events can be seen and that events which the feed
adds later are included. The sentence "also those marked private" of `several-calendars` is left
out for a subscription, since it would be wrong.

### 6. Cancelled

`occurrences` of `stube-ical` reads `STATUS` of the day or of its series. The answer gets
`cancelled`, only when true. Dropping the event would be less work, but a parent who planned
around the sports day should see that it is cancelled and not wonder. It counts for every
calendar, since phones write the same line. The watch leaves cancelled events out when it
looks for the next one.

### 7. No alarms, also on the phone

Stube rings nobody itself. A phone does, from a `VALARM` that it gets over CalDAV. In a shared
subscription a stranger's file would decide when the phone of every family member rings. So
`stube-ical` reads lines plainly, as `Resource::parse` does, and takes the lines from
`BEGIN:VALARM` to `END:VALARM` out of each accepted event before the feed compares and stores
it. `without_alarms` returns `None` when `Resource::parse` refuses the result, or when a line
left would be `BEGIN:VALARM` or `END:VALARM` once byte order marks and leading spaces are
ignored; a feed counts `None` as a damaged event. An unclosed alarm stops at its event or the
next calendar part, so it cannot hide a private mark or merge two events. Then no surface and
no export has one, and there is no second place to forget.

CalDAV shows the calendar as any other that the person can only see: `read` and no right to
write, 403 with `DAV:need-privileges` for a write. It does not mark it as a subscription,
because the clients' own property for that contains the address. A phone may still add its own
default alert. That is the person's choice on their phone, and the guide says where it is.

Alternative: take alarms out only for other people. The owner's phone would then ring from the
feed too, and one stored event would have two texts and two revisions.

### 8. Ending it

`DELETE /calendars/{id}` is the unsubscribe. It works as for every added calendar: only the
owner, all shares end, and 30 days to bring it back. The sealed address waits with the events
and goes with them. A route of its own would do the same with other words. The question says:
"Stop following “School”? Its 42 events go from Stube. The school's calendar stays as it is."

### 9. Screens

**New calendar** gets a second choice beside it, **Subscribe to a calendar**, with address,
name and colour, at `/app/calendar/subscribe`. Under the address it says: "The server can pass
Stube on to another public server. Each of them learns your home's internet address." The form
for a new address says the same. The list says "Subscribed" under the name, and the state in
words when it is not current: "Last refreshed yesterday at 14:07". The owner also reads "3 private events are not
shown" and, apart from it, "1 event could not be read". When another server answered, the
owner reads "example.org, answered by files.example.net". After 429 the page says when they can
ask again and keeps what was typed. The owner's menu has **Refresh now**, **New
address**, rename, colour, share and **Unsubscribe**. After a subscription or a press the page
asks `GET /calendars` again for up to 30 seconds, which reads what the job stored. A client
cannot always tell that a requested read is done; when the 30 seconds are over the page shows
what it has. The share
panel offers only "can see". The form clears the address when it closes. Existing components
of `@stube/ui` and the calendar's `Naming` form are enough. German and formal German follow.

### Data, events and exports

Owned: the tables `subscriptions` and `subscription_requests` in the schema of Calendar.
CloudEvents, activity and audit: none new. The jobs `calendar.feeds` and `calendar.feed` are not shown to the household. On
disk nothing changes. Exports hold each event as RFC 5545 text, and `calendar.json` gets
`subscribed` and `refreshed_at`. A restored instance needs its master key to read the
addresses. Without it the reason is `sealed`, and the events are there.

A refresh changes no access, so it moves no ACL epoch. Phones notice it by the ETags and the
tag of the collection.

## Risks / Trade-offs

- [A feed's own server learns the home's public address and that Stube reads it] → That is
  what following means, also for a server that the feed leads to. Form and guide say it, the
  owner sees who answered last, and the user agent names no instance.
- [A program that controls the person's browser, or holds the session of the web or of an app,
  can enter an address] → It can do everything that the person can. The rule of decision 3 keeps
  out clients with a token of their own, and no program that acts as the person.
- [A feed with one event without a `UID` is never read] → The owner reads why, and the last good
  events stay. Skipping it could delete a real event.
- [A program stamps every event anew on each download, in more than `DTSTAMP`] → All events
  get new revisions each hour, and phones load them again. It is bounded by 5,000 events.
  Look at `LAST-MODIFIED` when a real feed shows it.
- [Text of a feed can carry instructions for an assistant] → The answers stay marked as
  controlled by others, as for imported events.
- [A public name of the home, on IPv4, leads back through the router] → The router's address
  belongs in `[http_outbound] deny`, as the operator guide says for sign-in.
- [Stube in a container does not see the home's public IPv6 network] → The operator denies the
  prefix. The guide says so where the container is set up. See decision 1.
- [Someone who tries out several addresses reaches 10 requests] → The page says when the next one
  is possible. The hourly read goes on.
- [Libraries log more than we do] → One test reads all log lines at the finest level.
- [A publisher makes up new UIDs for each download] → Events are replaced and not doubled.
  Their IDs and links change.

## Migration Plan

`0011_subscriptions.sql` adds two tables, a function and a trigger, and touches no row. The number 0011 is reserved for this
change. **Rollback:** end the subscriptions or export them, restore the backup from before
the upgrade and start the previous binary, which refuses a newer schema. A binary that ignored
the table would let people edit subscribed events.

Groups 1, 2, 3a and 3b can be merged one by one. Groups 4 to 8 are merged together, so that no version
stores an address that nobody can end or replace, or sends requests without a limit. The
screens follow in groups 9 and 10, and the form to subscribe comes last. The first release is
groups 1 to 10.

SDK: additive, contract 1.59, which is reserved for this change.

## Spec amendments

To be written in the pull request that builds each part, with the reason:

- `notifications-and-outbound`, group 2 here (contract 1.59): D2 (own networks refused, `deny`, `reqwest`
  first, system root certificates, URL as text, `check`, bounded `Accept` as `Reason::Header`,
  mixed DNS answers never falling back to unchecked addresses, answer `host` only from the last
  hop URL, complete bounded `4xx`/`5xx` yielding it and aborted transfers yielding only an
  error), D13 (this slice), and in its tasks what is left of groups 1 and 4 to 7. Its spec
  keeps every requirement.
- `several-calendars`, groups 4 and 7 here: feeds are no longer a non-goal, `can_change` is
  false for the owner of a subscription, the question before a share of one, and what taking one
  over does to the address.
- `member-calendars`, group 3b here: an import counts an event as private when any `CLASS` line
  or a repeated part says so; a file that cannot be read fully, or in which a private mark cannot
  be assigned to one event, and that has any mark other than `PUBLIC`, asks for every event as
  `may_be_private`, while a feed fails the whole refresh and keeps its events. Its import spec
  carries the same rules.
- `calendar-reminders`, group 3b here: "keep what another app set" does not cover a feed.

## Roadmap decisions

Decided on December 31, 2026. No product question is open.

| Question | Decision | Group |
| --- | --- | --- |
| Who can enter an address? | Only a person, in the form on the web or in Hub. No assistant, token or link | 4, 8 |
| Who sees the address? | Nobody again after it is entered. The owner sees the names of the servers only, and others not even that | 4 |
| May a feed lead to another server? | Yes, at most three times and only to public ones. The form says so, and the owner sees who answered last | 2, 6 |
| What if an event has no usable `UID`? | The whole refresh fails and nothing changes | 6 |
| How often is a feed read? | Once an hour | 5 |
| Are private events of a feed stored? | Never, also when nobody else sees the calendar. The owner sees their number | 5 |
| Is a cancelled event shown or left out? | Shown, crossed out | 3 |
| Do past events stay when a feed only publishes the next weeks? | No. Stube shows what the feed has | 5 |
| Does an empty feed ever empty the calendar? | No. The owner decides by unsubscribing. A feed with only private events is not empty | 5, 6 |
| Can other people than the owner press Refresh now? | No | 6 |
| How often can one person cause a read? | 10 times in 60 minutes, over all subscriptions | 8 |
| What becomes of a shared subscription when its owner leaves? | It stays with its last events and is no longer read | 7 |
| Can the owner replace the address in the first release? | Yes, before the screens are there | 8 |
| May an operator allow a feed from the home network? | Not in the first version | none |
| Does Stube tell people about a moved or cancelled event? | Not yet | none |
