import 'dart:async';
import 'dart:convert';
import 'dart:math';

import 'package:flutter/widgets.dart';
import 'package:webview_flutter/webview_flutter.dart';

import 'contract.dart';
import 'contract_range.dart';
import 'host_page.dart';
import 'module_bridge.dart';
import 'module_host_registry.dart';
import 'module_mount_plan.dart';
import 'module_progress.dart';
import 'module_routes.dart';
import 'module_web_view_handoff.dart';
import 'module_web_view_navigation.dart';
import 'object_opener.dart';
import 'ui_manifest.dart';
import 'ui_manifest_client.dart';
import 'upload_claims.dart';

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
/// Nothing of the module runs in another person's session. The host is opened
/// for one account and household: the manifest it reads must be for
/// [expectedHouseholdId], and before the page imports the bundle it reports the
/// account and household of the web session cookie, which must be
/// [expectedAccountId] and [expectedHouseholdId]. A web session that is not
/// theirs is ended and the host fails with `session-mismatch`.
///
/// The host owns the controller's navigation delegate from then on, through a
/// [ModuleWebViewNavigation]: the page's own load and `about:blank` load, a
/// link to another origin or to the server's sign-in and account pages goes to
/// [openExternal] as a bare URL, and everything else, same-origin pages
/// included, is cancelled, so nothing replaces the module's page. The bridge
/// answers the services 24.3b owns as `unavailable`; see [ModuleBridgeHandlers]
/// and [unavailableServices].
///
/// One host serves one account and household on one controller. After
/// [ModuleWebViewState.ended], or when the account or household changes, the
/// owner builds a new controller, handoff and host. [retry] starts the same
/// host over after a failure or a sign-in.
final class ModuleWebViewHost extends ChangeNotifier {
  /// Creates the host of [moduleId] on [controller], which [handoff] signs in.
  ModuleWebViewHost({
    required this.moduleId,
    required this.expectedAccountId,
    required this.expectedHouseholdId,
    required this._origin,
    required this._controller,
    required this._handoff,
    required this._readManifest,
    required this._assets,
    required this._onNavigate,
    required this._openExternal,
    this._theme = const HostTheme(),
    this._route = '/',
    this.locale,
    this.onTitle,
    this.onBadge,
    this.onClose,
    this.onToast,
    this.openModule,
    this.resolveObjects,
    this.saveObject,
    this.saveText,
    this.folderArchives = false,
    this.progress,
    this._uploads,
    this._now = DateTime.now,
    this.mountTimeout = const Duration(seconds: 30),
    this.closeAnswerTimeout = const Duration(seconds: 5),
  });

  /// The module's id, such as `files`.
  final String moduleId;

  /// The account's global ID (`stube:core:account:<uuid>`) the web session must
  /// belong to.
  final String expectedAccountId;

  /// The household's global ID (`stube:core:household:<uuid>`) the manifest
  /// and the web session must be bound to.
  final String expectedHouseholdId;

  /// The `session.locale` of the next page this host loads, a BCP 47 tag; null leaves it to the
  /// webview. A page that is open keeps the one it started with.
  String? locale;

  /// `ctx.window.setTitle`; null answers it `unavailable`.
  final void Function(String title)? onTitle;

  /// `ctx.window.setBadge`; null answers it `unavailable`.
  final void Function(int? count)? onBadge;

  /// `ctx.window.close`; null answers it `unavailable`.
  final void Function()? onClose;

  /// `ctx.toast`: shows the message as a transient notice, for example with
  /// `showStubeToast`; null answers it `unavailable`, so nothing is hidden.
  final void Function(String message, ToastKind kind)? onToast;

  /// `ctx.openModule`; null or false answers it `unavailable`
  /// (see [ModuleBridgeHandlers.onOpenModule]).
  final bool Function(String moduleId, String? path)? openModule;

  /// Looks up the objects among the ids that the household can see, as
  /// `POST /objects/resolve` does (`resolveObjects`); null answers
  /// `ctx.objects.open` `unavailable`.
  ///
  /// `ctx.objects.open` shows an object in this module's own viewer through the
  /// manifest's `open_with` handlers and deep links: the object is looked up by
  /// its id alone, only this module's handlers are considered, and the route is
  /// pushed to the page as [routeChanged] does while `onNavigate` records the
  /// step for the app's back stack. An object another module would show is
  /// refused as `unsupported`; the app's own router owns that (task 24.3).
  final Future<List<ObjectRef>> Function(List<String> ids)? resolveObjects;

  /// `ctx.objects.save`: saves the file with global id `id` where the person
  /// chooses and answers whether they did; null answers it `unavailable`, so
  /// the page never believes a file was saved.
  ///
  /// Only the id comes from the page. The callback owns the lookup, the
  /// transfer and the platform dialog (see [ModuleBridgeHandlers.onSaveObject]
  /// for what it may throw). A save asked or ended after the session, the
  /// household or the page it was asked in is gone reaches nothing and tells
  /// the page nothing.
  final Future<bool> Function(String id)? saveObject;

  /// Whether [saveObject] accepts a folder ID for a ZIP archive.
  final bool folderArchives;

  /// `ctx.objects.saveText`: saves validated bytes of a page-made `text/csv`
  /// table through the platform dialog; null leaves the member out and answers
  /// it `unavailable`. Only the name and the text come from the page.
  final SaveTextHandler? saveText;

  /// Where `ctx.progress` reports go, for example
  /// `ModuleProgressStore.openSource`; null answers it `unavailable`.
  ///
  /// The host owns the sink: every page it replaces clears it and
  /// [dispose] closes it, so give each host its own.
  final ModuleProgressSink? progress;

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
  final ExternalLinkOpener _openExternal;
  HostTheme _theme;
  String _route;
  UploadsHandoff? _uploads;
  final DateTime Function() _now;
  bool _uploadsDelivered = false;
  List<ModuleHost> _hosts = const [];

  ModuleWebViewState _state = ModuleWebViewState.idle;
  String? _failureCode;
  ModuleBridge? _bridge;
  Timer? _timeout;
  ModuleWebViewNavigation? _navigation;
  int _run = 0;
  bool _channelInstalled = false;
  bool _pageLoaded = false;
  bool _pageLoading = false;
  bool _endedByHost = false;
  bool _disposed = false;

  /// Where the host stands.
  ModuleWebViewState get state => _state;

  /// For [ModuleWebViewState.failed]: `session-unavailable`, `mount-failed`,
  /// `manifest`, `timeout` or `load-failed`. Never holds a token.
  String? get failureCode => _failureCode;

  /// Whether completed uploads still wait for a page: they were handed to this
  /// host and no page has taken them, and the route has not left their path.
  bool get uploadsPending => _uploads != null;

  /// Whether a page took the completed uploads. They are never offered again,
  /// not to a retried page and not to another route; a person who still wants
  /// the share starts it again.
  bool get uploadsDelivered => _uploadsDelivered;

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

  /// Starts again after [ModuleWebViewState.failed] or
  /// [ModuleWebViewState.signInRequired]: a new handoff code, a new manifest and
  /// a new page. Ignored in any other state, and by a host that was disposed.
  Future<void> retry() async {
    if (_disposed ||
        (_state != ModuleWebViewState.failed &&
            _state != ModuleWebViewState.signInRequired)) {
      return;
    }
    _run++;
    _teardown();
    _failureCode = null;
    _set(ModuleWebViewState.loading);
    await _handoff.start();
  }

  /// The app's theme changed.
  Future<void> updateTheme(HostTheme theme) async {
    _theme = theme;
    await _bridge?.pushTheme(
      scheme: theme.scheme,
      contrast: theme.contrast,
      reducedMotion: theme.reducedMotion,
      textScale: theme.textScale,
    );
  }

  /// The route moved outside the module (the system back gesture); [path] is
  /// module-relative.
  Future<void> routeChanged(String path) async {
    _route = path;
    _forgetUploadsOutside(path);
    await _bridge?.pushRoute(path);
  }

  /// Asks the module's `onBeforeClose` guards; false keeps the person here.
  Future<bool> requestClose() async => await _bridge?.requestClose() ?? true;

  @override
  void dispose() {
    _disposed = true;
    _uploads = null;
    _run++;
    _handoff.removeListener(_onHandoff);
    _teardown();
    progress?.close();
    _navigation?.dispose();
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
        // The host ended a session that is not the person's own; it reports
        // that, not an end the owner asked for.
        if (_endedByHost) {
          _endedByHost = false;
        } else {
          _finish(ModuleWebViewState.ended);
        }
      case ModuleWebViewHandoffState.idle:
      case ModuleWebViewHandoffState.establishing:
        break;
    }
  }

  Future<void> _load() async {
    final run = ++_run;
    final ModuleMountPlan plan;
    final List<ModuleHost> hosts;
    try {
      final json = await _readManifest();
      plan = ModuleMountPlan.fromManifest(json, moduleId);
      // Only this module's own entry: the page can open what it shows itself.
      hosts = [
        for (final host in ModuleHostRegistry(
          const [],
        ).select(UiManifest.fromJson(json)))
          if (host.module.id == moduleId) host,
      ];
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
    // A manifest for another household is a stale or foreign read: nothing of
    // it is rendered, whatever the web session says.
    if (plan.householdId != expectedHouseholdId) {
      return _fail('session-mismatch');
    }
    if (!satisfiesContract(plan.bundleContract, webContractVersion)) {
      return _finish(ModuleWebViewState.needsNewerApp);
    }
    // Claims are offered only to a page this host may give them to: a module,
    // household, account and route they were meant for, and a bundle that says it
    // reads them. A refusal drops them; nothing is rendered.
    final uploads = _uploads;
    if (uploads != null && !_mayOffer(uploads, plan.bundleContract)) {
      _uploads = null;
      return _fail('uploads-denied');
    }
    final random = Random.secure();
    final linkKey = base64Url.encode([
      for (var i = 0; i < 16; i++) random.nextInt(256),
    ]);
    final HostPage page;
    try {
      page = _assets.render(
        importMap: plan.importMap,
        config: plan.config(
          moduleId,
          route: _route,
          theme: _theme,
          locale: locale,
          uploadsPending: uploads != null,
          folderArchives: saveObject != null && folderArchives,
          saveText: saveText != null,
          linkKey: linkKey,
        ),
      );
    } on FormatException {
      return _fail('manifest');
    }
    _hosts = hosts;
    await _install(page, run, linkKey);
  }

  Future<void> _install(HostPage page, int run, String linkKey) async {
    final bridge = ModuleBridge(
      moduleId: moduleId,
      run: _controller.runJavaScript,
      linkKey: linkKey,
      closeAnswerTimeout: closeAnswerTimeout,
      handlers: ModuleBridgeHandlers(
        verifySession: (account, household) =>
            _live(run) &&
            account == expectedAccountId &&
            household == expectedHouseholdId,
        onReady: (_) {
          if (!_live(run)) return;
          _timeout?.cancel();
          _set(ModuleWebViewState.mounted);
        },
        onFailed: (code, _) {
          if (_live(run)) _fail(code);
        },
        onUnauthenticated: () {
          if (_live(run)) unawaited(_handoff.reportUnauthenticated());
        },
        onNavigate: (path, {required replace}) {
          if (!_live(run)) return;
          _forgetUploadsOutside(path);
          _onNavigate(path, replace: replace);
        },
        onTitle: onTitle,
        onBadge: onBadge,
        onClose: onClose,
        onToast: onToast,
        onOpenObject: resolveObjects == null
            ? null
            : (id) => _openObject(run, id),
        onOpenModule: openModule == null
            ? null
            : (id, path) => _live(run) && openModule!(id, path),
        onSaveObject: saveObject == null ? null : (id) => _saveObject(run, id),
        onSaveText: saveText == null
            ? null
            : ({required name, required bytes}) =>
                  _saveText(run, name: name, bytes: bytes),
        onProgress: progress == null
            ? null
            : (taskId, state) {
                if (_live(run)) progress!.report(taskId, state);
              },
        onTakeUploads: () => _takeUploads(run),
        onOpenLink: (uri) {
          if (_live(run)) unawaited(_openLink(uri));
        },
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
      if (!_channelInstalled) {
        _channelInstalled = true;
        // One channel for the host's life; it reaches whichever page is
        // current, so a page from before a retry is never answered.
        await _controller.addJavaScriptChannel(
          bridgeChannelName,
          onMessageReceived: (message) => _bridge?.receive(message.message),
        );
      }
      if (!_live(run)) return;
      await _installNavigation(base);
      if (!_live(run)) return;
      _pageLoaded = true;
      _pageLoading = true;
      _timeout = Timer(mountTimeout, () {
        if (_live(run)) _fail('timeout');
      });
      await _controller.loadHtmlString(page.html, baseUrl: base.toString());
    } on Object {
      if (_live(run)) _fail('load-failed');
    }
  }

  bool _mayOffer(UploadsHandoff uploads, String bundleContract) =>
      uploads.moduleId == moduleId &&
      uploads.accountId == expectedAccountId &&
      uploads.householdId == expectedHouseholdId &&
      uploads.path == _pathOf(_route) &&
      uploads.claims.isNotEmpty &&
      satisfiesContract(bundleContract, webContractVersion) &&
      contractStartsAt(bundleContract, uploadsContractVersion);

  static String _pathOf(String route) {
    final cut = route.indexOf('?');
    return cut < 0 ? route : route.substring(0, cut);
  }

  /// Forgets claims that wait for a page when the route is not theirs any more.
  void _forgetUploadsOutside(String path) {
    final uploads = _uploads;
    if (uploads != null && _pathOf(path) != uploads.path) _uploads = null;
  }

  /// `uploads.take` of the page of [run]: the claims, once, to the page this
  /// host offered them to and only while the web session is still the one it was
  /// verified as. They are forgotten at this first ask, whether or not it is
  /// answered with them, so a retry or a later page cannot replay them.
  List<UploadClaim> _takeUploads(int run) {
    final uploads = _uploads;
    if (!_live(run) || uploads == null) {
      throw const UploadsRefused(UploadsRefusal.denied);
    }
    _uploads = null;
    _uploadsDelivered = true;
    final usableUntil = _now().add(uploadClaimMargin);
    if (uploads.claims.any((c) => !c.claimExpiresAt.isAfter(usableUntil))) {
      throw const UploadsRefused(UploadsRefusal.stale);
    }
    return uploads.claims;
  }

  /// `ctx.objects.open` for [id], in the session of [run].
  Future<void> _openObject(int run, String id) => ObjectOpener(
    hosts: () => _hosts,
    resolve: resolveObjects!,
    onOpen: (target) => _show(run, target),
  ).open(ObjectRef.unresolved(id));

  /// `ctx.objects.save` for [id], in the session of [run].
  Future<bool> _saveObject(int run, String id) async {
    if (!_live(run)) throw StateError('The module was closed');
    final saved = await saveObject!(id);
    if (!_live(run)) throw StateError('The module was closed');
    return saved;
  }

  /// `ctx.objects.saveText` for a table in the session of [run].
  Future<bool> _saveText(
    int run, {
    required String name,
    required List<int> bytes,
  }) async {
    if (!_live(run)) throw StateError('The module was closed');
    final saved = await saveText!(name: name, bytes: bytes);
    if (!_live(run)) throw StateError('The module was closed');
    return saved;
  }

  /// Shows [target] in this module: the page is told as for any route change,
  /// and the app records the step as it does for the module's own navigation.
  void _show(int run, ObjectTarget target) {
    // The lookup took time: the session, household or page it was asked in may
    // be gone, and then nothing is shown.
    if (!_live(run)) throw StateError('The module was closed');
    final path = target.moduleId == moduleId
        ? modulePath(moduleId, target.appRoute)
        : null;
    if (path == null) throw NoModuleForObject(target.route);
    _onNavigate(path, replace: false);
    unawaited(routeChanged(path).catchError((Object _) {}));
  }

  Future<void> _openLink(Uri uri) async {
    try {
      await _openExternal(uri);
    } on Object {
      // The person stays on the module; there is no one to tell.
    }
  }

  Future<void> _installNavigation(Uri base) async {
    _navigation?.dispose();
    final navigation = _navigation = ModuleWebViewNavigation(
      origin: _origin,
      controller: _controller,
      openExternal: _openExternal,
      onUnauthenticated: _handoff.reportUnauthenticated,
      ownPage: (request) =>
          _pageLoading &&
          request.isMainFrame &&
          _sameDocument(request.url, base),
      onPageFinished: (_) => _pageLoading = false,
      onLoadFailed: () => _fail('load-failed'),
    );
    await navigation.install();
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
    if (code == 'session-mismatch') {
      // Not this person's session: nothing of it may stay in the webview.
      _endedByHost = true;
      unawaited(_handoff.end().whenComplete(() => _endedByHost = false));
    } else if (_pageLoaded) {
      unawaited(_blank());
    }
    _finish(ModuleWebViewState.failed);
  }

  /// Replaces a page that never mounted, so its bundle stops running.
  Future<void> _blank() async {
    try {
      await _controller.loadHtmlString(ModuleWebViewHandoff.blankPage);
    } on Object {
      // The page is gone with the controller.
    }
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
    progress?.clear();
    _pageLoaded = false;
    _pageLoading = false;
  }

  bool _live(int run) => !_disposed && run == _run;

  void _set(ModuleWebViewState next) {
    if (_disposed || _state == next) return;
    _state = next;
    notifyListeners();
  }
}

/// Draws what [ModuleWebViewHostView] shows instead of the module until it is
/// [ModuleWebViewState.mounted]: a progress indicator while loading, or the
/// message for [state] with [retry] where [ModuleWebViewHost.retry] helps.
typedef ModuleWebViewStatusBuilder = Widget Function(
  BuildContext context,
  ModuleWebViewState state,
  String? failureCode,
  VoidCallback? retry,
);

/// A module's webview with the state of its [host] drawn over it until the
/// bundle mounted.
///
/// The webview stays in the tree throughout, so the page loads while the status
/// covers it. The status is the app's own, from its design system: this widget
/// has no copy of its own. [retry] is given only in the states
/// [ModuleWebViewHost.retry] acts on.
final class ModuleWebViewHostView extends StatelessWidget {
  /// Shows [controller]'s page, which [host] mounts a module in.
  const ModuleWebViewHostView({
    super.key,
    required this.host,
    required this.controller,
    required this.statusBuilder,
  });

  /// The host that owns [controller]'s page.
  final ModuleWebViewHost host;

  /// The webview the host mounts the module in.
  final WebViewController controller;

  /// What covers the webview until the module mounted.
  final ModuleWebViewStatusBuilder statusBuilder;

  @override
  Widget build(BuildContext context) => ListenableBuilder(
    listenable: host,
    builder: (context, _) {
      final state = host.state;
      final retryable =
          state == ModuleWebViewState.failed ||
          state == ModuleWebViewState.signInRequired;
      return Stack(
        fit: StackFit.expand,
        children: [
          WebViewWidget(controller: controller),
          if (state != ModuleWebViewState.mounted)
            statusBuilder(
              context,
              state,
              host.failureCode,
              retryable ? () => unawaited(host.retry()) : null,
            ),
        ],
      );
    },
  );
}
