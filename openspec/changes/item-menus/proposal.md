# A menu for every item, in every app

## Why

Everyone who works with an item in a list, a grid or a calendar has to look for its
actions in a toolbar or in the details. Only Photos on the web opens a menu for an item
([#2476](https://github.com/cedricziel/stube/issues/2476), part of
[#1823](https://github.com/cedricziel/stube/issues/1823)).

**Who benefits:** every member, with a mouse, a keyboard, a finger or a screen reader.

**Smallest useful outcome:** a member asks for the menu of a photo, or of a selection of
photos, and does there what the bar offers (group 1). Each later group adds the items of
other apps.

**Proof:** with synthetic data, mouse, keyboard and touch open the same actions in a real
browser, and a person who may only look is offered no action that changes something.

## What Changes

- A right click, press and hold, the menu key or Shift+F10 on an item opens its actions.
- In a selection the menu acts on the whole selection.
- The menu and the toolbar draw one list of actions, so they do not differ.
- Items: photo, video and album; file, folder, shared folder, version, item in the trash and
  note; event, empty time and calendar; person and address book; task and list; track,
  album and artist.
- The Photos app gets the same menu.
- In Photos on the web the menu now also offers **Select** and **Archive**, and works
  while photos are selected.

## Capabilities

### New Capabilities

- `item-menus`: how a person asks for the actions of an item and what is offered.

### Modified Capabilities

None archived. The open change `photos-web-grid` is amended: its menu was closed to
selections.

## REST and MCP

None are added or changed. Each action uses the route it already has, and the server
checks each one as before.

## Standard

The menu pattern of the WAI-ARIA Authoring Practices, and the `contextmenu` event of UI
Events.

## Impact

The code belongs to the clients, not the core: `@stube/ui`, the web screens of Photos,
Contacts, Tasks, Music, Files and Calendar (the same screens run in Hub, except Tasks, which
Hub draws itself), `stube_ui`, the Photos app and Hub. No migration.

## Non-goals

- The menu of the desktop background and of app icons: `desktop-shell` has it.
- New actions. An action that no screen has today is not added to a menu.
- Menus inside menus, and menus a person can change.
- Guests on a share link: they keep the page they have.
