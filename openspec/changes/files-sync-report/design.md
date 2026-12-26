## Context

Files already knows who owns a managed Home folder. General hosts the Files bundle inside the app. A sync pass is local evidence that a desktop can submit with its existing Files write grant.

## Goals / Non-Goals

Show the latest observation across clients. Do not infer the number of devices, current connectivity, or a verified backup from a report.

## Decisions

1. Store one state and server receipt timestamp per household, folder and owner in m_files.sync_reports under forced RLS. Check live membership, live Home ancestry, ownership and view on each request. Require a user and edit access for submission. Recheck before replay. No MCP mutation because agents have no first-hand observations. No changes to the SDK contract.
2. Keep only the newest received state. Mark it stale after two minutes (four normal check intervals). Show the receipt time even for fresh reports. Never queue offline reports. Disallow free text. Emit and consume no CloudEvents. No new local files or portable content.
3. Migration creates the table with cascading removal on folder deletion. To roll back, stop writes, drop the table and restore the previous binary. A missing report means unknown.

## Risks / Trade-offs

A signed-in client could misreport its state. Label it as reported and never use it for authorization or transfer decisions. Multiple laptops may report the same folder. The latest report cannot speak for the others.
