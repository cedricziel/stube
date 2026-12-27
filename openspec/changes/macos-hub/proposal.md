# Proposal

## Why

People using a Mac cannot install Stube Hub today. Stube Hub already provides shared server discovery, OIDC sign-in, session restore, household navigation and module surfaces on iOS and Android, but `clients/apps/general` has no macOS runner and its account-storage gate rejects macOS. This makes the existing identity experience unavailable on a Mac.

## What Changes

- Add macOS as a supported target of the existing General app, keeping one Stube Hub app and the shared identity, sign-in and module navigation flow.
- Keep the app's account records out of macOS backups before opening account storage, with the same fail-closed behavior used on iOS.
- Build and launch the macOS Hub without changing other platform behavior.

This is a Flutter client platform change. It adds no REST endpoints, MCP tools or resources and no server behavior. Existing REST/MCP identity operations are unchanged. The in-app entry point remains Stube Hub's shared sign-in screen and signed-in module shell; there is no separate desktop app.

## Tracking

- #1869 tracks Stube Hub identity on Mac.
- #1824 tracks desktop Files pairing and sync. Mac sync is a separate follow-up after the portable reconciliation boundary is agreed; Linux stack #1845–1852 remains untouched.

## User outcome

A household member with a Mac can launch Stube Hub, add their server, sign in through the existing server-owned OIDC pages, restore the session after relaunch and use the same enabled modules. The observable proof is a macOS build and launch with a visible Hub sign-in screen, plus tests proving account records are created only after the native backup exclusion is confirmed.

## Standards

Authentication continues to use OIDC with PKCE and the existing system browser callback. macOS account-folder exclusion uses Apple's `URLResourceValues.isExcludedFromBackup` property. No new protocol or compatibility layer is introduced.

## Non-goals

- Folder pairing and synchronization, tray behavior, login-item registration, Finder integration, or background sync. Mac pairing remains a follow-up to #1824 after the Hub platform foundation is usable and the portable reconciliation boundary is agreed.
- Changes to the Linux desktop app or Linux sync branches #1845–1852.
- New brand artwork; the Mac icon catalog uses the approved Stube house mark through the shared brand exporter.
- New account, module, server, or MCP capabilities.

## Internal distribution

A member installing the iOS build on a Mac cannot use the Mac folder picker and offline copy. Let a maintainer deliver the existing macOS target through internal TestFlight for the same Hub app. Verify the signed package targets macOS before upload. This does not publish to the App Store or change the iOS builds.
