## Why

Households planning a trip have to split packing and weekly errands across Shopping and Chores. People should choose the list and decide how each task repeats.

## What Changes

The Tasks web module opens a named list alongside household list navigation. Members can create and rename lists, add a quick task or assign a weekly task, then see confirmed changes on another device. Existing links keep their original destinations.

## Capabilities

### New Capabilities

- `tasks-list-workspace` covers the list-first web workflow.

## Impact

This client consumes the shared Tasks REST list, shopping and chore operations. It adds no REST or MCP operations. [#1830](https://github.com/cedricziel/stube/issues/1830) tracks the matching API, MCP and Hub Tasks paths. Use HTML forms and WAI-ARIA navigation. Private lists, deletion, offline writes and a shell redesign are outside this change.
