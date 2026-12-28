## Why

**Connect a phone** shows an address, a username and an app password. A household member still types all three into the device, once for Calendar and once for Contacts. The app password is 53 characters long, so many people stop there (#2353).

## What Changes

- **Set up this device** at the top of the connect page, on the web and in Hub, adds Calendar and Contacts to an iPhone, iPad or Mac together. The person types only a name for the device.
- Behind it is a link that works once and for 10 minutes. It carries a random token and no password. A small page redeems it with a tap and answers with an Apple configuration profile.
- From a computer, the same link appears as a QR code for the phone.
- On Android, the page opens DAVx5 with the values filled in.
- The manual values and steps stay below the button.

The smallest outcome is group 3: a member on an iPhone, iPad or Mac opens the connect page on the web, names the device, installs the file and sees the household's calendar and contacts. The proof here is a test that reads the generated file and signs in to the real CalDAV and CardDAV routes with exactly its values. Only a real iPhone and a real Mac can prove the install itself. That trial is open, and the guides say so.

## Capabilities

### New Capabilities

- `device-setup`: set up a device's own calendar and contacts apps with one link instead of typing.

### Modified Capabilities

None in `openspec/specs`. `phone-connection` (change `connect-a-phone`) keeps its requirements. The new button is added above its content.

## Impact

This belongs to the core. It creates an account credential, and the Calendar and Contacts modules both need it. A module must not handle credentials.

- REST: `POST /api/v1/me/device-setups` creates the link. No other route in `/api/v1` changes.
- Pages: `GET /device-setup` and `POST /device-setup`, beside the sign-in pages.
- MCP: none. The answer is a secret that opens household data, and it must not pass through a model. This is the reasoning that already applies to app passwords.
- Web and app entry points: the connect page in web Settings and Hub's `ConnectPhonePage`.
- Data: one table and one column in `core`.
- Standards: CalDAV (RFC 4791), CardDAV (RFC 6352), service discovery (RFC 6764) and HTTP Basic, as before. The setup file follows Apple's published configuration profile format, because no open standard covers it.

Non-goals: signed or encrypted profiles, device management, Files and Photos (they have their own apps), Music, an own Android app, removing a setup from a device remotely, and an MCP tool.
