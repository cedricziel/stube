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
- **Numbers.** The module contract is 1.57, so this change takes 1.58. The last migration of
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
| 1.3 Trait and accessor | All, with the WIT interface and contract 1.58 | – |
| 1.4 Check patterns at the start | Only the refusal above | The check |
| 2 Mail contract | Nothing | All |
| 4.1, 4.2 Crate and address rules | All, moved from Identity | – |
| 4.3 Address rules of a URL | HTTPS, port 443, no user name, IP literals in any spelling | Narrower ports for a request |
| 5.1 Checked lookup | All, moved from Identity | – |
| 5.2 Connect only to checked addresses | Yes | The second look at the peer |
| 5.3 TLS, no proxy, no cookies | All | – |
| 6.1 Allowlist and headers | A fixed user agent without the address of the instance | Allowlist, header rules |
| 6.2 Redirects | At most 3, each checked anew, never to `http:` | Rules for methods and credentials: a request has neither |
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
#[non_exhaustive] pub struct OutboundRequest { pub url: String, pub accept: &'static str,
    pub timeout: Option<Duration>, pub max_response_bytes: Option<u64> }
#[non_exhaustive] pub struct OutboundResponse { pub status: u16, pub body: Bytes }
#[non_exhaustive] pub enum EgressError { DestinationNotAllowed(Reason), UpstreamFailed,
    UpstreamTimeout, ResponseTooLarge, TooManyRedirects }
```

`check` lets Calendar refuse a wrong address while the person still looks at the form,
without a second copy of the rules. Every type is `#[non_exhaustive]`, so the open parts can
follow as additions. `Debug` of a request leaves the URL out, and no error carries one. Text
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
/64. Other prefixes of the home belong in `[http_outbound] deny`. The host adds
`identity.egress_deny` to it, so an operator who has set that one is protected here too.

**Which client.** `reqwest` with a resolver that returns only checked addresses, as in
Identity. It connects to nothing else, so a second answer of a name server is never used. The
plan names `hyper-util`, to compare the peer before the first byte. The kernel reports the
address that was dialled, so this finds a mistake in our connector and no intermediary. It
stays open there as a second line. System root certificates replace `webpki-roots`, as today.

**Redirects** are followed by our own loop. Each step parses, checks, looks up and connects as
if it were the first. Publishers move feeds often, so following none would fail many.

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
    attempt uuid,             -- the read that may store its result
    attempted_at timestamptz,
    refreshed_at timestamptz, -- the last success
    problem text,             -- one of the fixed reasons. null: none
    skipped integer NOT NULL DEFAULT 0,
    PRIMARY KEY (household_id, calendar_id),
    FOREIGN KEY (household_id, calendar_id) REFERENCES calendars (household_id, id)
        ON DELETE CASCADE
);
SELECT core.enable_tenant_isolation('subscriptions');
```

The calendar keeps the type `calendar/added` and its row in `calendars`, so shares, colours,
hiding, search, CalDAV addresses, deletion and the rules for leavers apply without new code.
Clients know its `kind`. A new kind would break lists of kinds that they hold on to, as
`calendar-birthdays` found. A calendar is a subscription from its first moment or never.

`GET /calendars` adds, only for a subscription:

| Field of `subscription` | Who gets it | Meaning |
| --- | --- | --- |
| `state` | All who see it | `waiting` for the first read, `current`, `failing`, `stopped` when nobody's address is in use |
| `refreshed_at` | All who see it | The last success, or null |
| `server` | Owner | The host name of the address, in ASCII form |
| `problem` | Owner | `address`, `unreachable`, `answer`, `not_calendar`, `too_large`, `empty` or `sealed` |
| `skipped` | Owner | How many events could not be read |

**Read-only.** `Place` gets `subscribed`. `edits()` and `editable()` are then false for
everyone, and every write asks one of them. A caller who may write and not read finds no
subscription at all, because they could change none. The checks for who shares, renames and
ends it stay on the owner. The core still accepts the role "can change" for the object. It
grants nothing here, and a subscription never becomes a normal calendar, so it never will.

### 3. The address

It is sealed with `ctx.sealer()` for the purpose `stube/calendar/feed-address/v1` and the
household and calendar as context. A copy of the row in another calendar does not open. It is
opened in the job, and for the server name in the owner's list.

It is never returned, also not to its owner. A person who has lost it finds it at the school.
A screen, an assistant's memory or a screenshot could otherwise carry it on. The path and the
query never appear in a route of ours, so no access log has them. The job's payload is the
calendar ID. The audit and replay of MCP keep a keyed hash of the arguments. The replay of
REST keeps a plain SHA-256 of the request until it expires, which does not reveal a secret
that is long enough to be one.

**An assistant could send data out** by subscribing to an address that carries it. So
`calendar_subscribe` and `calendar_set_address` use `always_confirm`, and the question begins
with the server: "Reads example.org every hour, for a calendar that only you see (School)".
The name, which the assistant chose, stands last. The tool's description says that the address
passes through the assistant and that the form in Calendar avoids that.

### 4. When it is read

`calendar.feeds` is a recurring job for each household, once an hour. It adds one
`calendar.feed` job for each subscription that is due, at a minute that follows from the
calendar's ID. So no publisher gets every Stube at the same second. Subscribing, a new
address, a restore and **Refresh now** add the same job without delay. The two have different
dedup keys: with one key, a button press would find the job that waits for its minute and do
nothing. The jobs have a queue of their own, so a slow school delays no other work.

A read has three steps, and no transaction is open while it waits for the network:

1. A short transaction checks that the calendar is not deleted, that it has an address, and
   that its owner holds `view` now. A guest and a leaver do not. It writes a new `attempt`.
2. The job fetches and reads the feed.
3. One transaction locks the calendar's row, checks all of step 1 again and that `attempt` is
   still its own, takes the lock for new events, and stores the result with the job's end.

So a read that ends late, after a deletion, a new address or a newer read, stores nothing. The
lock order of `several-calendars` decision 5 holds: the job never takes the household lock.

The hourly job also deletes the address of a calendar without an owner, and taking one over
deletes it at once. A failed read is not repeated before the next hour. Only a failure of our
own database is.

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
| `UID` missing | The event is deleted, and search forgets it |
| `UID` there, but damaged or too large | The stored event stays and counts in `skipped` |
| No event at all, and Stube has some | A failure, `empty` |

For the damaged ones, `LeftOut` of `stube-ical` learns the `UID`. A feed that shrinks without
being empty counts as true: a new school year looks like that. An empty one is kept until the
feed has events again or the owner unsubscribes. No time limit decides that for them.

Everything is stored in one transaction with statements of 500 rows, as for an import. The
rule of 500 rows for each transaction would show half a feed. The limits of 5 MiB and 5,000
events keep it short. One feed is read at a time in each process, beside the two places for
imports, so an import never waits for a school.

**Repetition** is not unrolled when it is stored. The limits of `stube-ical` for one event and
the budget of each answer hold, as for an imported event.

**Private events.** An import leaves events marked private out of a shared calendar. A
subscription keeps them, since the owner chose to share all of it. The question before a share
says so, and that later events are included.

### 6. Cancelled

`occurrences` of `stube-ical` reads `STATUS` of the day or of its series. The answer gets
`cancelled`, only when true. Dropping the event would be less work, but a parent who planned
around the sports day should see that it is cancelled and not wonder. It counts for every
calendar, since phones write the same line. The watch leaves cancelled events out when it
looks for the next one.

### 7. No alarms, also on the phone

Stube rings nobody itself. A phone does, from a `VALARM` that it gets over CalDAV. In a shared
subscription a stranger's file would decide when the phone of every family member rings. So
the lines from `BEGIN:VALARM` to `END:VALARM` are taken out before the feed is compared and
stored. Then no surface and no export has one, and there is no second place to forget.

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
name and colour. The list says "Subscribed" under the name, and the state in words when it is
not current: "Last refreshed yesterday at 14:07". The owner's menu has **Refresh now**, **New
address**, rename, colour, share and **Unsubscribe**. After a subscription or a press the page
asks `GET /calendars` again for up to 30 seconds, which reads what the job stored. The share
panel offers only "can see". The form clears the address when it closes. Existing components
of `@stube/ui` and the calendar's `Naming` form are enough. German and formal German follow.

### Data, events and exports

Owned: the table `subscriptions` in the schema of Calendar. CloudEvents, activity and audit:
none new. The jobs `calendar.feeds` and `calendar.feed` are not shown to the household. On
disk nothing changes. Exports hold each event as RFC 5545 text, and `calendar.json` gets
`subscribed` and `refreshed_at`. A restored instance needs its master key to read the
addresses. Without it the reason is `sealed`, and the events are there.

A refresh changes no access, so it moves no ACL epoch. Phones notice it by the ETags and the
tag of the collection.

## Risks / Trade-offs

- [A feed's own server learns the home's public address and that Stube reads it] → That is
  what following means. The guide says it, and the user agent names no instance.
- [A program stamps every event anew on each download, in more than `DTSTAMP`] → All events
  get new revisions each hour, and phones load them again. It is bounded by 5,000 events.
  Decide about `LAST-MODIFIED` when a real feed shows it.
- [Text of a feed can carry instructions for an assistant] → The answers stay marked as
  controlled by others, as for imported events.
- [A public name of the home, on IPv4, leads back through the router] → The router's address
  belongs in `[http_outbound] deny`, as the operator guide says for sign-in.
- [Libraries log more than we do] → One test reads all log lines at the finest level.
- [A publisher makes up new UIDs for each download] → Events are replaced and not doubled.
  Their IDs and links change.

## Migration Plan

`0011_subscriptions.sql` adds one table and touches no row. The number is taken when group 4
is merged. **Rollback:** end the subscriptions or export them, restore the backup from before
the upgrade and start the previous binary, which refuses a newer schema. A binary that ignored
the table would let people edit subscribed events.

Groups 1 to 3 can be merged one by one. Groups 4 to 7 are merged together, so that no version
stores an address that nobody can end cleanly. The first release with a visible subscription
has group 8.

SDK: additive, contract 1.58. If another change takes that version first, this one takes the
next.

## Spec amendments

To be written in the pull request that builds each part, with the reason:

- `notifications-and-outbound`, group 2 here: D2 (own networks refused, `deny`, `reqwest`
  first, system root certificates, URL as text, `check`), D13 (this slice), and in its tasks
  what is left of groups 1 and 4 to 7. Its spec keeps every requirement.
- `several-calendars`, groups 4 and 7 here: feeds are no longer a non-goal, `can_change` is
  false for the owner of a subscription, and what taking one over does to the address.
- `calendar-reminders`, group 3 here: "keep what another app set" does not cover a feed.

## Open Questions

These are for the roadmap. The plan is complete with the recommended answers. Another answer
changes only the group in the last column.

| Question for the product | Recommendation, as planned | Group |
| --- | --- | --- |
| How often is a feed read? | Once an hour. A change on the morning itself still arrives, and a school's server hardly notices | 5 |
| Is a cancelled event shown or left out? | Shown, crossed out. Leaving it out looks like a mistake of Stube | 3 |
| Do past events stay when a feed only publishes the next weeks? | No. Stube shows what the feed has. Look again when a family misses them | 5 |
| Does an empty feed ever empty the calendar? | No. The owner decides by unsubscribing | 6 |
| Can other people than the owner press Refresh now? | No, since it is the owner's address. The hour is enough for them | 6 |
| What becomes of a shared subscription when its owner leaves? | It stays with its last events and is no longer read. The address was the leaver's | 5, 7 |
| May an operator allow a feed from the home network? | Not in the first version. Take 7.2 of `notifications-and-outbound` when a household names such a feed | none |
| Does Stube tell people about a moved or cancelled event? | Not yet. It needs a rule for whom and how often. Decide after the first weeks of use | none |
