import 'dart:async';

import 'package:flutter/widgets.dart';
import 'package:webview_flutter_platform_interface/webview_flutter_platform_interface.dart';

/// A `webview_flutter` platform that records what the real `WebViewController`
/// asks of it. Anything a test does not allow throws `UnimplementedError`, so a
/// script run or a JavaScript channel fails the test.
class FakeWebViewPlatform extends WebViewPlatform {
  final controllers = <FakeController>[];
  final cookieManagers = <FakeCookieManager>[];

  @override
  PlatformWebViewController createPlatformWebViewController(
    PlatformWebViewControllerCreationParams params,
  ) {
    final controller = FakeController(params);
    controllers.add(controller);
    return controller;
  }

  @override
  PlatformNavigationDelegate createPlatformNavigationDelegate(
    PlatformNavigationDelegateCreationParams params,
  ) => FakeDelegate(params);

  @override
  PlatformWebViewCookieManager createPlatformCookieManager(
    PlatformWebViewCookieManagerCreationParams params,
  ) {
    final manager = FakeCookieManager(params);
    cookieManagers.add(manager);
    return manager;
  }
}

class FakeController extends PlatformWebViewController {
  FakeController(super.params) : super.implementation();

  final requests = <LoadRequestParams>[];
  final html = <String>[];
  late FakeDelegate delegate;

  /// What the page does in answer to a request, in place of a server.
  Future<void> Function(LoadRequestParams request)? onLoad;

  @override
  Future<void> setPlatformNavigationDelegate(
    PlatformNavigationDelegate handler,
  ) async => delegate = handler as FakeDelegate;

  @override
  Future<void> loadRequest(LoadRequestParams params) async {
    requests.add(params);
    await onLoad?.call(params);
  }

  @override
  Future<void> loadHtmlString(String html, {String? baseUrl}) async =>
      this.html.add(html);
}

class FakeDelegate extends PlatformNavigationDelegate {
  FakeDelegate(super.params) : super.implementation();

  NavigationRequestCallback? onNavigationRequest;
  PageEventCallback? onPageFinished;
  HttpResponseErrorCallback? onHttpError;
  WebResourceErrorCallback? onWebResourceError;

  @override
  Future<void> setOnNavigationRequest(
    NavigationRequestCallback callback,
  ) async => onNavigationRequest = callback;

  @override
  Future<void> setOnPageFinished(PageEventCallback callback) async =>
      onPageFinished = callback;

  @override
  Future<void> setOnHttpError(HttpResponseErrorCallback callback) async =>
      onHttpError = callback;

  @override
  Future<void> setOnWebResourceError(WebResourceErrorCallback callback) async =>
      onWebResourceError = callback;

  /// Asks the delegate about a navigation, as the web view would.
  FutureOr<NavigationDecision> navigate(String url, {bool main = true}) =>
      onNavigationRequest!(NavigationRequest(url: url, isMainFrame: main));
}

class FakeCookieManager extends PlatformWebViewCookieManager {
  FakeCookieManager(super.params) : super.implementation();

  var clears = 0;
  Object? failWith;

  @override
  Future<bool> clearCookies() async {
    clears++;
    if (failWith != null) throw failWith!;
    return true;
  }
}

/// [FakeWebViewPlatform] whose controller also takes the JavaScript channel,
/// the script runs and the page loads a host needs, and records them.
class HostWebViewPlatform extends FakeWebViewPlatform {
  /// What the webview does with a load request: by default it reaches the handoff's done page.
  Future<void> Function(HostController controller, LoadRequestParams request)
  answerLoad = (controller, request) async {
    const done = 'https://home.example.org/bff/handoff/done';
    await controller.delegate.navigate(done);
    controller.delegate.onPageFinished!(done);
  };

  /// Called with every webview as it is made.
  void Function(HostController controller)? onCreate;

  /// Makes a webview. A test overrides this for one with more abilities.
  HostController createController(
    PlatformWebViewControllerCreationParams params,
  ) => HostController(params);

  /// The empty pages that count or delete unsaved text. They are no hosts.
  final asking = <HostController>[];

  /// The webview of the newest host.
  HostController get page => controllers.last as HostController;

  @override
  PlatformWebViewController createPlatformWebViewController(
    PlatformWebViewControllerCreationParams params,
  ) {
    final controller = createController(params);
    controller.onLoad = (request) => answerLoad(controller, request);
    controllers.add(controller);
    controller.onAsksForText = () {
      controllers.remove(controller);
      asking.add(controller);
    };
    onCreate?.call(controller);
    return controller;
  }

  @override
  PlatformWebViewWidget createPlatformWebViewWidget(
    PlatformWebViewWidgetCreationParams params,
  ) => HostWebViewWidget(params);
}

/// The widget the fake platform draws for a webview.
class HostWebViewWidget extends PlatformWebViewWidget {
  HostWebViewWidget(super.params) : super.implementation();

  @override
  Widget build(BuildContext context) =>
      const SizedBox.expand(key: ValueKey('fake-webview'));
}

class HostController extends FakeController {
  HostController(super.params);

  JavaScriptMode? javaScriptMode;
  final channels = <String, JavaScriptChannelParams>{};

  /// Called when the page turns out to be one that asks for unsaved text.
  void Function()? onAsksForText;
  final scripts = <String>[];

  /// Called with each script the host runs, as the page would see it.
  void Function(String script)? onScript;
  final pages = <({String html, String? baseUrl})>[];

  /// Called with each page after it is loaded, in place of its own scripts. By default a page
  /// that is asked for unsaved text finds none.
  late void Function(String html) onLoadHtml = (_) {
    if (channels.containsKey('StubeKept')) post('StubeKept', 'null');
  };

  /// The page the person has: a load the navigation delegate refuses leaves the one before
  /// running, as on iPhone and Mac.
  String? shown;

  /// Whether the page stays although a blank one was asked for.
  bool staysOpen = false;

  /// The page posts [message] to the channel `name`, as `postMessage` does.
  void post(String name, String message) =>
      channels[name]!.onMessageReceived(JavaScriptMessage(message: message));

  @override
  Future<void> setJavaScriptMode(JavaScriptMode javaScriptMode) async =>
      this.javaScriptMode = javaScriptMode;

  @override
  Future<void> addJavaScriptChannel(
    JavaScriptChannelParams javaScriptChannelParams,
  ) async {
    channels[javaScriptChannelParams.name] = javaScriptChannelParams;
    if (javaScriptChannelParams.name == 'StubeKept') onAsksForText?.call();
  }

  @override
  Future<void> removeJavaScriptChannel(String javaScriptChannelName) async =>
      channels.remove(javaScriptChannelName);

  @override
  Future<void> runJavaScript(String javaScript) async {
    scripts.add(javaScript);
    onScript?.call(javaScript);
  }

  @override
  Future<void> loadHtmlString(String html, {String? baseUrl}) async {
    await super.loadHtmlString(html, baseUrl: baseUrl);
    pages.add((html: html, baseUrl: baseUrl));
    if (baseUrl == null && staysOpen) return;
    final url = baseUrl ?? 'about:blank';
    if (await delegate.navigate(url) == NavigationDecision.prevent) return;
    shown = html;
    if (baseUrl == null) delegate.onPageFinished?.call(url);
    onLoadHtml(html);
  }
}
