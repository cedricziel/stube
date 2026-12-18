import 'dart:async';

import 'package:flutter/foundation.dart';
import 'package:webview_flutter/webview_flutter.dart';

import 'contract.dart';
import 'contract_range.dart';
import 'host_page.dart';
import 'module_bridge.dart';
import 'module_mount_plan.dart';
import 'module_web_view_handoff.dart';
import 'ui_manifest_client.dart';

/// Where a [ModuleWebViewHost] stands.
enum ModuleWebViewState {
  /// Nothing started.
  idle,

  /// Waiting for the web session, reading the manifest or loading the page.
  loading,

  /// The bundle mounted and runs.
  mounted,

  /// The bundle's contract range is newer than the app's bridge: nothing is
  /// loaded and the module shows "This module needs a newer app".
  needsNewerApp,

  /// The session may not read the module.
  forbidden,

  /// The module has no web interface, or the household has not enabled it.
  noBundle,

  /// The account has to sign in again.
  signInRequired,

  /// No web session, an unreadable manifest, or the page did not mount.
  failed,

  /// The owner ended the web session.
  ended,
}

/// Mounts one module's web bundle in the app-bundled host page of a
/// [WebViewController] (mobile-apps design D9.2 to D9.4, task 24.1).
///
/// It follows a [ModuleWebViewHandoff]: once the handoff is `ready`, it reads
/// the manifest, checks the bundle's contract range against
/// [webContractVersion], renders the page and loads it with the server's origin
/// as base URL, so the page is same-origin with the API and the webview's
/// session cookie applies. No token is given to the page: the manifest is read
/// with the app's bearer in Dart, and the page's configuration holds only paths,
/// versions and the theme.
///
/// The host owns the controller's navigation delegate from then on. It refuses
/// every navigation except the page's own load and `about:blank`, so links,
/// downloads and other origins do nothing until the app confines and routes them
/// (mobile-apps task 24.3). The bridge answers the services 24.3 owns as
/// `unavailable`; see [ModuleBridgeHandlers] and [unavailableServices].
///
/// One host serves one handoff on one controller. After [ModuleWebViewState.ended]
/// or a sign-in the owner builds a new controller, handoff and host: the
/// handoff's own navigation delegate is gone once this one is installed.
final class ModuleWebViewHost extends ChangeNotifier {
  /// Creates the host of [moduleId] on [controller], which [handoff] signs in.
  ModuleWebViewHost({
    required this.moduleId,
    required this._origin,
    required this._controller,
    required this._handoff,
    required this._readManifest,
    required this._assets,
    required this._onNavigate,
    this._theme = const HostTheme(),
    this._route = '/',
    this.onTitle,
    this.onBadge,
    this.onClose,
    this.onToast,
    this.mountTimeout = const Duration(seconds: 30),
    this.closeAnswerTimeout = const Duration(seconds: 5),
  });

  /// The module's id, such as `files`.
  final String moduleId;

  /// `ctx.window.setTitle`; null answers it `unavailable`.
  final void Function(String title)? onTitle;

  /// `ctx.window.setBadge`; null answers it `unavailable`.
  final void Function(int? count)? onBadge;

  /// `ctx.window.close`; null answers it `unavailable`.
  final void Function()? onClose;

  /// `ctx.toast`: shows the message as a transient notice, for example with
  /// `showStubeToast`; null answers it `unavailable`, so nothing is hidden.
  final void Function(String message, ToastKind kind)? onToast;

  /// How long the page may take to report `ready` or `failed`.
  final Duration mountTimeout;

  /// How long the page's `onBeforeClose` guards may take to answer.
  final Duration closeAnswerTimeout;

  final Uri _origin;
  final WebViewController _controller;
  final ModuleWebViewHandoff _handoff;
  final UiManifestReader _readManifest;
  final HostPageAssets _assets;
  final void Function(String path, {required bool replace}) _onNavigate;
  HostTheme _theme;
  String _route;

  ModuleWebViewState _state = ModuleWebViewState.idle;
  String? _failureCode;
  ModuleBridge? _bridge;
  Timer? _timeout;
  int _run = 0;
  bool _delegateInstalled = false;
  bool _pageLoading = false;
  bool _disposed = false;

  /// Where the host stands.
  ModuleWebViewState get state => _state;

  /// For [ModuleWebViewState.failed]: `session-unavailable`, `mount-failed`,
  /// `manifest`, `timeout` or `load-failed`. Never holds a token.
  String? get failureCode => _failureCode;

  /// Calls the module made to services the app does not provide yet, by method.
  Map<String, int> get unavailableServices =>
      _bridge?.unavailable ?? const <String, int>{};

  /// Starts the handoff and mounts the module once it is `ready`.
  Future<void> open() async {
    if (_disposed || _state != ModuleWebViewState.idle) return;
    _set(ModuleWebViewState.loading);
    _handoff.addListener(_onHandoff);
    await _handoff.start();
  }

  /// The app's theme changed.
  Future<void> updateTheme(HostTheme theme) async {
    _theme = theme;
    await _bridge?.pushTheme(
      scheme: theme.scheme,
      contrast: theme.contrast,
      reducedMotion: theme.reducedMotion,
    );
  }

  /// The route moved outside the module (the system back gesture); [path] is
  /// module-relative.
  Future<void> routeChanged(String path) async {
    _route = path;
    await _bridge?.pushRoute(path);
  }

  /// Asks the module's `onBeforeClose` guards; false keeps the person here.
  Future<bool> requestClose() async => await _bridge?.requestClose() ?? true;

  @override
  void dispose() {
    _disposed = true;
    _run++;
    _handoff.removeListener(_onHandoff);
    _teardown();
    super.dispose();
  }

  void _onHandoff() {
    switch (_handoff.state) {
      case ModuleWebViewHandoffState.ready:
        if (_state == ModuleWebViewState.loading) unawaited(_load());
      case ModuleWebViewHandoffState.signInRequired:
        _finish(ModuleWebViewState.signInRequired);
      case ModuleWebViewHandoffState.forbidden:
        _finish(ModuleWebViewState.forbidden);
      case ModuleWebViewHandoffState.unavailable:
        _fail('session-unavailable');
      case ModuleWebViewHandoffState.ended:
        _finish(ModuleWebViewState.ended);
      case ModuleWebViewHandoffState.idle:
      case ModuleWebViewHandoffState.establishing:
        break;
    }
  }

  Future<void> _load() async {
    final run = ++_run;
    final ModuleMountPlan plan;
    try {
      plan = ModuleMountPlan.fromManifest(await _readManifest(), moduleId);
    } on ModuleMountRefused catch (refused) {
      if (!_live(run)) return;
      return _finish(switch (refused.refusal) {
        ModuleMountRefusal.forbidden => ModuleWebViewState.forbidden,
        ModuleMountRefusal.notEnabled ||
        ModuleMountRefusal.noBundle => ModuleWebViewState.noBundle,
      });
    } on UiManifestException catch (e) {
      if (!_live(run)) return;
      return switch (e.failure) {
        UiManifestFailure.signInAgain => unawaited(
          _handoff.reportUnauthenticated(),
        ),
        UiManifestFailure.forbidden => _finish(ModuleWebViewState.forbidden),
        UiManifestFailure.unavailable ||
        UiManifestFailure.superseded => _fail('manifest'),
      };
    } on FormatException {
      if (!_live(run)) return;
      return _fail('manifest');
    }
    if (!_live(run)) return;
    if (!satisfiesContract(plan.bundleContract, webContractVersion)) {
      return _finish(ModuleWebViewState.needsNewerApp);
    }
    final HostPage page;
    try {
      page = _assets.render(
        importMap: plan.importMap,
        config: plan.config(moduleId, route: _route, theme: _theme),
      );
    } on FormatException {
      return _fail('manifest');
    }
    await _install(page);
  }

  Future<void> _install(HostPage page) async {
    final bridge = ModuleBridge(
      moduleId: moduleId,
      run: _controller.runJavaScript,
      closeAnswerTimeout: closeAnswerTimeout,
      handlers: ModuleBridgeHandlers(
        onReady: (_) {
          _timeout?.cancel();
          _set(ModuleWebViewState.mounted);
        },
        onFailed: (code, _) => _fail(code),
        onUnauthenticated: () => unawaited(_handoff.reportUnauthenticated()),
        onNavigate: _onNavigate,
        onTitle: onTitle,
        onBadge: onBadge,
        onClose: onClose,
        onToast: onToast,
      ),
    );
    _bridge = bridge;
    final base = Uri(
      scheme: _origin.scheme,
      host: _origin.host,
      port: _origin.hasPort ? _origin.port : null,
      path: '/',
    );
    try {
      await _controller.setJavaScriptMode(JavaScriptMode.unrestricted);
      await _controller.addJavaScriptChannel(
        bridgeChannelName,
        onMessageReceived: (message) => bridge.receive(message.message),
      );
      await _installDelegate(base);
      _pageLoading = true;
      _timeout = Timer(mountTimeout, () => _fail('timeout'));
      await _controller.loadHtmlString(page.html, baseUrl: base.toString());
    } on Object {
      _fail('load-failed');
    }
  }

  Future<void> _installDelegate(Uri base) async {
    if (_delegateInstalled) return;
    _delegateInstalled = true;
    await _controller.setNavigationDelegate(
      NavigationDelegate(
        onNavigationRequest: (request) {
          final own =
              _pageLoading &&
              request.isMainFrame &&
              _sameDocument(request.url, base);
          return own || request.url == 'about:blank'
              ? NavigationDecision.navigate
              : NavigationDecision.prevent;
        },
        onPageFinished: (_) => _pageLoading = false,
        onWebResourceError: (error) {
          if (error.isForMainFrame ?? true) _fail('load-failed');
        },
      ),
    );
  }

  bool _sameDocument(String url, Uri base) {
    final uri = Uri.tryParse(url);
    return uri != null &&
        uri.scheme == base.scheme &&
        uri.host.toLowerCase() == base.host.toLowerCase() &&
        uri.port == base.port &&
        (uri.path.isEmpty || uri.path == '/') &&
        !uri.hasQuery;
  }

  void _fail(String code) {
    if (_state == ModuleWebViewState.ended ||
        _state == ModuleWebViewState.signInRequired) {
      return;
    }
    _failureCode = code;
    _finish(ModuleWebViewState.failed);
  }

  void _finish(ModuleWebViewState next) {
    _run++;
    _teardown();
    _set(next);
  }

  void _teardown() {
    _timeout?.cancel();
    _timeout = null;
    _bridge?.close();
    _bridge = null;
  }

  bool _live(int run) => !_disposed && run == _run;

  void _set(ModuleWebViewState next) {
    if (_disposed || _state == next) return;
    _state = next;
    notifyListeners();
  }
}
