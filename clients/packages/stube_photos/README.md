# stube_photos

`stube_photos` is the Photos module for the General app (mobile-apps design D1).

Hub passes a dedicated `DiscoveryAvailability` to each `PhotosNativeModule`. The library offers Search once its bucket list loads and discovery confirms `photos/asset`. Both apps use `PhotosSearchScreen` for queries and previews. Keep query text, results and images in memory only. The standalone search suite also checks the shared sources for persistence APIs.

Use `OwnerAlbumsSection` for the album list, rename editor, contents and opened photos. Pass `addAssetIds` from the Library preview or one accepted month’s selection to show the same list as an owner-only destination picker. Reuse the name editor for New album. Keep the same creation key when the outcome is uncertain. Once the server confirms creation, retry only the photo addition. Keep removal in the viewer of an owned album, with confirmation and a fresh count on return. Check the individual photo result before confirming either change. Rename reads the current album revision and reloads on a conflict before another save. The list loads when it is first on screen and refreshes quietly when it or the app comes back. Standalone Photos builds both destinations together, so a hidden one must have its `TickerMode` off: that is what keeps Albums from requesting anything before the person opens it. Pass `onReauthenticate` where ending the session signs the account out, so that a list that loads by itself offers to sign in again instead. Scope the session check and retry deadline to the account that opened the list.

Run the workspace checks from the repository root: `make dart-check`.
