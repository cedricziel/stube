# Design

## Context

Texts are written directly in about 180 Svelte components, 16 sign-in templates and the
Flutter apps. The web module contract already carries `session.locale`; today it is the
browser's language and only formats dates and numbers.

## Decisions

### D1. One setting with four values

The account stores `language`: `null` (same as the device), `en`, `de` or `de-x-formal`.
"du" or "Sie" is not a second setting, because it means nothing in English and would need
its own screen, field and rules. With `null`, a German device gets "du".

`language` is a nullable text column on `core.accounts`. The server accepts only the tags
it knows, and answers `validation` with status 400 and the pointer `/language` for any
other value. The column has no `CHECK`, so a new language needs no migration.

### D2. Finding the language

1. Signed in: the account's `language`, if it is set.
2. Otherwise the browser's or phone's list of languages, with RFC 4647 lookup.
3. Otherwise English.

`de-AT` and `de-DE` find `de`. Only the explicit choice finds `de-x-formal`. A tag from a
newer server that a client does not know is shortened from the end, so it gives `de` or
the device's language and never an error.

Dates and numbers use the chosen language. If the choice is "Same as this device", they
keep the full tag of the device, so that `de-AT` and `en-GB` keep their own formats.
A chosen language keeps the device's region where it matches: English on an `en-GB` device
stays `en-GB`.

While a browser is signed in, the server's own pages use the account's choice, also a sign-in
page opened then. Without a session or a choice they use `Accept-Language`. They send
`Vary: Accept-Language` and the matching `lang` attribute.

### D3. The compiler checks the catalogue

A catalogue is code in the language of its part:

| Part | Catalogue | A missing text |
| --- | --- | --- |
| Sign-in pages (Rust) | `struct Texts` with a `const` for each language | does not compile |
| Web shell, system apps, modules | an object for each language; German `satisfies` the type of the English one | fails `tsc` |
| Flutter | an abstract class with one subclass for each language | fails `dart analyze` |

"Sie" holds only the texts that differ from "du": struct update syntax in Rust, spread in
TypeScript and a subclass of the German class in Dart. A text with a number or a name is a
function, so grammar stays in the catalogue; plurals use `Intl.PluralRules` where a plain
condition is not enough.

*Rejected:* message files with a generator (ARB and `gen-l10n`, or a web library). They
need a separate check for missing texts, one format would not cover all three parts, and
"Sie" would need a made-up country code in Flutter. They pay off with outside translators,
which is a non-goal. *Also rejected:* one catalogue on the server for every client. The
apps must work offline, and a module could not bring its own.

### D4. Web

The shell reads the account's language while it starts and passes it on as
`session.locale`. A module reads that field, as it does for dates, and picks its catalogue.
The contract does not change. German catalogues load on demand, so the first load does not
grow for others. A window whose German fails, or has not arrived after ten seconds, opens in
English and stays English. The components of `@stube/ui` have texts of their own, such as "Try again",
and every window uses them. They stay in English until a window provides them in its
language (`provideUiTexts`), so a window that is not translated yet does not mix two
languages. The sharing panel is translated before the first app that opens it, and the list
and grid with the first app that uses them. A change in Settings asks the open windows, as signing out does, and
reloads the page. The share page for guests uses the browser's language.
The choice has a **Save** button, because arrow keys select each option that they pass, and
each one would reload the page.

`@stube/eslint-plugin` gets the rule `no-literal-text`, turned on for each package once it
is translated, so new English texts cannot slip in there.

The page says which language the desktop is in (`lang`), and the element around an app says
English, so that a screen reader reads both correctly. A translated app sets `lang` on its own
elements.

### D5. Apps

`stube_ui`, `stube_photos` and each app have their own catalogue. The apps add
`GlobalMaterialLocalizations.delegates` from `material_ui` for the texts of Material
itself, with `de` as the locale for both forms.

The app keeps the last known choice with the account's other local data, so it starts in
the right language offline. After signing out it follows the device again, and so do the
notices about the sign-out, because the pages that show them do. Hub passes the
choice to the web pages it shows as `session.locale`.

iOS and Android show their own permission questions in the phone's language, whatever the
choice in Stube is. On iOS the apps bring the reasons in German and English. The German ones
address nobody, because the phone does not say whether a person chose "du" or "Sie".

### D6. Names of modules

`NavEntry` gets an optional map from language tag to name. The module list and the UI
manifest publish it, and the client picks with the lookup from D2. A module without the
map shows its one name everywhere. It is plain data and maps to a WIT record with a list
of pairs. The order of the dock stays as the server sends it.

A client picks a translated name only when its own texts are in that language. The desktop
does so together with its German catalogue, and the apps with theirs. Until then they show
the English name, so that no screen mixes the two.

The `notes-app` change also extends this type. Whoever merges second adapts.

### D7. Errors

RFC 9457 allows a translated `title`, but the server sends English: a client knows the
language of its own screen, and logs and assistants need one stable text. A translated
screen has texts for the problem types it can meet, and a general one for the others that
also shows the server's text.

### D8. Notices

A notification stores the English title that its module wrote. The list and the preferences
say it in the reader's language: the account's `language` if set, else `Accept-Language`.
Nothing new is stored, so notices written before are translated too.

A `NotificationKind` declares its `category_in` names and its `sentence`s: the English words,
with a form for one and one for any other count, and the same in other languages. The module
writes the title from the sentence. `de` serves `de-x-formal` unless the kind has its own.
German counts have a point between the thousands. A title that no sentence of its kind wrote
is shown as stored. When the English words of a kind change, the old sentence stays on the
kind after the new one. Names of albums, folders and people come from `subject` and `actor`
and stay as they are.

`core_list_notifications` answers in English, as the texts of MCP tools do. Sentences are
plain data and map to the WIT record `notification-kind`.

## One language on a page

A page or screen is in one language throughout. One that is translated only in part stays
in English and says so in `lang`.

The consent page is the one that shows words of others. A module can give the title of each
MCP tool, and the clause for when Stube asks, in other languages (`title_in` and
`may_always_confirm_in` on `ToolSpec`, by primary language tag; module contract 1.62,
additive). The words fit "du" and "Sie". Only the consent page reads them: `tools/list` stays
English, as all texts of MCP tools do. A title without the reader's language stays English and
is marked `lang="en"`; a clause without it follows a colon. Every bundled tool has German
words, and a test fails for one that does not. What the MCP host says about the tools is in the reader's
language: `ConsentRequest` carries the tag (module contract 1.58, additive). A module is
called by the name its navigation entry has in that language. The reason a protocol
request is refused comes from the protocol and stays on an English page.

The refusal that `/mcp` gives a client that cannot ask is English, but it names the choice on
the consent page in the account's language. Without a chosen language the page follows the
browser, which the refusal cannot know, so it names the choice in English and in German.

The Apple setup file that the device setup page hands out is not a page and stays English.

## Search results

A search result carries a finished English line, such as "Tue 5 Jan, 14:00 · Household". A
client must not take it apart, because names can hold the same signs. Calendar and Contacts
therefore send its parts beside it in `line`: the day, the time, the zone where the line names
one, what a person wrote, and the book or calendar. The English line is written from the same
values and stays as it is, so older apps notice nothing. A client that gets no `line`, from an
older server or another module, shows the English line.

## Guides

A German guide lives in `docs/de/` under the name of the English one, and the two link to each
other. `website/guides.mjs` lists them in a group with `lang`, which sets the page's language
and the few words around the guide; the site's header and footer stay English and say so. A
link to a guide that has no German version says that it leads to English. Pictures come from
the German run of the tests that draw the English ones, in a `de` folder beside them.

## Data

- **Schema:** `core`, table `accounts`, column `language`. No new table, no events.
- **Rollback:** an older server ignores the column. Dropping it loses only the choice.
- **Portability:** the account's data export contains `language`. Nothing else is stored.

## How the German reads

The first translated group adds a short word list to the `stube-ui` skill, such as
"Haushalt", "Einladung" and "Wiederherstellungscode", so that every place uses the same
words. It settles the wording; a correction from a reader changes the list first.

## Risks

- **Mixed languages while the work goes on.** Settings says "Some apps are still in
  English." until the last group removes the sentence.
- **German texts are longer.** Each group looks at its screens at 390 px and with large
  text.
- **Others change the same screens now.** Groups 6 to 8 wait for the open changes in the
  module they translate.

## Spec amendments

- `client-architecture/proposal.md`: the line on translations points to this change.
- `core-foundation`, object resolution: a summary can carry the parts of its subtitle.
- `search-and-activity`, search: a result carries them too.
