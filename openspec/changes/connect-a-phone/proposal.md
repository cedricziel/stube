## Why

A household member who opens Calendar or Contacts finds no address for their phone and no sign that a phone can use the app at all. The address and username appear only in Settings, and only after they created an app password there (#2230). The Contacts address shown there also lacks the trailing slash its server route needs.

## What Changes

- **Connect a phone** in Calendar and Contacts opens one shared page with the server address, the username, steps for iPhone and Android, and the phones already connected.
- The page creates an app password for that one app and shows it once. It revokes one on request.
- On the web the page is a view of Settings, opened by a deep link. In Hub it is a native page behind the same button.
- The address for a contacts app ends in a slash, as the calendar one does.

The smallest outcome is a member who starts in Calendar or Contacts and has every value their phone asks for without searching Settings. The proof is the web and Hub tests below. A trial on real phones stays open in the two guides.

## Capabilities

### New Capabilities

- `phone-connection`: connect, review and disconnect the phones that use a household app.

### Modified Capabilities

None. The app password rules in `identity` stay as they are.

## Impact

The flow belongs to the core clients (web Settings and Hub), because Calendar and Contacts both need it and a module must not handle account credentials. It adds no REST route, MCP tool, migration or event. It uses the existing `GET` and `POST /api/v1/me/app-passwords`, `DELETE /api/v1/me/app-passwords/{id}`, `GET /api/v1/me` and `GET /.well-known/stube`. App passwords have no MCP tool today, since a secret must not pass through a model, and this change keeps it so.

Phones connect with CalDAV (RFC 4791) and CardDAV (RFC 6352) over HTTP Basic, as before.

Non-goals: configuration profiles, QR codes, push, an address book or calendar app for Android, other protocols, and the redesigns of Calendar (#2229) and Contacts (#2231).
