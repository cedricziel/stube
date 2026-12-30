import 'dart:async';

import 'package:stube_core/stube_core.dart';
import 'package:stube_module/webview_handoff.dart';

import 'texts/hub_texts.dart';

/// Ends the web session General's webviews hold when the account signs out or the household
/// changes (mobile-apps task 25.1).
///
/// A webview's session lives in the platform's cookie store, not in the account's files, so
/// neither a sign-out nor a household switch removes it by itself. [clear] empties the store,
/// retries once, gives up after [timeout] and never throws; a clear that did not finish is
/// remembered as [pending] and retried by [settle]. Whatever hosts a webview must `await settle()`
/// first and load nothing when it returns false, so a session of the account or household that
/// was left cannot be used.
///
/// It also keeps the pages that are being closed: [settle] waits for them, so a new web session
/// begins only after the last page is gone. [clear] does not, so a sign-out never waits for one.
///
/// The store is shared by every webview of the app. General keeps one account at a time and a
/// webview session is derived from the account by a new handoff, so clearing it removes no
/// credential: the refresh token and the account's files are never touched here.
final class WebSessionCleanup {
  /// Creates the cleanup for [_cookies].
  WebSessionCleanup(this._cookies, {this.timeout = const Duration(seconds: 5)});

  /// How long one attempt may take before it counts as failed.
  final Duration timeout;

  final WebviewCookieStore _cookies;
  Future<void> _queue = Future<void>.value();
  bool _pending = false;

  final _closing = <Future<bool> Function()>{};

  /// Whether a page that was closed is still there.
  bool get pageOpen => _closing.isNotEmpty;

  /// Closes a page with [end], which answers whether it is gone and may be called again.
  void closing(Future<bool> Function() end) {
    _closing.add(end);
    unawaited(_close(end));
  }

  Future<bool> _close(Future<bool> Function() end) async {
    final gone = await end();
    if (gone) _closing.remove(end);
    return gone;
  }

  /// Whether the last clear failed, so a webview session may still exist.
  bool get pending => _pending;

  /// Empties the cookie store, one clear at a time. Returns whether it is empty now.
  Future<bool> clear() {
    final done = _queue.then((_) => _clearNow());
    _queue = done;
    return done;
  }

  /// Closes the pages that are still there, then clears only when an earlier clear failed.
  /// Returns whether no page and no session can be left.
  Future<bool> settle() async {
    while (_closing.isNotEmpty) {
      final gone = await Future.wait([..._closing].map(_close));
      if (gone.contains(false)) return false;
    }
    final done = _queue.then((_) async => !_pending || await _clearNow());
    _queue = done;
    return done;
  }

  /// The sign-out hooks that clear the store. A failure is not thrown (a signed-out account has
  /// no outcome to change): it stays [pending].
  AccountSignOutHooks get hooks => AccountSignOutHooks(
    clearWebviewCookies: (_) => clear(),
    cancelScheduledWork: (_) async {},
  );

  /// [notice] with a sentence that says web sign-in data stayed behind, when it did.
  String? withNotice(String? notice, HubTexts says) {
    if (!_pending) return notice;
    final left = says.webDataLeft;
    return notice == null ? left : '$notice $left';
  }

  Future<bool> _clearNow() async {
    for (var attempt = 0; attempt < 2; attempt++) {
      try {
        await _cookies.clear().timeout(timeout);
        _pending = false;
        return true;
      } on Object {
        // Try once more, then leave it pending.
      }
    }
    _pending = true;
    return false;
  }
}
