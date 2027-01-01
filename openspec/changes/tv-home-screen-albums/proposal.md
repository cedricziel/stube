# Albums on the Apple TV home screen

## Why

To look at a photo album on the TV, a person opens Stube, waits for it and finds the album. Apple TV can show an app's content above the top row of apps, but Stube shows only its picture there.

## What Changes

A person can turn on **Show albums on the home screen** in Account. When Stube is in the top row and selected, the home screen shows up to eight albums. Choosing one opens it in Stube. It is off until somebody turns it on, and signing out turns it off.

## Capabilities

### Modified Capabilities

- `apple-tv` adds albums to the home screen.

## Impact

Apple TV client: an app extension, an app group and a link scheme. The release build needs a second App Store profile. No server, REST, MCP or module change.
