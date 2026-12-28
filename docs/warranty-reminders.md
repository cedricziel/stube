# When does the dishwasher warranty end?

[P2 discovery · #1616](https://github.com/cedricziel/stube/issues/1616) · [Household paperwork](roadmap.md#p1--find-household-paperwork-and-take-action-on-it-1613)

A household member has the warranty somewhere in their scans. They want to
check the expiry date against the paperwork and decide whether to set a
private reminder. Finding the answer should be enough to finish the task.

## What would justify building this?

Keep this on hold until all three conditions are met.

- [#1614](https://github.com/cedricziel/stube/issues/1614) demonstrates local
  text recognition, correction and lookup by printed phrase, opening and
  exporting the unchanged original, and exclusion of private results. Check
  that an actual warranty clause can be located in the original. A purchase
  date on a receipt alone cannot establish expiry.
- A member can already save a private, one-time reminder and receive it at
  the chosen time. Reuse that destination once available.
- Households repeatedly report missing deadlines or having to copy dates
  after finding paperwork. Ask whether opening the document and setting a
  reminder manually already solves the problem. Record only aggregate
  outcomes, without names, queries or document contents. If manual use
  suffices, stop there.

Only then scope an OpenSpec change. This proposal adds no assistant, document
index, scheduler, REST endpoints or MCP tools.

## How a member could check the answer

Use a synthetic two-page warranty with “Coverage ends 30 June 2028” on
page 2 and a different purchase date on page 1.

1. Ask “When does the dishwasher warranty end?” Open the cited original
   directly from the answer and compare the quoted line on page 2. If the
   wording is missing, illegible or conflicting, show the available evidence
   and leave the date for the member to decide. Never guess a deadline.
2. Optionally review “Check dishwasher warranty” for 23 June 2028 at 09:00
   in the member’s time zone, visible only to them. Change the time or
   decline. Declining or leaving creates no reminder and schedules no alert.
3. Approve the exact details shown. Check that one reminder appears, even
   after a retry, and that it alerts once at the approved time. The scan
   stays unchanged. Text inside a document can never authorize a save.
4. With the assistant disabled, search by printed phrase or browse to the
   original, read the date and enter the same reminder manually. Repeat
   both decline and save without invoking an assistant.

## What must stay private

Follow the [search visibility rules](../openspec/changes/search-and-activity/proposal.md).
Try the same question and manual lookup as a member without access and
from another household. Neither should learn that the document exists,
see its contents or dates, or receive the reminder. Revoke access after
preview and before approval. Reopening must fail and the pending proposal
must no longer save. If the source changes, require a fresh review.

Keep #1616 open until a member can demonstrate these outcomes. The example
above describes a future check, not observed household demand.
