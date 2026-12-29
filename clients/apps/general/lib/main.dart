import 'dart:async';

import 'package:http/http.dart' as http;
import 'package:material_ui/material_ui.dart';
import 'package:stube_core/flutter.dart';
import 'package:stube_module/module_web_view.dart';
import 'package:stube_module/platform_save_dialog.dart';
import 'package:stube_module/stube_module.dart' show SaveDialog;
import 'package:stube_ui/stube_ui.dart';

import 'app_root.dart';
import 'general_browser.dart';
import 'general_storage.dart';
import 'incoming_links.dart';
import 'modules_index.dart';
import 'shared_link.dart';
import 'sharing/share_upload.dart' show UploadFile;
import 'sharing/shared_files.dart';
import 'sharing/shared_uploads_host.dart';

/// The Stube General app (mobile-apps design D1): the shell that hosts every module, natively or as web content. Its destinations arrive with the groups that add them; it starts with an account.
void main() {
  registerFontLicenses();
  runApp(
    StubeApp(
      loadHostPage: HostPageAssets.load,
      saveDialog: const PlatformSaveDialog(),
    ),
  );
}

/// The app's root, which owns the theme and the start.
class StubeApp extends StatefulWidget {
  /// Creates the app; a test passes its own [httpClient], [openStorage], [secrets], [browser], [webviewCookies] and [openInBrowser].
  const StubeApp({
    this.httpClient,
    this.openStorage,
    this.secrets,
    this.browser,
    this.webviewCookies,
    this.openInBrowser,
    this.loadHostPage,
    this.saveDialog,
    this.debugServers,
    this.linkSource,
    this.sharedText,
    this.sharedFiles,
    this.sharedUploads,
    this.shareUpload,
    this.themeMode = ThemeMode.system,
    super.key,
  });

  /// The client every server request goes through; the app makes its own when null.
  final http.Client? httpClient;

  /// Opens the private folder; [openGeneralStorage] when null.
  final Future<AppStorage> Function()? openStorage;

  /// Where refresh tokens are kept; the platform keystore when null.
  final SecretStore? secrets;

  /// Opens the server's sign-in page; the platform's authentication browser when null.
  final BrowserAuthenticator? browser;

  /// The webview cookie store a sign-out and a household switch clear; the platform's when null.
  final WebviewCookieStore? webviewCookies;

  /// Opens a module's link in the platform browser; the external browser when null.
  final ModuleBrowserLauncher? openInBrowser;

  /// Reads the host page that lets Files run as web content; null keeps every module in the
  /// browser. [main] passes the page the app ships.
  final Future<HostPageAssets> Function()? loadHostPage;

  /// Where a hosted module saves a file the person downloads; null leaves a module's save
  /// unavailable. [main] passes the platform dialog.
  final SaveDialog? saveDialog;

  /// Whether plain-http servers on loopback are allowed; true in debug builds when null.
  final bool? debugServers;

  /// Where links from outside the app come from; the platform's private-use link when null.
  final LinkSource? linkSource;

  /// Where text another app shared arrives; the Android share intake when null.
  final SharedTextSource? sharedText;

  /// Where PDFs other apps shared arrive; the Android share intake when null.
  final SharedFilesSource? sharedFiles;

  /// The host that takes a finished share's uploads instead of the shell's own, which hands the
  /// claims to the hosted Files page; a test passes a fake.
  final SharedUploadsHost? sharedUploads;

  /// Uploads one shared file; the account's resumable uploader when null. A test passes its own.
  final UploadFile? shareUpload;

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

  late final http.Client _http = widget.httpClient ?? http.Client();
  late final SecretStore _secrets = widget.secrets ?? FlutterSecretStore();
  final IncomingLinks _links = IncomingLinks();

  @override
  void initState() {
    super.initState();
    // Registered before the app's navigator, so it hears a system route first.
    WidgetsBinding.instance.addObserver(this);
    unawaited(
      (widget.linkSource ?? const PrivateLinkChannel()).listen(_links.offer),
    );
  }

  @override
  void didChangeLocales(List<Locale>? locales) =>
      setState(() => _language = _deviceLanguage());

  /// The system never navigates this app: a link reaches it only through [IncomingLinks], which
  /// checks it, so a route the platform pushes for the same link opens nothing (task 26.1f).
  @override
  Future<bool> didPushRouteInformation(
    RouteInformation routeInformation,
  ) async => true;

  @override
  void dispose() {
    WidgetsBinding.instance.removeObserver(this);
    _links.dispose();
    super.dispose();
  }

  @override
  Widget build(BuildContext context) {
    return MaterialApp(
      title: 'Stube Hub',
      theme: StubeTheme.light(),
      darkTheme: StubeTheme.dark(),
      themeMode: widget.themeMode,
      builder: (_, child) => StubeLanguageScope(
        language: _language,
        child: child ?? const SizedBox.shrink(),
      ),
      // Whatever route the platform starts with, the app starts on its own page and has no other
      // named route.
      onGenerateInitialRoutes: (_) => [_rootRoute()],
      onGenerateRoute: (settings) => settings.name == '/' ? _rootRoute() : null,
    );
  }

  Route<void> _rootRoute() => MaterialPageRoute<void>(
    settings: const RouteSettings(name: '/'),
    builder: (_) => _root(),
  );

  Widget _root() => AppRoot(
    httpClient: _http,
    openStorage: widget.openStorage ?? openGeneralStorage,
    secrets: _secrets,
    browser: widget.browser ?? defaultGeneralBrowserAuthenticator(),
    webviewCookies: widget.webviewCookies ?? const PlatformWebviewCookieStore(),
    openInBrowser: widget.openInBrowser ?? openInPlatformBrowser,
    loadHostPage: widget.loadHostPage,
    saveDialog: widget.saveDialog,
    debugServers: widget.debugServers,
    incomingLinks: _links,
    sharedText: widget.sharedText,
    sharedFiles: widget.sharedFiles,
    sharedUploads: widget.sharedUploads,
    shareUpload: widget.shareUpload,
  );
}
