## Context

Identity already limits deletion to first-party clients and the caller's account. A household role gives no additional rights on this route.

## Goals / Non-Goals

Prevent accidental single-session deletion. Keep bulk sign-out and its choices independent.

## Decisions

Reuse Dialog with Cancel first, and the same formatted metadata as the list. Capture the selected row when opening. Close on confirmation and use the existing pending indicator and problem handling. Dismissal sends nothing. No new endpoint, SDK change, schema, events or stored data.

## Risks / Trade-offs

A session may disappear on another device while the dialog is open. Surface the server's refusal and let the member reload the list.
