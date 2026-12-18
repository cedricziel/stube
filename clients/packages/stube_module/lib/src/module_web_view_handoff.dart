import 'dart:async';

import 'package:flutter/foundation.dart';
import 'package:stube_core/stube_core.dart';
import 'package:webview_flutter/webview_flutter.dart';

/// The webview's own cookie store, which holds the web session cookie.
abstract interface class WebviewCookieStore {
  /// Removes every cookie the webview holds.
  Future<void> clear();
}

/// The platform's cookie store, shared by every webview of the app.
///
/// General signs in one account at a time, so clearing it on sign-out or
/// switch touches no other account's session.
final class PlatformWebviewCookieStore implements WebviewCookieStore {
  /// Creates a handle on the platform's store.
  const PlatformWebviewCookieStore();

  @override
  Future<void> clear() => WebViewCookieManager().clearCookies();
}

/// Where a [ModuleWebViewHandoff] stands.
enum ModuleWebViewHandoffState {
  /// Nothing started.
  idle,

  /// Obtaining a code and loading the handoff.
  establishing,

  /// The webview holds a web session; the host may load the module.
  ready,

  /// The account has to sign in again; the webview holds no session.
  signInRequired,

  /// The server refuses this account a webview session.
  forbidden,

  /// No session after the bounded attempts, or the handoff left the server.
  unavailable,

  /// The owner ended the session: cookies are cleared, the page is blank.
  ended,
}

/// Signs a [WebViewController] in through the server's handoff (mobile-apps
/// design D9, client-architecture D28), without a token ever reaching
/// JavaScript.
///
/// Each attempt asks [codes] for a fresh single-use code and loads exactly
/// `<origin>/bff/handoff?return_to=/bff/handoff/done` with the code in the
/// `Stube-Handoff-Code` request header, in a fresh request: never in the URL,
/// never to another origin, never logged. The server answers with the web
/// session cookie, which only the webview's cookie store holds, and a redirect
/// to a static page that marks success. A failed attempt (the code expired or
/// was spent, a network error, no answer in time) is retried with a new code, at
/// most [maxAttempts] times.
///
/// While establishing, the delegate refuses every navigation but the handoff
/// and its done page. After [ModuleWebViewHandoffState.ready] it refuses all
/// navigation until the host installs its own delegate, which then owns
/// confinement (mobile-apps task 24.3) and calls [reportUnauthenticated].
///
/// The controller gets no JavaScript channel and runs no script here.
final class ModuleWebViewHandoff extends ChangeNotifier {
  /// Creates the handoff of [controller] to the server at [origin].
  ModuleWebViewHandoff({
    required Uri origin,
    required this._codes,
    required this._controller,
    required this._cookies,
    this.maxAttempts = 3,
    this.attemptTimeout = const Duration(seconds: 20),
  }) : _origin = origin {
    _handoffUri = Uri(
      scheme: origin.scheme,
      host: origin.host,
      port: origin.hasPort ? origin.port : null,
      path: _handoffPath,
      queryParameters: {'return_to': _donePath},
    );
  }

  static const _handoffPath = '/bff/handoff';
  static const _donePath = '/bff/handoff/done';
  static const _blank = 'about:blank';

  /// What replaces the webview's content when the session ends.
  static const blankPage = '<!doctype html><title></title>';

  /// The most codes one [start] spends.
  final int maxAttempts;

  /// How long one attempt may wait for the done page.
  final Duration attemptTimeout;

  final Uri _origin;
  final HandoffCodeSource _codes;
  final WebViewController _controller;
  final WebviewCookieStore _cookies;
  late final Uri _handoffUri;

  ModuleWebViewHandoffState _state = ModuleWebViewHandoffState.idle;
  int _run = 0;
  Completer<bool>? _pending;
  bool _redirected = false;
  bool _disposed = false;

  /// Where the handoff stands.
  ModuleWebViewHandoffState get state => _state;

  /// Begins, or begins again after a failure or a sign-in. A running start is
  /// superseded: its late replies and page events are dropped.
  Future<void> start() async {
    if (_disposed) return;
    final run = ++_run;
    _settle(false);
    _redirected = false;
    _set(ModuleWebViewHandoffState.establishing);
    for (var attempt = 0; attempt < maxAttempts; attempt++) {
      // The host may have taken over navigation since our last sign-in.
      // Each attempt also needs to ignore callbacks from its predecessor.
      try {
        await _install(run, attempt);
      } on Object {
        if (!_live(run)) return;
        return _set(ModuleWebViewHandoffState.unavailable);
      }
      if (!_live(run)) return;
      final HandoffCode code;
      try {
        code = await _codes.issue();
      } on HandoffIssueException catch (e) {
        if (!_live(run)) return;
        switch (e.failure) {
          case HandoffIssueFailure.signInAgain:
            return _set(ModuleWebViewHandoffState.signInRequired);
          case HandoffIssueFailure.forbidden:
            return _set(ModuleWebViewHandoffState.forbidden);
          case HandoffIssueFailure.rateLimited:
          case HandoffIssueFailure.superseded:
            return _set(ModuleWebViewHandoffState.unavailable);
          case HandoffIssueFailure.unavailable:
            continue;
        }
      }
      if (!_live(run)) return;
      final signedIn = await _redeem(code);
      if (!_live(run)) return;
      if (signedIn) return _set(ModuleWebViewHandoffState.ready);
      if (_redirected) return _set(ModuleWebViewHandoffState.unavailable);
    }
    _set(ModuleWebViewHandoffState.unavailable);
  }

  /// Ends the web session: drops pending work, clears the webview's cookies
  /// and blanks the page. Call it when the account signs out or switches.
  Future<void> end() => _end(ModuleWebViewHandoffState.ended);

  /// The host saw the server answer 401 `urn:stube:problem:unauthenticated` to
  /// the webview: the linked web session has ended with the app's family, so
  /// the webview's content is replaced and the person signs in again.
  Future<void> reportUnauthenticated() =>
      _end(ModuleWebViewHandoffState.signInRequired);

  @override
  void dispose() {
    _disposed = true;
    _run++;
    _settle(false);
    super.dispose();
  }

  Future<void> _end(ModuleWebViewHandoffState next) async {
    if (_disposed) return;
    _run++;
    _settle(false);
    _set(next);
    try {
      await _cookies.clear();
    } finally {
      await _controller.loadHtmlString(blankPage);
    }
  }

  Future<bool> _redeem(HandoffCode code) async {
    final outcome = Completer<bool>();
    _pending = outcome;
    final timer = Timer(attemptTimeout, () => _settle(false));
    // The platform call itself can stall. End, disposal and the timeout must
    // still release this attempt, and a late error belongs only to this load.
    unawaited(_load(code, outcome));
    final signedIn = await outcome.future;
    timer.cancel();
    if (identical(_pending, outcome)) _pending = null;
    return signedIn;
  }

  Future<void> _load(HandoffCode code, Completer<bool> outcome) async {
    try {
      await _controller.loadRequest(
        _handoffUri,
        headers: {handoffCodeHeader: code.reveal()},
      );
    } on Object {
      if (identical(_pending, outcome)) _settle(false);
    }
  }

  int _attempt = 0;

  Future<void> _install(int run, int attempt) async {
    _attempt = attempt;
    bool current() => _live(run) && _attempt == attempt;
    await _controller.setNavigationDelegate(
      NavigationDelegate(
        onNavigationRequest: (request) {
          if (!current()) return NavigationDecision.prevent;
          final allowed = _allows(request.url);
          if (!allowed && _pending != null) {
            _redirected = true;
            _settle(false);
          }
          return allowed
              ? NavigationDecision.navigate
              : NavigationDecision.prevent;
        },
        onPageFinished: (url) {
          if (!current()) return;
          final page = Uri.tryParse(url);
          if (page == null || !_sameOrigin(page)) return;
          if (page.path == _donePath) _settle(true);
          if (page.path == _handoffPath) _settle(false);
        },
        onHttpError: (_) {
          if (current()) _settle(false);
        },
        onWebResourceError: (error) {
          if (current() && (error.isForMainFrame ?? true)) _settle(false);
        },
      ),
    );
  }

  bool _allows(String url) {
    if (url == _blank) return true;
    if (_pending == null) return false;
    final uri = Uri.tryParse(url);
    if (uri == null || !_sameOrigin(uri)) return false;
    final handoff =
        uri.path == _handoffPath &&
        mapEquals(uri.queryParameters, {'return_to': _donePath});
    return handoff || (uri.path == _donePath && !uri.hasQuery);
  }

  bool _sameOrigin(Uri uri) =>
      uri.scheme == _origin.scheme &&
      uri.host.toLowerCase() == _origin.host.toLowerCase() &&
      uri.port == _origin.port;

  bool _live(int run) => !_disposed && run == _run;

  void _settle(bool signedIn) {
    final pending = _pending;
    if (pending != null && !pending.isCompleted) pending.complete(signedIn);
  }

  void _set(ModuleWebViewHandoffState next) {
    if (_disposed || _state == next) return;
    _state = next;
    notifyListeners();
  }
}
