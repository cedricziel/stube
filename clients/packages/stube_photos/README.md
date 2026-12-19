# stube_photos

`stube_photos` is the Photos module for the General app (mobile-apps design D1).

Hub passes a dedicated `DiscoveryAvailability` to each `PhotosNativeModule`. The library offers Search once its bucket list loads and discovery confirms `photos/asset`. Both apps use `PhotosSearchScreen` for queries and previews. Keep query text, results and images in memory only. The standalone search suite also checks the shared sources for persistence APIs.

Run the workspace checks from the repository root: `make dart-check`.
