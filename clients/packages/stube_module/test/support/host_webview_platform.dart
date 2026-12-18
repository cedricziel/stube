import 'package:flutter/widgets.dart';
import 'package:webview_flutter_platform_interface/webview_flutter_platform_interface.dart';

import 'fake_webview_platform.dart';

/// [FakeWebViewPlatform] whose controller also takes the JavaScript channel,
/// the script runs and the page loads a host needs, and records them.
class HostWebViewPlatform extends FakeWebViewPlatform {
  @override
  PlatformWebViewController createPlatformWebViewController(
    PlatformWebViewControllerCreationParams params,
  ) {
    final controller = HostController(params);
    controllers.add(controller);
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
  final scripts = <String>[];
  final pages = <({String html, String? baseUrl})>[];

  /// The page posts [message] to the channel `name`, as `postMessage` does.
  void post(String name, String message) =>
      channels[name]!.onMessageReceived(JavaScriptMessage(message: message));

  @override
  Future<void> setJavaScriptMode(JavaScriptMode javaScriptMode) async =>
      this.javaScriptMode = javaScriptMode;

  @override
  Future<void> addJavaScriptChannel(
    JavaScriptChannelParams javaScriptChannelParams,
  ) async => channels[javaScriptChannelParams.name] = javaScriptChannelParams;

  @override
  Future<void> removeJavaScriptChannel(String javaScriptChannelName) async =>
      channels.remove(javaScriptChannelName);

  @override
  Future<void> runJavaScript(String javaScript) async =>
      scripts.add(javaScript);

  @override
  Future<void> loadHtmlString(String html, {String? baseUrl}) async {
    await super.loadHtmlString(html, baseUrl: baseUrl);
    pages.add((html: html, baseUrl: baseUrl));
  }
}
