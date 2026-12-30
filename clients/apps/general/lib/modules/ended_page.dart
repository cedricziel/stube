import 'dart:async';

import 'package:stube_module/module_web_view.dart';
import 'package:webview_flutter/webview_flutter.dart';

/// The webview of a mount that ended, until its page is really gone.
///
/// The old page is there until the blank one has loaded. [end] stops the old page's timers and
/// asks for the blank page again until then, or gives up after [timeout]. From the first call on
/// the webview follows nothing but that blank page.
final class EndedPage {
  /// Takes over the navigation of [_controller].
  EndedPage(this._controller, {this.timeout = const Duration(seconds: 5)});

  /// How long an [end] may take before it answers false.
  final Duration timeout;

  static const _stopTimers =
      '(()=>{let n=setTimeout(()=>{});'
      'while(n>0){clearTimeout(n);clearInterval(n);n--}})()';

  final WebViewController _controller;
  bool _ended = false;
  Completer<bool>? _ending;
  Timer? _limit;

  /// Replaces the page. True once it is gone; false when it is still there after [timeout], and
  /// then the next call tries again. A call while another waits gives both the full time.
  Future<bool> end() {
    if (_ended) return Future.value(true);
    final running = _ending;
    final ending = running ?? Completer<bool>();
    _limit?.cancel();
    _limit = Timer(timeout, () => _finish(ending, false));
    if (running == null) {
      _ending = ending;
      unawaited(_replace(ending));
    }
    return ending.future;
  }

  Future<void> _replace(Completer<bool> ending) async {
    // Waits grow up to a second, so a slow phone gets the time to load the page.
    var wait = const Duration(milliseconds: 100);
    while (!ending.isCompleted) {
      unawaited(_blank());
      final pause = Completer<void>();
      final timer = Timer(wait, pause.complete);
      await Future.any([pause.future, ending.future]);
      timer.cancel();
      if (wait < const Duration(milliseconds: 500)) wait *= 2;
    }
  }

  Future<void> _blank() async {
    try {
      await _controller.setNavigationDelegate(
        NavigationDelegate(
          onNavigationRequest: (request) =>
              !_ended && request.isMainFrame && request.url == 'about:blank'
              ? NavigationDecision.navigate
              : NavigationDecision.prevent,
          onPageFinished: (url) {
            // Android may name the page by its content.
            if (url != 'about:blank' && !url.startsWith('data:')) return;
            _ended = true;
            if (_ending case final ending?) _finish(ending, true);
          },
        ),
      );
      if (_ended) return;
      unawaited(_controller.runJavaScript(_stopTimers).catchError((_) {}));
      await _controller.loadHtmlString(ModuleWebViewHandoff.blankPage);
    } on Object {
      // Asked again until the time is up.
    }
  }

  void _finish(Completer<bool> ending, bool ended) {
    if (ending.isCompleted) return;
    _ending = null;
    _limit?.cancel();
    ending.complete(ended);
  }
}
