import 'dart:async';
import 'dart:convert';

import 'package:flutter/services.dart';
import 'package:webview_flutter/webview_flutter.dart';

import 'module_web_view_handoff.dart';

/// How many notes have text that only this device has.
final class UnsavedNotes {
  /// Counts [here] and [elsewhere].
  const UnsavedNotes({this.here = 0, this.elsewhere = 0});

  /// In the household that is open.
  final int here;

  /// In other households of the same person.
  final int elsewhere;

  /// In all of them.
  int get all => here + elsewhere;
}

/// Counts and deletes the text that Notes keeps in the webview until the server has it.
///
/// The webview stores it for the server's address, so an empty page at that address reaches it
/// while no module is open. The page loads nothing, needs no session and holds no text.
class KeptText {
  /// Reaches the text kept for the server at [origin].
  KeptText(this.origin, {this.timeout = const Duration(seconds: 5)});

  /// The server's address.
  final Uri origin;

  /// How long one page may take. Storage that hangs must not hold up a sign-out.
  final Duration timeout;

  static const _channel = 'StubeKept';

  /// What [account] has here. Nothing when it cannot be read.
  Future<UnsavedNotes> count(String account, String? household) async {
    final answer = await _run({
      'account': account,
      'household': household,
      'forget': false,
    });
    return answer ?? const UnsavedNotes();
  }

  /// Deletes the text of [account] in all households. False when it may still be here.
  Future<bool> forget(String account) async =>
      await _run({'account': account, 'forget': true}) != null;

  Future<UnsavedNotes?> _run(Map<String, Object?> request) async {
    WebViewController? page;
    try {
      final answer = Completer<UnsavedNotes?>();
      final script = await _script();
      final controller = page = WebViewController();
      await controller.setJavaScriptMode(JavaScriptMode.unrestricted);
      await controller.addJavaScriptChannel(
        _channel,
        onMessageReceived: (message) {
          if (!answer.isCompleted) answer.complete(_read(message.message));
        },
      );
      final base = origin.replace(path: '/', query: null, fragment: null);
      await controller.setNavigationDelegate(
        NavigationDelegate(
          onNavigationRequest: (request) =>
              request.url == 'about:blank' || _isAt(request.url, base)
              ? NavigationDecision.navigate
              : NavigationDecision.prevent,
        ),
      );
      final asked = jsonEncode(request)
          .replaceAll('<', '${String.fromCharCode(0x5c)}u003c');
      await controller.loadHtmlString(
        '<!doctype html><title></title>'
        '<meta http-equiv="Content-Security-Policy" '
        'content="default-src \'none\'; script-src \'unsafe-inline\'">'
        '<script>($script)($asked).then('
        '(found) => $_channel.postMessage(JSON.stringify(found)), '
        '() => $_channel.postMessage("null"))</script>',
        baseUrl: base.toString(),
      );
      return await answer.future.timeout(timeout);
    } on Object {
      return null;
    } finally {
      unawaited(_leave(page));
    }
  }

  static Future<void> _leave(WebViewController? page) async {
    try {
      await page?.loadHtmlString(ModuleWebViewHandoff.blankPage);
    } on Object {
      // The page goes with its controller.
    }
  }

  static bool _isAt(String url, Uri base) {
    final uri = Uri.tryParse(url);
    return uri != null &&
        uri.origin == base.origin &&
        (uri.path.isEmpty || uri.path == '/') &&
        !uri.hasQuery;
  }

  static UnsavedNotes? _read(String message) => switch (jsonDecode(message)) {
    {'here': final int here, 'elsewhere': final int elsewhere} => UnsavedNotes(
      here: here,
      elsewhere: elsewhere,
    ),
    _ => null,
  };

  static Future<String> _script() async {
    final source = await rootBundle.loadString(
      'packages/stube_module/assets/host/kept.js',
      cache: false,
    );
    // The comment at the top would end the call's first line.
    return source.substring(source.indexOf('async (')).trim();
  }
}
