## Decisions

Use the website's YAML parser and Markdown renderer. Separate protocol implementation from per-operation client evidence. Render complete tables at build time and add local filtering after load. Use the existing guide layout for the roadmap. The website CI already builds changes to docs and website.

## Risks and rollback

Reject stale Markdown and unsupported evidence at build time. Use only public synthetic results. Revert the website and docs together to roll back. No stored household data, schema, events or SDK changes.
