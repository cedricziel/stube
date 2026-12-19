import 'dart:async';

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
