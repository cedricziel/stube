## Why

A person reading a shopping list or a folder in Hub on an iPhone has to find it again when they sit down at their Mac. Apple's Handoff offers the open page on their other devices, but Hub neither offers a page nor accepts one.

## What Changes

- Hub on iPhone, iPad and Mac offers the module page that is open through Handoff and opens a page offered by another of the person's devices.
- A `dev.stube.general:` link opens any page an enabled app declares, not only Files folders, files, Photos albums, photos and Music tracks. Handoff uses the same path.
- Photos, Tasks and Tables, which run natively in Hub, tell it which page they show.

This is client work in the General app. It adds no REST endpoint, MCP tool or resource, table, event or server behavior. It reads the enabled-apps list Hub already has. The web address of a page stays the one contract between clients.

## User outcome

A member opens a list in Hub on an iPhone, chooses the Hub icon in the Mac's Dock and lands on that list. The proof is the host tests below, native tests on a Mac, and one run between two real devices on one Apple Account.

## Standards

Apple's `NSUserActivity` is the only interface to Handoff, so no open standard fits. The payload is the page's ordinary `https` address, so a device without Hub opens it in its browser.

## Non-goals

- The Photos app and the Apple Watch app. Apple TV has no Handoff.
- Moving unsaved text, playback or a scroll position.
- Tapped `https` links, which keep today's rules, and the "Open a link" screen.
- Adding a server or switching household for an offered page.
- Spotlight or Siri suggestions.

## Capabilities

### New Capabilities

- `hub-handoff`: continue the open Hub page on another Apple device.

### Modified Capabilities

None archived. The private-use link requirement of the open change `mobile-apps` is amended in place with group 1.

## Impact

`clients/apps/general` only: the module shell, the native module context and the iOS and macOS runners. `stube_core` keeps the routes of a further app, such as Notes, that its module declares.
