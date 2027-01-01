# Design

## D1. One helper on the web

`itemMenu` in `@stube/ui` is a Svelte attachment on the element that holds the items. It knows
the right click, the long press and the keys, finds the item, and calls `ask(item, at)`.
The screen answers with `Menu` and its `at`. It came out of Photos, which uses it from
there. Contacts is the second user.

It gives the focus to the item before it asks, so `Menu` can give it back. In a listbox the
focus stays on the list, and the active descendant is the item.

## D2. One list of actions

Each kind of item has one function that lists what can be done with it. The toolbar and
the menu both draw that list. An action this person may not do is left out of the menu. An
action that takes something away is last, after a line, in the danger colour.

The menu is never the only way to an action.

## D3. Selection

An item inside a selection stands for the whole selection, and the menu says so in its
name ("Actions for 3 photos"). On any other item the menu acts on that item, and the
selection stays as it is.

## D4. Press and hold

| Where | Press and hold |
| --- | --- |
| Files on the web | selects, as today; the selection offers the same actions |
| Photos app, a photo | selects, as today; the selection offers the same actions |
| Photos app, an album | opens the menu; albums cannot be selected |
| Photos on the web | opens the menu, as today; the menu has **Select** |
| All other apps | opens the menu |

People who use Files and the Photos app have learned to select this way, and choosing many
items is what they do there most. Photos on the web shipped with the menu on press and hold
(`photos-web-grid`). Its **Select** button scrolls away in an album, so the menu offers
**Select**, and a finger can start a selection from any photo.

## D5. What the system keeps

A text field, a link inside an item and selected text keep the menu of the system. Whether
text is selected is read before the press, because a right click on a Mac selects the word
under it.

An item that is itself one control, such as an album tile, has the menu of the item.

## D6. The Photos app

`stube_ui` gets one menu for its screens. A right click and the menu key open it. Press and
hold keeps selecting. Screen readers get each action as a named action of the item.

## Data

No table, no event, nothing on disk. Portability does not change. The addition to
`@stube/ui` is additive and leaves the web contract's version alone.
