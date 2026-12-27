## Decisions

Albums use the Photos link route and music uses the Music bundle's `/{kind}/{id}` route. Both read the item again and show their own denial. Hub maps only well-formed IDs for hosted modules. Any other result counts towards one notice without its title.

## Risks

Rollback is the previous Hub build. No schema, storage or contract change.
