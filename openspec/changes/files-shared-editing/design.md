# Decision before any integration

## Context

The [roadmap](../../../docs/roadmap.md) puts group collaboration after
household demand. A roadmap request and a synthetic example establish no
such demand. The [sharing rules](../files/specs/files-sharing/spec.md)
already put grants under core authorization. History belongs to Files.

## Goals / Non-Goals

Decide whether two people need overlapping edits on one file. Stop at
reviewable scenarios. No recruitment, household records, editor evaluation,
deployment, prototype or implementation is part of this change.

## Decisions

Hold while either prerequisite lacks evidence.

- **Recovery.** Require a passing [#1595](https://github.com/cedricziel/stube/issues/1595)
  demonstration on managed Home storage. The owner restores the previous
  contents, reverses that restore and shows that a shared editor cannot
  inspect or restore history. A proposal or a merged PR alone is insufficient.
- **Demand.** Look for aggregate evidence from a future consented trial
  that both people independently report repeatedly exchanging competing
  copies because they need to work at the same time. Record the count of
  affected households out of those asked and whether taking turns suffices.
  Exclude names, document details and contents. If ordinary sharing solves
  the problem, defer. A maintainer must review the evidence and record why
  it warrants prioritizing co-editing before a separate implementation proposal.

Neither prerequisite has been demonstrated here. Passing both permits
reconsideration only. Keep #1618 open until the synthetic acceptance run
shows all three outcomes on the same document without administrator help.

## Risks / Trade-offs

- Each distinct save can displace the only previous version. Use one
  deliberate overwrite after closing both editors. Do not promise recovery
  of arbitrary keystrokes or an entire editing session.
- A live editor can outlast a grant. Require current authority in the same
  household for each participant, including delayed writes. Revocation must
  advance the ACL epoch and force resync. It cannot recall bytes already seen.
- Keep the ordinary ODT file readable outside Stube. Discovery adds no disk
  format, schema, tables, migrations, CloudEvents or SDK changes.
