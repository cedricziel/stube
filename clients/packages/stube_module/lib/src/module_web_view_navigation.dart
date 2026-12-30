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
/// A host that has loaded its own page passes [ownPage] and [onPageFinished]
/// ([ModuleWebViewHost] does): the requests [ownPage] accepts load, and every
/// other request the policy allows is cancelled too, since a same-origin page
/// would replace the module the host page mounted. [onLoadFailed] hears a
/// failed main-frame load.
///
/// This installs no JavaScript channel and runs no script.
final class ModuleWebViewNavigation {
  /// Confines [controller] to the server at [origin].
  ModuleWebViewNavigation({
    required Uri origin,
    required this._controller,
    required ExternalLinkOpener openExternal,
    required this._onUnauthenticated,
    this.ownPage,
    this.onPageFinished,
    this.onLoadFailed,
  }) : _policy = ModuleNavigationPolicy(origin: origin),
       _open = openExternal;

  /// Whether [request] is the host's own page load; null for a webview that
  /// follows every page of the server.
  final bool Function(NavigationRequest request)? ownPage;

  /// A page finished loading.
  final void Function(String url)? onPageFinished;

  /// The main frame failed to load.
  final void Function()? onLoadFailed;

  static const _blank = 'about:blank';

  final ModuleNavigationPolicy _policy;
  final WebViewController _controller;
  final ExternalLinkOpener _open;
  final Future<void> Function() _onUnauthenticated;

  bool _disposed = false;
  bool _blanked = false;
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
        onPageFinished: (url) {
          if (generation != _generation) return;
          if (!_disposed) {
            onPageFinished?.call(url);
          } else if (url == _blank) {
            _blanked = true;
          }
        },
        onWebResourceError: (error) {
          if (generation == _generation &&
              !_disposed &&
              (error.isForMainFrame ?? true)) {
            onLoadFailed?.call();
          }
        },
      ),
    );
  }

  /// Stops reacting: every later navigation is cancelled and nothing is
  /// reported. Call it when the web session ends.
  ///
  /// The one exception is the blank page the owner loads next, until it has
  /// loaded: iPhone and Mac ask here for that load too, and refusing it would
  /// leave the old page running.
  void dispose() => _disposed = true;

  NavigationDecision _onNavigationRequest(NavigationRequest request) {
    if (_disposed) {
      return !_blanked && request.isMainFrame && request.url == _blank
          ? NavigationDecision.navigate
          : NavigationDecision.prevent;
    }
    if (ownPage?.call(request) ?? false) return NavigationDecision.navigate;
    final verdict = _policy.decide(
      request.url,
      isMainFrame: request.isMainFrame,
    );
    switch (verdict) {
      case ModuleNavigationVerdict.allow:
        // `about:blank` is the only page besides its own that a host with a
        // page of its own follows.
        return ownPage == null || request.url == _blank
            ? NavigationDecision.navigate
            : NavigationDecision.prevent;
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
