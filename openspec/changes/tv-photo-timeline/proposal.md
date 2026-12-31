# All photos by month on Apple TV

## Why

The TV shows albums only. Most photos are never put into one, so a household cannot look at last month's pictures together without a phone.

## What Changes

Add **All photos** beside **Albums**. It lists the months that hold photos, newest first. Someone selects a month, opens a photo and moves through that month with the remote or a slideshow.

## Capabilities

### Modified Capabilities

- `apple-tv` adds the viewer's photo library by month.

## Impact

Apple TV client and two more reads in the generated Swift client. The Photos timeline routes and the `photos:read` scope exist already. No REST, MCP, core or module changes. Search, archived and hidden photos are out of scope.
