import 'dart:async';

import 'package:flutter/widgets.dart';
import 'package:http/http.dart' as http;
import 'package:stube_core/stube_core.dart' hide ModuleInfo;
import 'package:stube_module/module_web_view.dart'
    show
        ModuleProgressSink,
        UiManifestClient,
        UiManifestException,
        UiManifestFailure;
import 'package:stube_module/stube_module.dart' as host;

import '../dynamic_apps.dart';
import '../modules_index.dart';
import 'native_module_context.dart';

/// Makes the compiled-in module for [session]; the mount builds every factory's module so the
/// registry can choose by id and contract range.
typedef NativeModuleFactory = host.NativeModule Function({
  required AccountSession session,
  required http.Client httpClient,
  SourceFileOpener? openSourceFile,
  VoidCallback? onSignInAgain,
});

/// Where a [NativeModuleMount] is.
enum NativeMountPhase {
  /// Not started.
  idle,

  /// Reading the manifest and the session.
  preparing,

  /// The module is built; [NativeModuleMount.buildPage] draws it.
  ready,

  /// The manifest, or the token's scopes, say the session may not use the module.
  denied,

  /// A read failed or the server's answer could not be used; "Try again" starts over.
  unavailable,

  /// The server no longer accepts the sign-in.
  signInAgain,

  /// The manifest or the session named another account or household than the app holds.
  mismatch,

  /// The app cannot host the module natively: no package, a contract it does not satisfy, or a
  /// manifest without it. The destination is the browser landing.
  browser,
}

/// One native module for one account and household (mobile-apps task 25.8, amendment A21).
///
/// It reads the manifest and `GET /api/v1/me/session` with the app's token, builds the module
/// only when both name the account and household the app holds and the registry chooses
/// [host.NativeHost], and ends with its session: sign-out, a household switch, the module turned
/// off and disposal [retire] it, and an answer that arrives after that changes nothing.
final class NativeModuleMount extends ChangeNotifier {
  /// Creates the mount for [moduleId] over [session].
  NativeModuleMount({
    required this.moduleId,
    required this.session,
    required this.httpClient,
    required this.factories,
    required this.onToast,
    required this.onAuthenticationFailure,
    this.openSourceFile,
    this.openProgress,
    this.onBadge,
    this.onConnectPhone,
  }) : expectedHouseholdId = session.tokens.household;

  /// Opens a source file while the requesting panel is current, when hosted in Hub.
  final SourceFileOpener? openSourceFile;

  /// The module this mount shows.
  final String moduleId;

  /// The account whose module it is.
  final AccountSession session;

  /// The household the session was bound to when the mount was made.
  final String? expectedHouseholdId;

  /// The transport every read uses.
  final http.Client httpClient;

  /// The compiled-in modules.
  final List<NativeModuleFactory> factories;

  /// Shows a module's toast.
  final void Function(String message, host.ToastKind kind) onToast;

  /// Ends the account once the server confirms its sign-in was revoked.
  final Future<void> Function(AccountSession session) onAuthenticationFailure;

  /// A new progress sink for this module and household, or null.
  final ModuleProgressSink? Function(String moduleId, String householdId)?
  openProgress;

  /// Takes the count the module reports on its window.
  final void Function(int? count)? onBadge;

  /// Shows how to connect a phone to [moduleId] and answers whether it did.
  final bool Function()? onConnectPhone;

  NativeMountPhase _phase = NativeMountPhase.idle;
  bool _offered = true;
  host.NativeModule? _module;
  HubNativeContext? _ctx;
  host.ThemeState _theme = const host.ThemeState(
    scheme: host.ThemeScheme.light,
    contrast: host.ThemeContrast.normal,
    reducedMotion: false,
  );
  String _locale = 'en';
  String? _pendingPath;
  int _run = 0;
  bool _retired = false;

  /// Where the mount is.
  NativeMountPhase get phase => _phase;

  /// Whether the household has the module, when [phase] is [NativeMountPhase.browser] and Hub cannot
  /// show it.
  bool get offered => _offered;

  /// The path a link asked for that the module hasn't taken, or empty.
  String get pendingPath => _pendingPath ?? '';

  /// The path the module was last asked to show or said it shows.
  String get route => _ctx?.route.path ?? '/';

  /// Whether the mount ended.
  bool get retired => _retired;

  /// Native only while the module is built and the mount is alive.
  ModuleHostMode get mode => !_retired && _phase == NativeMountPhase.ready
      ? ModuleHostMode.native
      : ModuleHostMode.browser;

  /// Whether Hub shows only the way to the browser. A dynamic app has none.
  bool get opensInBrowser =>
      _phase == NativeMountPhase.browser && !isDynamicAppPath(pendingPath);

  /// Tells the module the app's theme.
  void updateTheme(host.ThemeState theme) {
    if (_theme.scheme == theme.scheme &&
        _theme.contrast == theme.contrast &&
        _theme.reducedMotion == theme.reducedMotion) {
      return;
    }
    _theme = theme;
    _ctx?.updateTheme(theme);
  }

  /// The language the module starts in, a BCP 47 tag. A module that is built keeps its own.
  void updateLocale(String locale) => _locale = locale;

  /// Shows the module-relative [path] now, or once the module is built.
  void openRoute(String path) {
    if (_retired) return;
    final ctx = _ctx;
    if (ctx == null) {
      _pendingPath = path.isEmpty ? null : path;
      notifyListeners();
    } else {
      ctx.openRoute(path);
    }
  }

  /// The module's page, or null unless [phase] is [NativeMountPhase.ready].
  Widget? buildPage(BuildContext context) {
    final module = _module;
    final ctx = _ctx;
    if (_retired || _phase != NativeMountPhase.ready) return null;
    if (module == null || ctx == null) return null;
    return module.build(context, ctx);
  }

  /// Reads what the mount needs and builds the module. Does nothing once started or retired.
  Future<void> start() async {
    if (_retired || _phase != NativeMountPhase.idle) return;
    final run = ++_run;
    final household = expectedHouseholdId;
    if (household == null) {
      _set(NativeMountPhase.unavailable);
      return;
    }
    _set(NativeMountPhase.preparing);
    bool live() => _live(run, household);
    // A client also has to report a sign-in that ended, which leaves it without a household.
    bool reports() =>
        live() || (_open(run) && session.tokens.serverConfirmedRevocation);
    try {
      final manifest = await UiManifestClient.forSession(
        session,
        httpClient: httpClient,
        isCurrent: live,
      ).read();
      if (!live()) return;
      if (_manifestHousehold(manifest) != household) {
        _set(NativeMountPhase.mismatch);
        return;
      }
      final modules = [
        for (final make in factories)
          make(
            session: session,
            httpClient: httpClient,
            // The shell offers to sign in, or signs out an ended sign-in.
            onSignInAgain: () {
              if (_open(run)) unawaited(onAuthenticationFailure(session));
            },
            openSourceFile: openSourceFile == null
                ? null
                : (id, current) =>
                      openSourceFile!(id, () => live() && current()),
          ),
      ];
      final parsed = host.UiManifest.fromJson(manifest);
      final chosen = host.ModuleHostRegistry(modules)
          .select(parsed)
          .where((h) => h.module.id == moduleId);
      if (chosen.isEmpty) {
        _browser(offered: false);
        return;
      }
      switch (chosen.first) {
        case host.ForbiddenHost():
          _set(NativeMountPhase.denied);
          return;
        case host.BrowserHost():
        case host.WebHost():
          _browser(offered: true);
          return;
        case host.NativeHost(:final native, module: final entry):
          final api = host.sessionApiClient(
            session,
            httpClient: httpClient,
            isCurrent: reports,
            onAuthenticationFailure: (ended) async {
              if (reports()) await onAuthenticationFailure(ended);
            },
          );
          final mine = await host.readMySession(api);
          if (!live()) return;
          if (mine.kind != 'user' ||
              mine.accountId != session.record.accountId ||
              mine.householdId != household) {
            _set(NativeMountPhase.mismatch);
            return;
          }
          final ctx = HubNativeContext(
            module: host.ModuleInfo(id: moduleId, version: entry.version),
            session: HubNativeContext.sessionFrom(
              mine,
              displayName: session.record.name ?? session.record.email ?? '',
              locale: _locale,
            ),
            api: api,
            resolve: host.sessionObjectResolver(
              session,
              httpClient: httpClient,
              isCurrent: live,
              onAuthenticationFailure: onAuthenticationFailure,
            ),
            showToast: (message, kind) {
              if (live()) onToast(message, kind);
            },
            progressSink: openProgress?.call(moduleId, household),
            onBadge: (count) {
              if (live()) onBadge?.call(count);
            },
            onConnectPhone: () => live() && (onConnectPhone?.call() ?? false),
            onNavigate: () {
              if (live()) notifyListeners();
            },
            theme: _theme,
            path: _pendingPath ?? '/',
          );
          _pendingPath = null;
          _module = native;
          _ctx = ctx;
          _set(NativeMountPhase.ready);
      }
    } on UiManifestException catch (e) {
      if (!_open(run)) return;
      // The manifest client reports nothing itself; the shell has to know of a refusal.
      if (e.failure == UiManifestFailure.signInAgain) {
        unawaited(onAuthenticationFailure(session));
      }
      _set(switch (e.failure) {
        UiManifestFailure.signInAgain => NativeMountPhase.signInAgain,
        UiManifestFailure.forbidden => NativeMountPhase.denied,
        // A refused refresh clears the token's household while the read still runs.
        UiManifestFailure.superseded when session.tokens.household == null =>
          NativeMountPhase.signInAgain,
        _ => NativeMountPhase.unavailable,
      });
    } on StubeProblem catch (p) {
      if (!_open(run)) return;
      _set(switch (p.status) {
        401 => NativeMountPhase.signInAgain,
        403 => NativeMountPhase.denied,
        _ => NativeMountPhase.unavailable,
      });
    } on Object {
      if (_open(run)) _set(NativeMountPhase.unavailable);
    }
  }

  /// Ends what was built and starts over, for "Try again" and "Check again".
  Future<void> restart() async {
    if (_retired) return;
    _run++;
    _tearDown();
    _phase = NativeMountPhase.idle;
    notifyListeners();
    await start();
  }

  /// Ends the mount for good: the module's context completes `disposed` and nothing it still has
  /// in flight reaches the app.
  void retire({bool notify = true}) {
    if (_retired) return;
    _retired = true;
    _run++;
    _tearDown();
    if (notify) notifyListeners();
  }

  /// Whether this run still belongs to a mount that has not ended. A failure shows even after the
  /// token lost its household (a revoked sign-in clears it), which a success never may.
  bool _open(int run) => !_retired && run == _run;

  bool _live(int run, String household) =>
      !_retired && run == _run && session.tokens.household == household;

  static String? _manifestHousehold(Map<String, Object?> manifest) {
    final household = manifest['household'];
    return household is Map<String, Object?>
        ? household['id'] as String?
        : null;
  }

  void _browser({required bool offered}) {
    _offered = offered;
    _set(NativeMountPhase.browser);
  }

  void _set(NativeMountPhase phase) {
    if (_phase == phase) return;
    _phase = phase;
    notifyListeners();
  }

  void _tearDown() {
    _ctx?.end();
    _ctx = null;
    _module = null;
  }

  @override
  void dispose() {
    retire(notify: false);
    super.dispose();
  }
}
