# stube_module

`stube_module` hosts module UIs in the General app (mobile-apps design D1, D9).
This package holds the contract a module's Flutter package writes against; the
webview host and bridge for modules that ship a web bundle join it later
(mobile-apps group 24).

## Writing a native module

Implement `NativeModule` and list it in the app's static `nativeModules`:

```dart
class PhotosNativeModule implements NativeModule {
  @override
  String get id => 'photos';

  // The web contract range the module was written for.
  @override
  String get contract => '^1';

  @override
  Widget build(BuildContext context, NativeModuleContext ctx) => ...;
}
```

`NativeModuleContext` is the Dart twin of the web `ModuleContext`: every member
of the web contract is there, `signal` is `disposed` and `onRouteChange` is
`routeChanges`. A test fails when `web/packages/sdk/src/contract.ts` gains a
member the Dart interface lacks. One module is visible at a time, so
`dnd.pointerDrag` is false and `dnd.offer` opens the app's "Send to…" sheet.

## How the app picks a host

`ModuleHostRegistry(nativeModules).select(manifest)` answers one `ModuleHost`
per enabled module of the UI manifest, in manifest order:

| host            | when                                                                            |
| --------------- | ------------------------------------------------------------------------------- |
| `ForbiddenHost` | the session lacks `<module>:read` (`authorized: false`), whatever UI exists     |
| `NativeHost`    | a compiled-in module's `contract` caret range admits the server's contract      |
| `WebHost`       | the module has a web bundle                                                     |
| `BrowserHost`   | neither: the app lists the module as "Open in browser"                          |

`UiManifest.fromJson` reads the few fields of `GET /api/v1/ui/manifest` that
selection needs.

## Opening objects and mapping routes

`ObjectOpener.open(ref, {mime})` resolves the object (`resolveObjects` calls
`POST /api/v1/objects/resolve`), picks the module that shows it (the best
`open_with` match for a `files/file` object or an explicit `mime`, else the owner
of the deep link) and calls `onOpen(ObjectTarget)`. It throws `ObjectNotFound`
for an object the household cannot see, and `NoModuleForObject` when only the
browser could show it; nothing opens then.

`appRoute('photos', '/asset/x')` is `/app/photos/asset/x`, and `modulePath` maps
it back. `appRoute` refuses paths with empty or dot segments.

Run the workspace checks from the repository root: `make dart-check`.
