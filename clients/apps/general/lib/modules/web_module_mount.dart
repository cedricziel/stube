import 'dart:async';

import 'package:flutter/foundation.dart';
import 'package:http/http.dart' as http;
import 'package:stube_core/stube_core.dart';
import 'package:stube_module/module_web_view.dart';
import 'package:stube_module/stube_module.dart'
    show
        ObjectSaver,
        SaveDialog,
        UploadsHandoff,
        sessionContentOpener,
        sessionObjectResolver;
import 'package:webview_flutter/webview_flutter.dart';

import '../modules_index.dart';
import '../web_session_cleanup.dart';
import 'ended_page.dart';
import 'file_selection.dart';

/// Where a [WebModuleMount] stands before and after its host exists.
enum WebMountPhase {
  /// Nothing started.
  idle,

  /// Settling the last web session's cleanup and loading the host page.
  preparing,

  /// The last page is still there or its web session could not be removed, so nothing was opened.
  cleanupPending,

  /// No host could be built: the token names no household, or the host page is missing.
  unavailable,

  /// A [ModuleWebViewHost] exists; its state is [ModuleWebViewHost.state].
  hosted,
}

/// One module's web host for one account, household and web session (mobile-apps task 25.5).
///
/// The mount settles [WebSessionCleanup] before it opens a web session and loads nothing when
/// that cannot finish. It is bound to the account and household of [session] when it is made:
/// the host verifies the web session against them, and a token that moved to another household
/// ends the mount's usefulness rather than its host's. The owner calls [retire] when the account
/// signs out, the household changes, the module is turned off or the shell closes; a retired mount
/// has no host, its page is blank, nothing it still has in flight reaches the app, and it cannot
/// clear the cookie store, so a late end of an old mount cannot wipe the next sign-in's web
/// session. A retired mount is never started again: the owner makes a new one.
final class WebModuleMount extends ChangeNotifier {
  /// Creates the mount of [moduleId] for [session].
  WebModuleMount({
    required this.moduleId,
    required this.session,
    required this.httpClient,
    required this.webSession,
    required this.loadHostPage,
    required this.openLink,
    required this.onToast,
    required this.onAuthenticationFailure,
    this.openProgress,
    this.saveDialog,
    this.onConnectPhone,
    this.onOpenContact,
    this.isBusy,
  }) : expectedHouseholdId = session.tokens.household;

  /// The module's id, such as `files`.
  final String moduleId;

  /// The account the mount is for.
  final AccountSession session;

  /// The household the mount is for; null when the token names none, which mounts nothing.
  final String? expectedHouseholdId;

  /// The client every server request goes through.
  final http.Client httpClient;

  /// Settles earlier cleanup before a web session opens and clears the cookie store.
  final WebSessionCleanup webSession;

  /// Reads the host page the app ships.
  final Future<HostPageAssets> Function() loadHostPage;

  /// Opens a link the page handed to the app in the platform browser.
  final ModuleBrowserLauncher openLink;

  /// Shows a message from the module.
  final void Function(String message, ToastKind kind) onToast;

  /// Ends the account when the server confirmed it no longer accepts it.
  final Future<void> Function(AccountSession session) onAuthenticationFailure;

  /// Opens the sink one host reports its running tasks to, for [moduleId] and the household the
  /// mount is for; null (or a null answer) leaves `ctx.progress` unavailable to the page. The
  /// host closes the sink when its page ends, so every host gets its own.
  final ModuleProgressSink? Function(String moduleId, String householdId)?
  openProgress;

  /// Where `ctx.objects.save` puts a file the person chose; null answers it `unavailable`.
  final SaveDialog? saveDialog;

  /// Shows how to connect a phone to [moduleId] and answers whether it did; null leaves `ctx.openModule` unavailable.
  final bool Function()? onConnectPhone;

  /// Shows a contact at its route inside Contacts and answers whether it did.
  final bool Function(String path)? onOpenContact;

  /// Whether the module is running a task that a new page would end, such as an upload it
  /// reports through `ctx.progress`; null means it never is.
  final bool Function()? isBusy;

  WebMountPhase _phase = WebMountPhase.idle;
  ModuleWebViewHost? _host;
  ModuleWebViewHandoff? _handoff;
  WebViewController? _controller;
  void Function()? _endFileSelection;
  HostTheme _theme = const HostTheme();
  String? _locale;
  final _routes = <String>['/'];
  String? _pendingRoute;
  UploadsHandoff? _pendingUploads;
  int _run = 0;
  bool _retired = false;

  /// Whether the owner ended this mount.
  bool get retired => _retired;

  /// Where the mount stands.
  WebMountPhase get phase => _phase;

  /// The host, once [phase] is [WebMountPhase.hosted].
  ModuleWebViewHost? get host => _host;

  /// The webview the host mounts the module in.
  WebViewController? get controller => _controller;

  /// What the app runs the module as right now: web only while its bundle is mounted.
  ModuleHostMode get mode =>
      !_retired && _host?.state == ModuleWebViewState.mounted
      ? ModuleHostMode.web
      : ModuleHostMode.browser;

  /// Whether the module has no page that Hub can show, only the way to the browser.
  bool get opensInBrowser => switch (_host?.state) {
    ModuleWebViewState.noBundle || ModuleWebViewState.needsNewerApp => true,
    _ => false,
  };

  /// The module route that shows, or that shows as soon as the page is there.
  String get route => _routes.last;

  /// Whether Back can return to an earlier module route.
  bool get canGoBack =>
      !_retired &&
      _host?.state == ModuleWebViewState.mounted &&
      _routes.length > 1;

  /// The app's theme; the host follows it.
  void updateTheme(HostTheme theme) {
    if (theme.scheme == _theme.scheme &&
        theme.contrast == _theme.contrast &&
        theme.reducedMotion == _theme.reducedMotion &&
        theme.textScale == _theme.textScale) {
      return;
    }
    _theme = theme;
    final host = _host;
    if (host != null && !_retired) unawaited(host.updateTheme(theme));
  }

  /// The language the module's next page starts in, a BCP 47 tag. An open page keeps its own.
  void updateLocale(String locale) {
    _locale = locale;
    _host?.locale = locale;
  }

  /// Opens the module once: settle, load the host page, build the host and start its handoff.
  Future<void> start() async {
    if (_retired || _phase != WebMountPhase.idle) return;
    final run = ++_run;
    final household = expectedHouseholdId;
    if (household == null) {
      _set(WebMountPhase.unavailable);
      return;
    }
    _set(WebMountPhase.preparing);
    var settled = false;
    try {
      settled = await webSession.settle();
    } on Object {
      settled = false;
    }
    if (!_live(run)) return;
    if (!settled) {
      _set(WebMountPhase.cleanupPending);
      return;
    }
    HostPageAssets assets;
    try {
      assets = await loadHostPage();
    } on Object {
      if (_live(run)) _set(WebMountPhase.unavailable);
      return;
    }
    if (!_live(run)) return;
    if (session.tokens.household != household) {
      _set(WebMountPhase.unavailable);
      return;
    }
    _build(run, household, assets);
  }

  /// Starts over after a state the host cannot retry itself (cleanup pending, unavailable, denied
  /// or ended): a new webview, a new handoff and a new host, on the route the person was on.
  Future<void> restart() async {
    if (_retired) return;
    _run++;
    _tearDownHost();
    _phase = WebMountPhase.idle;
    notifyListeners();
    await start();
  }

  /// Tries again after the host failed or the web session ended: settle first, then ask the host
  /// for a new handoff code, manifest and page.
  Future<void> retry() async {
    final host = _host;
    if (_retired || host == null) return;
    final run = _run;
    var settled = false;
    try {
      settled = await webSession.settle();
    } on Object {
      settled = false;
    }
    if (!_live(run) || !identical(host, _host)) return;
    if (!settled) {
      _run++;
      _tearDownHost();
      _set(WebMountPhase.cleanupPending);
      return;
    }
    await host.retry();
  }

  /// Ask a retained page to recheck access when it becomes visible again.
  Future<void> refreshRoute() async {
    final host = _host;
    if (!_retired && host != null && host.state == ModuleWebViewState.mounted) {
      await _sendRoute(host, _routes.last);
    }
  }

  /// Shows the module-relative [path] as a step after the route the person is on, so Back returns
  /// to it.
  ///
  /// A page still opening receives the link once its verified bridge is ready. A new host
  /// starts on the last recorded route. A page that could not open tries again, because a person
  /// asked for it anew. Does nothing for a retired mount.
  Future<void> openRoute(String path) async {
    if (_retired) return;
    if (_routes.last != path) _routes.add(path);
    notifyListeners();
    final host = _host;
    if (host == null) {
      if (_phase == WebMountPhase.cleanupPending ||
          _phase == WebMountPhase.unavailable) {
        unawaited(restart());
      }
      return;
    }
    if (host.state == ModuleWebViewState.failed) {
      // The next page starts on the host's route.
      await _sendRoute(host, path);
      unawaited(retry());
      return;
    }
    if (host.state != ModuleWebViewState.mounted) {
      _pendingRoute = path;
      return;
    }
    await _sendRoute(host, path);
  }

  /// Opens the module at the handoff's route and gives that page its completed uploads, once
  /// (web contract 1.3.0). False, with nothing shown and nothing kept, when the mount is not for
  /// this account, household and module, or when the page is busy: a running task, or a
  /// `ctx.window` close guard that says the person should stay. A busy page is never replaced,
  /// so an upload that is going on in it is not lost; the same claims may be offered again.
  ///
  /// A page that is showing is replaced by a new one, because only a new page is given claims;
  /// a mount that has not opened yet opens on the route with them.
  Future<bool> offerUploads(UploadsHandoff handoff) async {
    if (_retired ||
        handoff.moduleId != moduleId ||
        handoff.accountId != session.record.accountId ||
        handoff.householdId != expectedHouseholdId ||
        session.tokens.household != expectedHouseholdId ||
        handoff.claims.isEmpty) {
      return false;
    }
    final host = _host;
    if (host != null && host.state == ModuleWebViewState.mounted) {
      if (isBusy?.call() ?? false) return false;
      final run = _run;
      bool mayLeave;
      try {
        mayLeave = await host.requestClose();
      } on Object {
        mayLeave = false;
      }
      if (!mayLeave ||
          !_live(run) ||
          !identical(host, _host) ||
          (isBusy?.call() ?? false)) {
        return false;
      }
    }
    _pendingUploads = handoff;
    if (_routes.last != handoff.path) _routes.add(handoff.path);
    if (host == null &&
        (_phase == WebMountPhase.idle || _phase == WebMountPhase.preparing)) {
      // The page that is about to open takes them.
      notifyListeners();
      return true;
    }
    await restart();
    final shown = !_retired && _phase == WebMountPhase.hosted;
    if (!shown) _pendingUploads = null;
    return shown;
  }

  Future<void> _sendRoute(ModuleWebViewHost host, String path) async {
    try {
      await host.routeChanged(path);
    } on Object {
      // The page keeps its place; the recorded step is where a retry opens.
    }
  }

  /// Goes back to the module route before the current one; false when there is none.
  Future<bool> goBack() async {
    final host = _host;
    if (!canGoBack || host == null) return false;
    _routes.removeLast();
    notifyListeners();
    await host.routeChanged(_routes.last);
    return true;
  }

  /// Ends the mount: drops the host and the handoff, blanks the page and refuses everything that
  /// is still in flight. It does not clear the cookie store; sign-out and a household switch do,
  /// through [WebSessionCleanup].
  void retire({bool notify = true}) {
    if (_retired) return;
    _retired = true;
    _run++;
    _tearDownHost();
    if (notify) notifyListeners();
  }

  bool _live(int run) => !_retired && run == _run;

  void _set(WebMountPhase phase) {
    if (_phase == phase) return;
    _phase = phase;
    notifyListeners();
  }

  void _build(int run, String household, HostPageAssets assets) {
    final controller = WebViewController();
    final handoff = ModuleWebViewHandoff(
      origin: session.server.origin,
      codes: WebviewHandoffClient(
        session: session,
        httpClient: httpClient,
        isCurrent: () => _live(run),
        onAuthenticationFailure: (session) async {
          if (_live(run)) await onAuthenticationFailure(session);
        },
      ),
      controller: controller,
      cookies: _MountCookies(webSession, () => _live(run)),
    );
    bool current() => _live(run) && session.tokens.household == household;
    Future<void> endAccount(AccountSession ended) async {
      if (_live(run)) await onAuthenticationFailure(ended);
    }

    final resolve = sessionObjectResolver(
      session,
      httpClient: httpClient,
      isCurrent: () => _live(run),
      onAuthenticationFailure: endAccount,
    );
    Future<Stream<List<int>>> Function(String) opener(
      String Function(String id) path,
    ) => sessionContentOpener(
      session,
      httpClient: httpClient,
      isCurrent: current,
      onAuthenticationFailure: endAccount,
      path: path,
    );
    final dialog = saveDialog;
    final saver = dialog == null
        ? null
        : ObjectSaver(
            resolve: resolve,
            openContent: opener((id) => '/api/files/v1/files/$id/content'),
            openArchive: opener((id) => '/api/files/v1/folders/$id/archive'),
            openContacts: opener((id) => '/api/contacts/v1/books/$id/export'),
            openCalendar: opener(
              (id) => '/api/calendar/v1/calendars/$id/export',
            ),
            dialog: dialog,
            isCurrent: current,
          );
    final canSaveText =
        saver != null &&
        (defaultTargetPlatform == TargetPlatform.iOS ||
            defaultTargetPlatform == TargetPlatform.android);
    final host = ModuleWebViewHost(
      moduleId: moduleId,
      expectedAccountId: session.record.accountId,
      expectedHouseholdId: household,
      origin: session.server.origin,
      controller: controller,
      handoff: handoff,
      readManifest: UiManifestClient.forSession(
        session,
        httpClient: httpClient,
        isCurrent: () => _live(run),
      ).read,
      assets: assets,
      theme: _theme,
      locale: _locale,
      route: _routes.last,
      onNavigate: (path, {required replace}) => _navigated(run, path, replace),
      openExternal: (uri) async {
        if (!_live(run)) return;
        try {
          await openLink(uri);
        } on Object {
          // A browser that cannot open a link leaves the page where it was.
        }
      },
      onToast: (message, kind) {
        if (_live(run)) onToast(message, kind);
      },
      openModule: (id, path) {
        // A contact and the phone setup are all that a hosted module may open outside its page.
        if (id == 'contacts') {
          return _live(run) &&
              path != null &&
              (onOpenContact?.call(path) ?? false);
        }
        final connect = onConnectPhone;
        if (connect == null ||
            !_live(run) ||
            id != 'system:settings' ||
            path != '/app-passwords?connect=$moduleId') {
          return false;
        }
        return connect();
      },
      resolveObjects: resolve,
      saveObject: saver?.save,
      saveText: canSaveText ? saver.saveTextBytes : null,
      folderArchives: saver?.openArchive != null,
      progress: openProgress?.call(moduleId, household),
      uploads: _pendingUploads,
    );
    _pendingUploads = null;
    _endFileSelection = attachFileSelection(
      controller,
      FileSelection(
        isCurrent: () =>
            _live(run) &&
            identical(_host, host) &&
            host.state == ModuleWebViewState.mounted &&
            session.tokens.household == household,
      ),
    );
    _controller = controller;
    _handoff = handoff;
    _host = host..addListener(_hostChanged);
    _phase = WebMountPhase.hosted;
    notifyListeners();
    unawaited(host.open());
  }

  void _hostChanged() {
    if (_retired) return;
    final host = _host;
    final path = _pendingRoute;
    if (path != null &&
        host != null &&
        host.state == ModuleWebViewState.mounted) {
      _pendingRoute = null;
      unawaited(_sendRoute(host, path));
    }
    notifyListeners();
  }

  void _navigated(int run, String path, bool replace) {
    if (!_live(run)) return;
    if (replace) {
      _routes.removeLast();
      // Back to the route before is a step back, so a view that closed leaves nothing behind.
      if (_routes.lastOrNull != path) _routes.add(path);
    } else if (_routes.last != path) {
      _routes.add(path);
    }
    notifyListeners();
  }

  void _tearDownHost() {
    final host = _host;
    final handoff = _handoff;
    final controller = _controller;
    _pendingRoute = null;
    _host = null;
    _handoff = null;
    _controller = null;
    _endFileSelection?.call();
    _endFileSelection = null;
    host
      ?..removeListener(_hostChanged)
      ..dispose();
    handoff?.dispose();
    if (controller != null) webSession.closing(EndedPage(controller).end);
  }
}

/// The cookie store as the mount's handoff sees it: a clear goes through [WebSessionCleanup], one
/// at a time and in order after a sign-out or switch clear, and does nothing once the mount ended.
final class _MountCookies implements WebviewCookieStore {
  const _MountCookies(this._cleanup, this._current);

  final WebSessionCleanup _cleanup;
  final bool Function() _current;

  @override
  Future<void> clear() async {
    if (_current()) await _cleanup.clear();
  }
}
