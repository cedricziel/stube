import 'dart:async';

import 'package:stube_module/module_web_view.dart' show ModuleProgressSink;
import 'package:stube_module/stube_module.dart' as host;

/// What the General app gives a native module (mobile-apps design D9, amendment A21).
///
/// It supplies what the app can say truthfully: the session `GET /api/v1/me/session` reported, an
/// authenticated client for the household, the app's theme, toasts and progress rows, and the
/// end of the mount. A member the app cannot honor yet refuses with an [UnsupportedError] instead
/// of doing nothing; the window's title and close are advisory hints the app ignores, and its
/// badge is a count the app may show on the module's destination.
final class HubNativeContext implements host.NativeModuleContext {
  /// Creates the context for one mount.
  HubNativeContext({
    required this.module,
    required this.session,
    required this.api,
    required this.resolve,
    required this.showToast,
    required this.progressSink,
    required this.theme,
    this.onBadge,
    this.onConnectPhone,
    this.onNavigate,
    String path = '/',
  }) : _route = host.ModuleRoute(path: path);

  @override
  final host.ModuleInfo module;

  @override
  final host.SessionInfo session;

  @override
  final host.StubeClient api;

  /// Resolves object ids through the session, as `objects.resolve` does.
  final Future<List<host.ObjectRef>> Function(List<String> ids) resolve;

  /// Shows a message as the app's toast.
  final void Function(String message, host.ToastKind kind) showToast;

  /// Takes the count the module sets on its window, or null when the app shows none.
  final void Function(int? count)? onBadge;

  /// Shows how to connect a phone to the module and answers whether it did, or null when the app
  /// has no such page.
  final bool Function()? onConnectPhone;

  /// Hears that the module moved to another page, which is now [route].
  final void Function()? onNavigate;

  /// Where `progress` rows go, or null when the app shows none.
  final ModuleProgressSink? progressSink;

  final _disposed = Completer<void>();
  final _themes = StreamController<host.ThemeState>.broadcast();
  final _routes = StreamController<host.ModuleRoute>.broadcast();
  host.ModuleRoute _route;

  /// Builds the session a module sees from what `GET /api/v1/me/session` reported.
  static host.SessionInfo sessionFrom(
    host.MySession mine, {
    required String displayName,
    required String locale,
  }) => host.SessionInfo(
    kind: mine.kind == 'link' ? host.SessionKind.link : host.SessionKind.user,
    accountId: mine.accountId,
    householdId: mine.householdId,
    role: mine.role,
    displayName: displayName,
    locale: locale,
    timeZone: DateTime.now().timeZoneName,
    scopes: mine.scopes,
  );

  /// Whether the mount ended.
  bool get ended => _disposed.isCompleted;

  /// Tells the module the app's theme changed.
  void updateTheme(host.ThemeState theme) {
    if (ended) return;
    this.theme = theme;
    _themes.add(theme);
  }

  /// Asks the module to show [path], also when it is the path it showed last.
  void openRoute(String path) {
    if (ended) return;
    _routes.add(_route = host.ModuleRoute(path: path));
  }

  /// Ends the mount: `disposed` completes and nothing more is delivered.
  void end() {
    if (ended) return;
    _disposed.complete();
    unawaited(_themes.close());
    unawaited(_routes.close());
    progressSink?.close();
  }

  @override
  String get contractVersion => host.webContractVersion;

  @override
  String get basePath => '/app/${module.id}';

  @override
  host.ThemeState theme;

  @override
  Stream<host.ThemeState> get themeChanges => _themes.stream;

  @override
  host.EventAccess get events => const _NoEvents();

  @override
  host.ObjectAccess get objects => _Objects(resolve);

  @override
  host.DragAndDrop get dnd => const _NoDrag();

  @override
  host.BackgroundControl get background => const _NoBackground();

  @override
  void progress(String taskId, host.TaskProgress? state) {
    if (!ended) progressSink?.report(taskId, state);
  }

  @override
  void toast(String message, {host.ToastOptions? options}) {
    if (ended) return;
    showToast(message, options?.kind ?? host.ToastKind.info);
  }

  @override
  Future<void> openModule(String moduleId, {String? path}) async {
    // The one place outside its own page that a module may open.
    if (!ended &&
        moduleId == 'system:settings' &&
        path == '/app-passwords?connect=${module.id}' &&
        (onConnectPhone?.call() ?? false)) {
      return;
    }
    throw UnsupportedError('Hub cannot open this from a module yet');
  }

  @override
  Future<void> get disposed => _disposed.future;

  @override
  host.WindowHandle get window => _Window(module.id, (count) {
    if (!_disposed.isCompleted) onBadge?.call(count);
  });

  @override
  host.ModuleRoute get route => _route;

  @override
  Stream<host.ModuleRoute> get routeChanges => _routes.stream;

  @override
  void navigate(String path, {bool replace = false}) {
    if (ended || path == _route.path) return;
    // The module already shows the page, so `routeChanges` stays quiet.
    _route = host.ModuleRoute(path: path);
    onNavigate?.call();
  }

  @override
  host.ModuleIntent? get intent => null;
}

/// The live-event stream is not shipped (task 25.3), so a module hears nothing.
final class _NoEvents implements host.EventAccess {
  const _NoEvents();

  @override
  Stream<host.CollectionEvent> subscribe(Iterable<String> collections) =>
      const Stream.empty();
}

final class _Objects implements host.ObjectAccess {
  const _Objects(this._resolve);

  final Future<List<host.ObjectRef>> Function(List<String> ids) _resolve;

  @override
  Future<List<host.ObjectRef>> resolve(List<String> ids) => _resolve(ids);

  @override
  Future<void> open(host.ObjectRef ref, {String? mime}) => Future.error(
    UnsupportedError('Hub cannot open an object from a module yet'),
  );

  @override
  Future<host.SaveResult> save(host.ObjectRef ref) =>
      Future.error(UnsupportedError('Hub cannot save an object for a module'));
}

final class _NoDrag implements host.DragAndDrop {
  const _NoDrag();

  @override
  bool get pointerDrag => false;

  @override
  void offer(List<host.ObjectRef> items) =>
      throw UnsupportedError('Send to… is not available in Hub yet');
}

final class _NoBackground implements host.BackgroundControl {
  const _NoBackground();

  @override
  Future<void> start(String surfaceId, {Object? input}) => Future.error(
    UnsupportedError('Hub runs no background surfaces for modules yet'),
  );

  @override
  void stop(String surfaceId) {}

  @override
  bool running(String surfaceId) => false;
}

final class _Window implements host.WindowHandle {
  const _Window(this.id, this._onBadge);

  final void Function(int? count) _onBadge;

  @override
  final String id;

  @override
  String get presentation => 'fullscreen';

  @override
  void setTitle(String title) {}

  @override
  void setBadge(int? count) => _onBadge(count);

  @override
  void close() {}

  @override
  host.Unsubscribe onBeforeClose(Future<bool> Function() guard) => () {};
}
