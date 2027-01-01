import 'dart:async';
import 'dart:io';

import 'package:flutter/foundation.dart' show kDebugMode, debugPrint;
import 'package:http/http.dart' as http;
import 'package:material_ui/material_ui.dart';
import 'package:stube_core/flutter.dart';
import 'package:stube_core/stube_core.dart';
import 'package:stube_module/module_web_view.dart'
    show HostPageAssets, WebviewCookieStore;
import 'package:stube_module/stube_module.dart' show SaveDialog;
import 'package:stube_ui/stube_ui.dart';

import 'copy_address_button.dart';
import 'files_place.dart' show endFilesPlace;
import 'guest_page.dart';
import 'incoming_links.dart';
import 'modules/held_form.dart';
import 'modules/module_shell.dart';
import 'modules/native_modules.dart';
import 'modules_index.dart';
import 'shared_link.dart';
import 'sharing/share_upload.dart' show UploadFile;
import 'sharing/shared_files.dart';
import 'sharing/shared_uploads_host.dart';
import 'texts/hub_texts.dart';
import 'watch_direct.dart' show endWatchDirect;
import 'watch_shopping.dart';
import 'web_session_cleanup.dart';

/// What General asks the server for when it signs in: its own callback and the scopes of
/// the modules it hosts.
const generalOAuthApp = OAuthApp(
  redirect: 'dev.stube.general.auth:/oauth/callback',
  modules: [
    'files',
    'photos',
    'music',
    'tasks',
    'tables',
    'workflows',
    'calendar',
    'contacts',
  ],
  refreshesModules: true,
);

/// A fresh sign-in confirms one household action, so it asks for no module scopes.
final _stepUpOAuthApp = OAuthApp(
  redirect: generalOAuthApp.redirect,
  modules: const [],
);

sealed class _Page {
  const _Page();
}

class _Opening extends _Page {
  const _Opening();
}

class _TryAgain extends _Page {
  const _TryAgain(this.message);
  final String message;
}

class _Connect extends _Page {
  const _Connect({this.back, this.firstLaunch = false});

  /// Nothing is set up on this phone, so the app says what it is first.
  final bool firstLaunch;

  /// The server whose sign-in the person came from, when there is one to go back to.
  final Server? back;
}

class _SignIn extends _Page {
  const _SignIn(this.server, {this.notice});
  final Server server;
  final String? notice;
}

class _SignedIn extends _Page {
  const _SignedIn(this.session);
  final AccountSession session;
}

class _Services {
  const _Services(this.registry, this.sessions, this.directories);
  final ServerRegistry registry;
  final AccountSessions sessions;
  final AccountDirectories directories;
}

/// General's start: opens the app's folder, restores its accounts and shows the page that fits
/// (mobile-apps group 40). It deletes nothing to resolve a state and shows nothing a session and
/// the server did not return.
class AppRoot extends StatefulWidget {
  /// Creates the root; a test passes its own client, storage, keystore and browser.
  const AppRoot({
    required this.httpClient,
    required this.openStorage,
    required this.secrets,
    required this.browser,
    required this.webviewCookies,
    this.openInBrowser = openInPlatformBrowser,
    this.loadHostPage,
    this.saveDialog,
    this.debugServers,
    this.incomingLinks,
    this.sharedText,
    this.sharedFiles,
    this.sharedUploads,
    this.shareUpload,
    super.key,
  });

  /// Links from outside the app that the signed-in shell opens; none when null.
  final IncomingLinks? incomingLinks;

  /// The client every server request goes through.
  final http.Client httpClient;

  /// Opens the private folder and keeps it out of backups.
  final Future<AppStorage> Function() openStorage;

  /// Where refresh tokens are kept.
  final SecretStore secrets;

  /// Opens the server's sign-in page.
  final BrowserAuthenticator browser;

  /// The webview cookie store a sign-out and a household switch clear; a test passes a fake.
  final WebviewCookieStore webviewCookies;

  /// Opens a module's link in the platform browser.
  final ModuleBrowserLauncher openInBrowser;

  /// Reads the host page that lets Files run as web content; null keeps every module in the
  /// browser.
  final Future<HostPageAssets> Function()? loadHostPage;

  /// Where a hosted module saves a downloaded file; null leaves its save unavailable.
  final SaveDialog? saveDialog;

  /// Whether plain-http servers on loopback are allowed; true in debug builds when null.
  final bool? debugServers;

  /// Where text another app shared to Hub arrives; the Android share intake when null.
  final SharedTextSource? sharedText;

  /// Where PDFs other apps shared arrive; the Android share intake when null.
  final SharedFilesSource? sharedFiles;

  /// The host that takes a finished share's uploads instead of the shell's own, which needs
  /// [loadHostPage]; with neither, a shared file is dropped unread (mobile-apps 26.2).
  final SharedUploadsHost? sharedUploads;

  /// Uploads one shared file; the account's resumable uploader when null. A test passes its own.
  final UploadFile? shareUpload;

  @override
  State<AppRoot> createState() => _AppRootState();
}

class _AppRootState extends State<AppRoot> with WidgetsBindingObserver {
  _Page _page = const _Opening();
  AppStorage? _storage;
  _Services? _services;
  int _run = 0;
  int _choice = 0;
  bool _keeping = false;

  late final SharedTextSource _shared =
      widget.sharedText ?? PlatformSharedText();
  final SharedLinkInbox _inbox = SharedLinkInbox();

  // Outlives the signed-in shell, which signing in again replaces.
  final _heldTasks = HeldForm();
  final _heldTables = HeldForm();
  late final _heldForms = [_heldTasks, _heldTables];
  late final SharedFilesSource _files =
      widget.sharedFiles ?? PlatformSharedFiles();
  late final SharedFilesInbox _filesInbox = SharedFilesInbox(
    hasHost: () => widget.sharedUploads != null || widget.loadHostPage != null,
  );
  StreamSubscription<void>? _arrivals;
  StreamSubscription<void>? _fileArrivals;

  /// What the pages say while nobody is signed in.
  HubTexts get _says => HubTexts.signedOutOf(context);

  late final WebSessionCleanup _webSession = WebSessionCleanup(
    widget.webviewCookies,
  );

  late final SignInFlow _flow = SignInFlow(
    generation: () => _choice,
    hold: (keeping) {
      if (mounted) setState(() => _keeping = keeping);
    },
    log: (code) => debugPrint('general:$code'),
  );

  @override
  void initState() {
    super.initState();
    WidgetsBinding.instance.addObserver(this);
    _arrivals = _shared.arrivals.listen((_) => unawaited(_receiveShared()));
    _fileArrivals = _files.arrivals.listen(
      (_) => unawaited(_receiveSharedFiles()),
    );
    widget.incomingLinks?.addListener(_dropLinkNobodyCanUse);
    unawaited(_receiveShared());
    unawaited(_receiveSharedFiles());
    unawaited(_start());
  }

  @override
  void dispose() {
    WidgetsBinding.instance.removeObserver(this);
    unawaited(_arrivals?.cancel());
    unawaited(_fileArrivals?.cancel());
    widget.incomingLinks?.removeListener(_dropLinkNobodyCanUse);
    _inbox.dispose();
    _filesInbox.dispose();
    _run++;
    _flow.dispose();
    super.dispose();
  }

  @override
  void didChangeAppLifecycleState(AppLifecycleState state) {
    if (state == AppLifecycleState.resumed) {
      unawaited(_receiveShared());
      unawaited(_receiveSharedFiles());
    }
  }

  /// Takes what another app shared. It is held only while the app is still opening, so a cold
  /// start finds it once the account is restored, and handed to a signed-in screen. With no one
  /// signed in it is dropped on the spot, so it cannot reach whoever signs in later.
  Future<void> _receiveShared() async {
    if (_page is _Opening || _page is _SignedIn) {
      await _inbox.receive(_shared);
    } else {
      await _shared.take();
    }
  }

  /// Takes the PDFs another app shared, under the same rule as a shared text: held only while the
  /// app is opening or signed in, and dropped, copies and all, with no one signed in. With no
  /// host to take a finished upload the inbox drops them unread.
  Future<void> _receiveSharedFiles() async {
    if (_page is _Opening || _page is _SignedIn) {
      await _filesInbox.receive(_files);
    } else {
      await _files.take();
      await _files.discard();
    }
  }

  /// An iOS link is held only while the app is still opening, like a shared text, so a cold start
  /// finds it once the account is restored. Arriving with no one signed in, it is dropped on the
  /// spot, so it cannot reach whoever signs in later.
  void _dropLinkNobodyCanUse() {
    if (_page is! _Opening && _page is! _SignedIn) {
      widget.incomingLinks?.clear();
    }
  }

  /// Whether an account was opened and has not been signed out since.
  var _holdsAccount = false;

  void _show(_Page page) {
    // Only an app that was opening may carry a link to the account it restored.
    if (!(_page is _Opening && page is _SignedIn)) {
      _inbox.clear();
      _filesInbox.clear();
      widget.incomingLinks?.clear();
    }
    if (Platform.isIOS && page is! _SignedIn) watchSignedOut();
    // Stube stays in the Files app while Hub holds an account: asking it to sign in again does not
    // end it, and the next signed-in screen removes what another account left there.
    if (page is _SignedIn) _holdsAccount = true;
    if ((page is _SignIn || page is _Connect) && !_holdsAccount) {
      unawaited(endFilesPlace());
      unawaited(endWatchDirect());
    }
    _choice++;
    StubeLanguageHost.maybeOf(context)?.follow(
      page is _SignedIn
          ? AccountLanguage(
              page.session,
              directories: _services!.directories,
              httpClient: widget.httpClient,
            )
          : null,
    );
    setState(() => _page = page);
  }

  /// Opens the folder, then restores and routes. Every attempt checks the backup exclusion once:
  /// the launch through `openStorage`, a retry through [AppStorage.retry].
  Future<void> _start() async {
    final run = ++_run;
    if (_page is! _Opening) setState(() => _page = const _Opening());
    try {
      final storage = await (_storage?.retry() ?? widget.openStorage());
      _storage = storage;
      final folder = storage.accounts;
      if (folder is! AccountFolderGranted) {
        if (mounted && run == _run) {
          _show(_TryAgain(_says.notPrivate));
        }
        return;
      }
      final services = _services ??= await _build(storage, folder.base);
      // Before any page can start a fresh sign-in of its own.
      unawaited(
        services.sessions.endStepUpLeftovers(services.registry.servers),
      );
      final result = await services.sessions.restore(services.registry.servers);
      if (!mounted || run != _run) return;
      _show(_route(result, services.registry));
    } on Object {
      if (mounted && run == _run) {
        _show(_TryAgain(_says.notStarted));
      }
    }
  }

  Future<_Services> _build(AppStorage storage, Directory base) async {
    final file = FileServerStorage(storage.serversFile);
    final registry = (widget.debugServers ?? kDebugMode)
        ? ServerRegistry.debug(httpClient: widget.httpClient, storage: file)
        : ServerRegistry.release(httpClient: widget.httpClient, storage: file);
    await registry.load();
    return _Services(
      registry,
      AccountSessions(
        base: base,
        secrets: widget.secrets,
        hooks: _webSession.hooks,
        httpClient: widget.httpClient,
      ),
      AccountDirectories(base),
    );
  }

  /// General keeps one account at a time, so a second live account (an interrupted sign-out)
  /// opens in a fixed order: canonical origin, then account key.
  _Page _route(RestoreResult result, ServerRegistry registry) {
    if (result.storage != RestoreStorage.ok) {
      return _TryAgain(_says.accountsUnreadable);
    }
    final live = [...result.sessions]
      ..sort((a, b) {
        final byOrigin = '${canonicalOrigin(a.server.origin)}'.compareTo(
          '${canonicalOrigin(b.server.origin)}',
        );
        return byOrigin != 0
            ? byOrigin
            : a.record.accountKey.compareTo(b.record.accountKey);
      });
    if (live.isNotEmpty) return _SignedIn(live.first);
    if (result.unavailable.isNotEmpty) {
      return _TryAgain(_says.accountUnavailable);
    }
    for (final gone in result.signedOut) {
      final server = _serverOf(gone, registry);
      if (server != null) {
        return _SignIn(server, notice: _says.signInAgain);
      }
    }
    final saved = registry.servers;
    if (saved.isNotEmpty) return _SignIn(saved.first);
    // An account that was signed out, even with its server gone, is not a first launch.
    return _Connect(
      firstLaunch: result.signedOut.isEmpty && result.unreadableEntries == 0,
    );
  }

  static Server? _serverOf(AccountRecord record, ServerRegistry registry) {
    final key = ServerRegistry.normalizedOrigin(record.server);
    for (final server in registry.servers) {
      if (ServerRegistry.normalizedOrigin(server.origin) == key) return server;
    }
    return null;
  }

  Widget _panel(
    Server server,
    String title,
    String? notice,
    VoidCallback? useAnotherAddress,
  ) => SignInPanel(
    key: ValueKey(canonicalOrigin(server.origin)),
    server: server,
    title: title,
    notice: notice,
    app: generalOAuthApp,
    sessions: _services!.sessions,
    browser: widget.browser,
    httpClient: widget.httpClient,
    flow: _flow,
    busy: _keeping,
    onUseAnotherAddress: useAnotherAddress,
    onSignedIn: (session) {
      for (final held in _heldForms) {
        held.signedIn(session.record.accountKey);
      }
      if (mounted) _show(_SignedIn(session));
    },
  );

  @override
  Widget build(BuildContext context) => switch (_page) {
    // The pages of a signed-in person are in English until they are translated.
    final _SignedIn page => _shell(page.session),
    final page => StubeTranslated(
      child: Builder(builder: (context) => _beforeSignIn(context, page)),
    ),
  };

  Widget _beforeSignIn(BuildContext context, _Page page) {
    return switch (page) {
      _Opening() => Scaffold(body: StubeLoading(label: _says.loading)),
      _TryAgain(:final message) => Scaffold(
        body: StubeActionPage(
          body: StubeMessageBlock.error(message: message),
          actions: <Widget>[
            FilledButton(onPressed: _start, child: Text(_says.tryAgain)),
          ],
        ),
      ),
      _Connect(:final back, :final firstLaunch) => ServerConnectScreen(
        welcome: firstLaunch ? (title: 'Stube Hub', line: _says.welcome) : null,
        openLink: widget.openInBrowser,
        showSavedServers: true,
        onGuestUpload: switch (Theme.of(context).platform) {
          TargetPlatform.iOS || TargetPlatform.macOS => () => Navigator.push(
            context,
            MaterialPageRoute<void>(
              builder: (_) => const StubeTranslated(child: GuestPage()),
            ),
          ),
          _ => null,
        },
        onCopySavedServer: CopyAddressButton.copyAddress,
        registry: _services!.registry,
        holdBack: _keeping,
        onBack: back == null ? null : () => _show(_SignIn(back)),
        signIn: (server, title, notice, useAnotherAddress) =>
            _panel(server, title, notice, useAnotherAddress),
      ),
      _SignIn(:final server, :final notice) => Scaffold(
        body: _panel(
          server,
          StubeTexts.of(context).signInTo(shownAddress(server.origin)),
          notice,
          () => _show(_Connect(back: server)),
        ),
      ),
      _SignedIn(:final session) => _shell(session),
    };
  }

  Widget _shell(AccountSession session) => ModuleShell(
    nativeModules: hubModulesFor(
      _services!.registry,
      saveDialog: widget.saveDialog,
      heldTasks: _heldTasks,
      heldTables: _heldTables,
    ),
    key: ValueKey(session.record.accountKey),
    session: session,
    sessions: _services!.sessions,
    discovery: () => DiscoveryAvailability(registry: _services!.registry),
    notifications:
        (session, {required isCurrent, required onAuthenticationFailure}) =>
            NotificationsClient(
              session: session,
              httpClient: widget.httpClient,
              isCurrent: isCurrent,
              onAuthenticationFailure: onAuthenticationFailure,
              language: () => StubeLanguageScope.of(context).tag,
            ),
    httpClient: widget.httpClient,
    webSession: _webSession,
    openInBrowser: widget.openInBrowser,
    loadHostPage: widget.loadHostPage,
    incomingLinks: widget.incomingLinks,
    sharedLinks: _inbox,
    stepUp: _services!.sessions.stepUp(
      session,
      app: _stepUpOAuthApp,
      browser: widget.browser,
    ),
    sharedFiles: _filesInbox,
    sharedUploads: widget.sharedUploads,
    shareUpload: widget.shareUpload,
    saveDialog: widget.saveDialog,
    onSignInAgain: () {
      for (final held in _heldForms) {
        held.keep();
      }
      _show(_SignIn(session.server, notice: _says.signInAgainForApps));
    },
    onSignedOut: (server, notice) {
      for (final held in _heldForms) {
        held.drop();
      }
      _holdsAccount = false;
      _show(_SignIn(server, notice: _webSession.withNotice(notice, _says)));
    },
  );
}
