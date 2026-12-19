/// Mounting a module's web bundle in a webview (mobile-apps task 24.1).
///
/// Not part of `stube_module.dart` on purpose: it needs `webview_flutter` and
/// is not a host the General app can use before the bridge services of task
/// 24.3b exist. It re-exports the sign-in half, [ModuleWebViewHandoff], because a host
/// follows one.
library;

export 'src/contract.dart' show TaskProgress, ToastKind;
export 'src/host_page.dart' show HostPageAssets, HostTheme;
export 'src/module_bridge.dart' show bridgeChannelName;
export 'src/module_progress.dart';
export 'src/module_web_view.dart';
export 'src/module_web_view_navigation.dart' show ExternalLinkOpener;
export 'src/ui_manifest_client.dart';
export 'webview_handoff.dart';
