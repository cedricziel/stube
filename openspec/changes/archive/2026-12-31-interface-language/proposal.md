# Stube in the language a person reads

## Why

Every screen, sign-in page and app of Stube is in English. A person who does not read
English well has to join a household, save recovery codes and allow photo access without
understanding what is asked. The household's owner then explains each step in person.

**Who benefits:** members of a German-speaking household, first the people who are being
invited now.

**Smallest useful outcome:** a person with a German phone opens an invitation and reads
the whole way to their first app in German (groups 1 and 2). Each later group translates
one more place.

**Proof:** on a throwaway server, a person with a German browser joins, opens Stube, and
finds the shell and Settings in German with "du". They choose "Deutsch (Sie)" and read
the same screens with "Sie", on the web and in Hub. They choose English and everything is
English again. The guides show these steps with pictures.

## What Changes

- Stube follows the language of the browser or phone. German and English come first.
- **Settings → Language** offers **Same as this device**, **English**, **Deutsch (du)** and
  **Deutsch (Sie)**. The choice belongs to the account, so it applies on every device.
- German uses the informal "du" unless a person chooses "Sie".
- Each part of Stube keeps its texts in one typed catalogue per language. A missing German
  text fails the build, not the screen.
- A module can translate its own screens and its name in the launcher through the public
  SDK, so a third-party module can do the same.
- Places that are not translated yet stay in English. Nothing becomes unusable meanwhile.

## Capabilities

### New Capabilities

- `interface-language`: which language a person sees, how they choose it, and what stays
  in English.

### Modified Capabilities

None in `openspec/specs`. `client-architecture` says that the MVP ships in English only;
its proposal now points here. See [Spec amendments](design.md#spec-amendments).

## Impact

This is a core change for a cross-cutting concern: the choice is part of the account, and
the shell, the sign-in pages, both apps and every module use it. The texts themselves stay
with the crate, package or module that shows them.

- **REST:** `GET /api/v1/me` and `GET /api/v1/me/session` return `language`, and
  `PATCH /api/v1/me` changes it. No new route.
- **MCP:** `core_whoami`, which shares its answer with `/me/session`, returns `language`. `core_set_language` changes it, with the same
  service and check as REST.
- **Web entry point:** Settings → Language. **App entry point:** the account menu in Hub
  and in Photos.
- **Standards:** BCP 47 language tags, RFC 4647 lookup, `Accept-Language` from RFC 9110.
  The German "Sie" is the private-use tag `de-x-formal`, because no registered subtag
  means it.
- **SDK:** an optional map of translated names on a navigation entry, and optional category
  names and title sentences on a notification kind (module contract 1.60), and the optional parts of
  a summary's subtitle (module contract 1.61). Additive.

## Non-goals

- Languages other than German and English. The catalogues allow them.
- What people write themselves: file names, albums, event titles, household names.
- Emails, exports, log messages, and the texts of MCP tools. They stay English. Clients
  translate the errors they know by the problem `type`. The titles of notifications are
  translated when they are read ([design D8](design.md#d8-notices)).
- A language choice on pages before sign-in. They follow the browser.
- A service or file format for outside translators. Nobody has asked for one.
- German on Apple TV and in the Linux desktop pilot. Both are English today; the
  [roadmap](../../../../docs/roadmap.md#what-comes-next) keeps them.
