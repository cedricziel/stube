import 'dart:async';

import 'package:webview_flutter/webview_flutter.dart';

import 'module_navigation_policy.dart';

/// Opens [uri] in the platform's browser (not a webview of this app).
typedef ExternalLinkOpener = Future<void> Function(Uri uri);

/// Confines a module's [WebViewController] to the server (mobile-apps design
/// D9.5, task 24.3), once the handoff has signed it in.
///
/// [install] replaces the controller's navigation delegate, so call it after
/// `ModuleWebViewHandoff` reports `ready` and again after every later
/// `start()`, which takes the delegate back. Each request goes through a
/// [ModuleNavigationPolicy]: allowed ones load, the others are cancelled and,
/// for the main frame, other origins and the server's sign-in and account
/// pages are handed to [openExternal] with the bare URL. No code, header or
/// token travels with it. A failing opener changes nothing: the navigation is
/// cancelled either way.
///
/// The webview sees HTTP statuses only where the platform delegate reports
/// them (Android). A 401 from the server's own origin means the linked web
/// session ended, and calls [onUnauthenticated] once per [install]; wire it to
/// `ModuleWebViewHandoff.reportUnauthenticated`. A status from another origin
/// is ignored, since it says nothing about this session.
///
/// This installs no JavaScript channel and runs no script.
final class ModuleWebViewNavigation {
  /// Confines [controller] to the server at [origin].
  ModuleWebViewNavigation({
    required Uri origin,
    required this._controller,
    required ExternalLinkOpener openExternal,
    required this._onUnauthenticated,
  }) : _policy = ModuleNavigationPolicy(origin: origin),
       _open = openExternal;

  final ModuleNavigationPolicy _policy;
  final WebViewController _controller;
  final ExternalLinkOpener _open;
  final Future<void> Function() _onUnauthenticated;

  bool _disposed = false;
  bool _reported = false;
  int _generation = 0;

  /// Takes over the controller's navigation. Safe to call again.
  Future<void> install() async {
    if (_disposed) return;
    final generation = ++_generation;
    _reported = false;
    await _controller.setNavigationDelegate(
      NavigationDelegate(
        onNavigationRequest: (request) => generation == _generation
            ? _onNavigationRequest(request)
            : NavigationDecision.prevent,
        onHttpError: (error) {
          if (generation == _generation) _onHttpError(error);
        },
      ),
    );
  }

  /// Stops reacting: every later navigation is cancelled and nothing is
  /// reported. Call it when the web session ends.
  void dispose() => _disposed = true;

  NavigationDecision _onNavigationRequest(NavigationRequest request) {
    if (_disposed) return NavigationDecision.prevent;
    final verdict = _policy.decide(
      request.url,
      isMainFrame: request.isMainFrame,
    );
    switch (verdict) {
      case ModuleNavigationVerdict.allow:
        return NavigationDecision.navigate;
      case ModuleNavigationVerdict.openInBrowser:
        unawaited(_launch(Uri.parse(request.url)));
        return NavigationDecision.prevent;
      case ModuleNavigationVerdict.refuse:
        return NavigationDecision.prevent;
    }
  }

  void _onHttpError(HttpResponseError error) {
    if (_disposed || _reported) return;
    final response = error.response;
    final uri = response?.uri ?? error.request?.uri;
    if (response == null || response.statusCode != 401) return;
    if (uri == null || !_policy.isSameOrigin(uri)) return;
    _reported = true;
    unawaited(_report());
  }

  Future<void> _launch(Uri uri) async {
    try {
      await _open(uri);
    } on Object {
      // The person stays on the module; there is no one to tell.
    }
  }

  Future<void> _report() async {
    try {
      await _onUnauthenticated();
    } on Object {
      // The host's sign-in path owns its failures.
    }
  }
}
