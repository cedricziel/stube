import 'dart:io';

import 'package:flutter/foundation.dart'
    show TargetPlatform, defaultTargetPlatform, visibleForTesting;
import 'package:http/http.dart' as http;
import 'package:material_ui/material_ui.dart';
import 'package:stube_core/flutter.dart';
import 'package:stube_core/stube_core.dart';
import 'package:stube_ui/stube_ui.dart';

import 'app_root.dart';
import 'app_storage.dart';
import 'background_main.dart' show runBackgroundBackup;
import 'backup/background_tasks.dart' show BackgroundTasks;
import 'backup/backup_enrollment.dart' show OpenBackupLedger;
import 'backup/native_uploads.dart' show NativeUploads;
import 'import/import_composition.dart' show ImportSessionStamp;
import 'import/import_queue_file.dart' show OpenImportQueue;
import 'import/share_import_setup.dart' show ShareImportSetup, shareImportFor;
import 'import/share_snapshot_setup.dart'
    show ShareSnapshotSetup, shareSnapshotFor;
import 'photos_backup_composition.dart' show PhotosBackup;
import 'photos_backup_onboarding.dart' show PhotosBackupOnboardingPorts;
import 'photos_browser_authenticator.dart';
import 'sign_out_import_hook.dart' show SignOutRuns;

const _photosDefaultLocale = Locale('en', 'US');
const _photosSupportedLocales = <Locale>[
  _photosDefaultLocale,
  Locale('fr', 'FR'),
];

/// The Stube Photos app (mobile-apps design D1): backups from the device library and the household's photos.
void main() => startPhotos(defaultTargetPlatform, runApp);

/// The Dart entry of the headless engine the iPhone starts for a background task while no window exists
/// (`BackgroundEngineHost` in `ios/Runner/BackgroundTasks.swift`). It lives here, where the program
/// always has it; the annotation keeps it in a release build.
@pragma('vm:entry-point')
Future<void> backgroundBackupMain() => runBackgroundBackup();

/// Starts the app on [platform], handing the root widget to [run]. The Flutter binding is made
/// first: arming the share intake listens on a platform channel, which needs it.
@visibleForTesting
void startPhotos(TargetPlatform platform, void Function(Widget app) run) {
  WidgetsFlutterBinding.ensureInitialized();
  registerFontLicenses();
  run(
    StubeApp(
      shareImport: shareImportFor(platform),
      shareSnapshot: shareSnapshotFor(platform),
    ),
  );
}

/// The app's root, which owns the theme and the start.
class StubeApp extends StatefulWidget {
  /// Creates the app; a test passes its own [httpClient], [openStorage] and [secrets].
  const StubeApp({
    this.httpClient,
    this.openStorage,
    this.secrets,
    this.lockTimeout,
    this.createSessions,
    this.createSessionsWithHooks,
    this.browser,
    this.openInBrowser,
    this.debugServers,
    this.selectionLog,
    this.selectionWrite,
    this.selectionRead,
    this.selectionAfterWrite,
    this.signOutRuns,
    this.storedServerGone,
    this.now,
    this.libraryContentBuilder,
    this.countNewAlbums = true,
    this.openBackupLedger,
    this.openPillLedger,
    this.backupBuilder,
    this.openImportQueue,
    this.importStamp,
    this.bindingRetryEvery = const Duration(seconds: 20),
    this.bindingRetryLongest = const Duration(minutes: 5),
    this.shareImport,
    this.shareSnapshot,
    this.backupOnboarding,
    this.nativeUploads,
    this.backgroundTasks,
    this.themeMode = ThemeMode.system,
    this.navigatorObservers = const <NavigatorObserver>[],
    super.key,
  });

  /// See [AppRoot.nativeUploads].
  final NativeUploads? nativeUploads;

  /// See [AppRoot.backgroundTasks].
  final BackgroundTasks? backgroundTasks;

  /// The client every server request goes through; the app makes its own when null.
  final http.Client? httpClient;

  /// Opens the private folder; [openPhotosStorage] when null.
  final Future<AppStorage> Function()? openStorage;

  /// Where refresh tokens are kept; the platform keystore when null.
  final SecretStore? secrets;

  /// How long a start waits for another task's lock; the account defaults when null.
  final Duration? lockTimeout;

  /// Builds the account sessions over a granted folder; a test passes one that records calls.
  final AccountSessions Function(Directory base)? createSessions;

  /// Like [createSessions], handed the app's sign-out hooks; a test builds its sessions with them.
  final AccountSessions Function(Directory base, AccountSignOutHooks hooks)?
  createSessionsWithHooks;

  /// Opens the server's sign-in page; the platform's authentication browser when null.
  final BrowserAuthenticator? browser;

  /// Opens a pasted invitation in the person's browser; the platform's browser when null.
  final Future<bool> Function(Uri url)? openInBrowser;

  /// Watches the app's routes; a test passes one to see when a route is removed.
  final List<NavigatorObserver> navigatorObservers;

  /// Whether plain-http servers on loopback are allowed; true in debug builds when null.
  final bool? debugServers;

  /// Takes the code of a stored selection that could not be used; the log when null.
  final void Function(String code)? selectionLog;

  /// Writes the selection file; a test passes one that fails. The atomic writer when null.
  final Future<void> Function(File file, String contents)? selectionWrite;

  /// Reads the selection file; a test can fail one read and then recover.
  final Future<String> Function(File file)? selectionRead;

  /// Runs after a selection write has released its cross-instance transaction lock.
  @visibleForTesting
  final Future<void> Function(File file, String contents)? selectionAfterWrite;

  /// The sign-out runs the app's sign-out hook looks up, for a test that carries out a sign-out
  /// by hand; the app makes its own when null.
  @visibleForTesting
  final SignOutRuns? signOutRuns;

  /// Whether the saved server at an origin should read as gone, for a test; the registry's own
  /// list when null.
  @visibleForTesting
  final bool Function(Uri origin)? storedServerGone;

  /// Clock used by session-scoped owner album retry deadlines.
  final DateTime Function()? now;

  /// Whether the Albums tab counts albums with something new. Tests that time the token
  /// requests of something else turn it off.
  final bool countNewAlbums;

  /// Optional signed-in Library content; production leaves it unset until loaded content exists.
  final Widget Function(AccountSession session)? libraryContentBuilder;

  /// Opens the backup ledger file of an account; none means `openExistingBackupLedger`, which
  /// opens an existing ledger and never creates one. Tests inject their own.
  final OpenBackupLedger? openBackupLedger;

  /// How the backup pill reads the ledger; see [AppRoot.openPillLedger].
  final OpenBackupLedger? openPillLedger;

  /// See [AppRoot.backupBuilder]; none in production.
  final PhotosBackup Function(
    AccountSession session,
    bool Function() isCurrent,
  )?
  backupBuilder;

  /// Opens the import queue file of an account; none means `openExistingImportQueue`, which
  /// opens an existing queue and never creates one. Tests inject their own.
  final OpenImportQueue? openImportQueue;

  /// A test's import binding for a session; none (production) means the app's own, made from the
  /// session's live token (`ImportBinding`).
  final ImportSessionStamp? Function(AccountSession session)? importStamp;

  /// How often a session with no household asks for its token again.
  final Duration bindingRetryEvery;

  /// The longest wait between two asks for the token (see [AppRoot.bindingRetryLongest]).
  final Duration bindingRetryLongest;

  /// Arms the share intake; none (production) means nothing is constructed or listened to and
  /// the app is no share target.
  final ShareImportSetup? shareImport;

  /// Arms the App Group snapshot the iPhone Share extension reads; none (production off iOS)
  /// means the app writes none.
  final ShareSnapshotSetup? shareSnapshot;

  /// What the backup onboarding flow calls; none means the flow is not offered (production until
  /// device registration and the first run exist).
  final PhotosBackupOnboardingPorts? backupOnboarding;

  /// Which theme to show; a test pins one.
  final ThemeMode themeMode;

  @override
  State<StubeApp> createState() => _StubeAppState();
}

class _StubeAppState extends State<StubeApp> with WidgetsBindingObserver {
  StubeLanguage _language = _deviceLanguage();

  static StubeLanguage _deviceLanguage() => StubeLanguage.ofDevice(
    WidgetsBinding.instance.platformDispatcher.locales,
  );

  @override
  void initState() {
    super.initState();
    WidgetsBinding.instance.addObserver(this);
  }

  @override
  void dispose() {
    WidgetsBinding.instance.removeObserver(this);
    super.dispose();
  }

  @override
  void didChangeLocales(List<Locale>? locales) =>
      setState(() => _language = _deviceLanguage());

  late final http.Client _http = widget.httpClient ?? http.Client();
  late final SecretStore _secrets = widget.secrets ?? FlutterSecretStore();

  @override
  Widget build(BuildContext context) {
    return MaterialApp(
      title: 'Stube Photos',
      theme: StubeTheme.light(),
      darkTheme: StubeTheme.dark(),
      themeMode: widget.themeMode,
      navigatorObservers: widget.navigatorObservers,
      builder: (_, child) => StubeLanguageScope(
        language: _language,
        child: child ?? const SizedBox.shrink(),
      ),
      localizationsDelegates: GlobalMaterialLocalizations.delegates,
      supportedLocales: _photosSupportedLocales,
      localeResolutionCallback: (locale, supportedLocales) {
        if (locale != null) {
          for (final supported in supportedLocales) {
            if (supported == locale) return supported;
          }
          for (final supported in supportedLocales) {
            if (supported.languageCode == locale.languageCode) {
              return supported;
            }
          }
        }
        return _photosDefaultLocale;
      },
      home: AppRoot(
        httpClient: _http,
        openStorage: widget.openStorage ?? openPhotosStorage,
        secrets: _secrets,
        lockTimeout: widget.lockTimeout,
        createSessions: widget.createSessions,
        createSessionsWithHooks: widget.createSessionsWithHooks,
        browser: widget.browser ?? defaultPhotosBrowserAuthenticator(),
        openInBrowser: widget.openInBrowser ?? openInPlatformBrowser,
        debugServers: widget.debugServers,
        selectionLog: widget.selectionLog,
        selectionWrite: widget.selectionWrite,
        selectionRead: widget.selectionRead,
        selectionAfterWrite: widget.selectionAfterWrite,
        signOutRuns: widget.signOutRuns,
        storedServerGone: widget.storedServerGone,
        now: widget.now,
        libraryContentBuilder: widget.libraryContentBuilder,
        countNewAlbums: widget.countNewAlbums,
        openBackupLedger: widget.openBackupLedger,
        openPillLedger: widget.openPillLedger,
        backupBuilder: widget.backupBuilder,
        openImportQueue: widget.openImportQueue,
        importStamp: widget.importStamp,
        bindingRetryEvery: widget.bindingRetryEvery,
        bindingRetryLongest: widget.bindingRetryLongest,
        shareImport: widget.shareImport,
        shareSnapshot: widget.shareSnapshot,
        backupOnboarding: widget.backupOnboarding,
        nativeUploads: widget.nativeUploads,
        backgroundTasks: widget.backgroundTasks,
      ),
    );
  }
}
