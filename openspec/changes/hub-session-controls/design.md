## Context

The first-party app already requests core read and write scopes. Identity lists account-wide sessions and binds deletion to the caller. The generated list method returns void.

## Goals / Non-Goals

End a single other sign-in. Leave sign-out on this phone to the existing cleanup flow. Do not expose credentials or assume household manager access.

## Decisions

Use AccountSessionAuthHandler, read the current unpaged payload with StubeClient and use generated endMySession with a validated UUID. Bind the screen to the shell route and discard stale responses. Keep confirmation inline so it disappears with the route. No new storage, migrations, events or changes to the module contract.

## Risks / Trade-offs

A lost response can mean a session has already ended. Offer reload and never infer success from failure. The server may revoke linked web sessions too, so refresh after a successful deletion.

## Local device proof

Sign in to a test account in Hub and in a separate web browser. In Hub Settings open Sessions and devices and check that this phone is marked. Select the web grant by its sign-in time. Cancel, then reload Settings in the browser to check it still works. Confirm the same grant in Hub. Check the row disappears, Hub can still reload, and a fresh authenticated web request fails after the revocation cache interval (up to 30 seconds). Repeat in reverse on a test phone. Record the server build and clients without tokens or private session details. The widget tests use synthetic responses and do not establish this live result.
