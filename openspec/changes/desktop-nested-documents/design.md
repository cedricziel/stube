## Decisions

Retain the flat journal and add relative folder paths, authorized folder IDs and immutable pending creates in the same private JSON file. Walk only managed children. Recheck known names and IDs before creating anything. Missing known items pause discovery so a rename cannot become an unintended publication. Reject symlink components, nonregular files, ambiguous names and documents over 16 MiB. Keep previous files and comparison drafts outside the pairing.

Use create-only requests and persist each key and the request inputs before sending. Relist on collision, compare hashes and use the same explicit conflict review as edits. Concurrent creation of the same directory can adopt a freshly authorized managed directory at that path. Never replace a different draft by name. Opt-in is explicit because a previously excluded document could be private.

## Scope and rollback

No schema, tables, migrations, CloudEvents, SDK or WIT changes. Disconnect to stop the pairing and keep ordinary files on both sides. No automatic migration to recursive publication.
