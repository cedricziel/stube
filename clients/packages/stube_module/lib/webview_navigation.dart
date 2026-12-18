/// Navigation confinement for a module's webview (mobile-apps task 24.3).
///
/// Not part of `stube_module.dart` on purpose, like `webview_handoff.dart`:
/// it confines a `WebViewController` but is not yet a module host.
library;

export 'src/module_navigation_policy.dart';
export 'src/module_web_view_navigation.dart';
