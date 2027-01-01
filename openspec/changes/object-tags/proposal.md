# The same tags on everything

## Why

A person's things on one subject lie in several apps: the contract in Files, a photo of the
meter in Photos, the landlord in Contacts. Folders and albums join things inside one app, and
nothing joins them across apps ([#3727](https://github.com/cedricziel/stube/issues/3727), part
of [#1823](https://github.com/cedricziel/stube/issues/1823)). Notes lists the `#tags` written
in the text of a notebook, and they reach no other app.

**Who benefits:** each member of a household who keeps more than one kind of thing in Stube.

**Smallest useful outcome:** a member makes the tag "Flat", puts it on a file and a folder on
the web, and finds both under that tag on the web and through an assistant (groups 1 to 6).
Each later group adds one place where the same tag works.

**Proof:** with synthetic data, a member puts one tag on a file, a photo and a contact and
finds all three on the web, in Hub and through MCP. The owner of the household learns neither
the tag's name nor what has it. Another member sees a household tag and only the items that
they can open. After access to an item ends, the item is gone from the tag for that person.

## What Changes

- A person has private tags, on all their devices. A member can also make tags for the
  household. Each tag has a name and one of seven colours, or none.
- A tag goes on any object that Stube can show by its ID, whichever module owns it. Everyone
  puts their private tags on what they can open. Members do the same with household tags, and
  guests do not.
- One list shows everything that has a tag and that the caller can open.
- A file and the photo or track made from it have the same tags.
- Tags stay on an item when it moves, lies in the trash and comes back.
- Search takes tags as a filter.
- A tag also lists the notes that hold its name as `#word`. The text of a note never changes.
- The data exports hold tags in `core/tags.json`.

## Capabilities

### New Capabilities

- `object-tags`: private and household tags, putting them on objects, finding objects by tag,
  and what happens to tags when an object, a person or a module goes.

### Modified Capabilities

None. The search filter is part of the new capability. `notes-app` keeps its list of `#tags`
for each notebook as it is.

## Impact

This is a core change, because modules never call each other and tags join what several of
them own. Files, Photos and Contacts need it first. It is the same kind of concern as sharing
and search, which the core owns too.

| REST | MCP tool |
| --- | --- |
| `GET /api/v1/tags` | `core_list_tags` |
| `POST /api/v1/tags` | `core_create_tag` |
| `PATCH /api/v1/tags/{id}` | `core_update_tag` |
| `DELETE /api/v1/tags/{id}` | `core_delete_tag` |
| `GET /api/v1/tags/{id}/objects` | `core_list_tagged` |
| `GET /api/v1/tag-assignments` | `core_read_tags` |
| `POST /api/v1/tag-assignments` | `core_tag_objects` |
| `GET /api/v1/search` (`tag`) | `core_search` (`tags`) |

**Entry points:** on the web, **Tags…** in the menu and details of an item, and the page
**Tags**. In Hub, the same menus in the pages that it hosts, and a page **Tags** of its own.
Missing paths stay listed in #3727.

**SDK:** additive, one minor version of the module contract for each group that changes it.
Design D4, D5 and D8 name the additions and their WIT form.

**Standards:** RFC 9457 (problems), RFC 9562 (UUIDv7). No standard covers tags on objects of
different kinds. XMP `dc:subject`, and `CATEGORIES` in RFC 5545 and RFC 6350, put words inside
one kind of file, where everyone who gets the file reads them. They do not fit private tags.

## Non-goals

- Writing tags into files, photos, contacts or events, and reading the words they hold.
- Matching tags in Finder and the Files app. Apple describes `tagData` as "an abstract data
  blob" and documents no names or colours in it. A test on real devices comes after this
  change, and its result decides about a change of its own. Until then the guide says that
  such tags stay on the device.
- Tags that decide who can see an item.
- Tags below other tags, rules that tag automatically, and tags for chosen people.
- Turning a private tag into a household tag. That would publish what has it.
- Live updates. Another device shows a change when it reads again.
- Tags for the guests of a link.
