import 'dart:async';
import 'dart:ui' show SemanticsAction, SemanticsActionEvent;

import 'package:flutter/foundation.dart'
    show TargetPlatform, defaultTargetPlatform;
import 'package:flutter/gestures.dart' show GestureBinding;
import 'package:flutter/scheduler.dart' show SchedulerBinding, SchedulerPhase;
import 'package:flutter/semantics.dart' show SemanticsBinding;
import 'package:flutter/services.dart'
    show HardwareKeyboard, KeyDownEvent, KeyEvent, MethodCall, MethodChannel;
import 'package:http/http.dart' as http;
import 'package:material_ui/material_ui.dart';
import 'package:stube_core/desktop_folder.dart' show DesktopFolder;
import 'package:stube_core/stube_core.dart';
import 'package:stube_core/upload.dart' show accountUploader, uploadHttpClient;
import 'package:stube_module/kept_text.dart';
import 'package:stube_module/module_web_view.dart'
    show
        HostPageAssets,
        ModuleProgressSink,
        ModuleProgressStore,
        ToastKind,
        UiManifestClient;
import 'package:stube_module/stube_module.dart'
    show
        ModuleHostRegistry,
        ObjectRef,
        SaveDialog,
        UploadsHandoff,
        sessionApiClient,
        sessionObjectResolver;
import 'package:stube_photos/stube_photos.dart'
    show NewestNewAlbum, PhotosNewAlbums, PhotosRowAsBar;
import 'package:stube_ui/stube_ui.dart';

import '../backup_health.dart';
import '../checked_copy.dart';
import '../connect_phone_page.dart';
import '../device_zone.dart';
import '../dynamic_apps.dart';
import '../files_link.dart';
import '../files_link_opener.dart';
import '../files_place.dart';
import '../files_place_page.dart';
import '../home/home_page.dart';
import '../home/home_parts.dart';
import '../home/home_today.dart';
import '../household_members_page.dart';
import '../household_search_page.dart';
import '../household_switcher.dart';
import '../incoming_links.dart';
import '../mac_folder.dart';
import '../modules_index.dart';
import '../notifications/notifications_controller.dart';
import '../notifications/notifications_page.dart';
import '../open_link_page.dart';
import '../page_handoff.dart';
import '../private_link.dart';
import '../search_line.dart';
import '../sessions_page.dart';
import '../shared_link.dart';
import '../sharing/hosted_uploads_host.dart';
import '../sharing/share_review.dart';
import '../sharing/share_review_page.dart';
import '../sharing/share_upload.dart';
import '../sharing/shared_files.dart';
import '../sharing/shared_uploads_host.dart';
import '../signed_in_page.dart';
import '../texts/hub_texts.dart';
import '../texts/tasks_texts.dart';
import '../universal_link.dart';
import '../watch_direct.dart';
import '../watch_direct_page.dart';
import '../watch_shopping.dart';
import '../web_session_cleanup.dart';
import 'hosted_module_page.dart';
import 'native_module_mount.dart';
import 'native_module_page.dart';
import 'native_modules.dart';
import 'read_count.dart';
import 'refusal_watch.dart';
import 'web_module_mount.dart';

/// What General shows for a signed-in account: the household's modules as destinations, sorted
/// by name, and Settings last (mobile-apps task 25.1).
///
/// One list of the household's modules, read through [session] when the page opens, when the app
/// returns to the foreground and when the person retries, feeds the bar, each module's page and
/// Settings → Modules, so they cannot disagree. Every refresh replaces it whole, so a module that
/// is turned off, a denied list or another account leaves no page, row or link behind. Live
/// module-state events are task 25.3. Files, Notes, Calendar, Music, Contacts and Workflows use
/// the embedded web host when [loadHostPage] is given. Native modules use their registered pages.
class ModuleShell extends StatefulWidget {
  /// Creates the shell for [session].
  const ModuleShell({
    required this.session,
    required this.sessions,
    required this.httpClient,
    required this.webSession,
    required this.onSignInAgain,
    required this.onSignedOut,
    this.openInBrowser = openInPlatformBrowser,
    this.onAuthenticationFailure,
    this.loadHostPage,
    this.incomingLinks,
    this.sharedLinks,
    this.sharedFiles,
    this.sharedUploads,
    this.shareUpload,
    this.saveDialog,
    this.nativeModules = hubNativeModules,
    this.stepUp,
    this.discovery,
    this.notifications,
    this.now = DateTime.now,
    this.offerPage = offerPageThroughHandoff,
    super.key,
  });

  /// The signed-in account.
  final AccountSession session;

  /// Signs the account out.
  final AccountSessions sessions;

  /// The client every request goes through.
  final http.Client httpClient;

  /// Clears the webview session when the household changes, and retries a clear that failed.
  final WebSessionCleanup webSession;

  /// Starts sign-in again on the account's server, when the token can no longer read the list.
  final VoidCallback onSignInAgain;

  /// Called once the account is signed out, with a quiet notice when something stayed behind.
  final void Function(Server server, String? notice) onSignedOut;

  /// Opens a module's link in the platform browser; a test passes a fake.
  final ModuleBrowserLauncher openInBrowser;

  /// Ends the account's session once the server confirms its sign-in was revoked; by default the
  /// shell signs the account out.
  final Future<void> Function(AccountSession session)? onAuthenticationFailure;

  /// Reads the host page for embedded web modules. Null disables the web host.
  final Future<HostPageAssets> Function()? loadHostPage;

  /// Links that reach the app from outside (the iOS private-use link); the shell takes one only
  /// once its household's modules are loaded and opens it as a pasted link is opened (task 26.1d).
  final IncomingLinks? incomingLinks;

  /// Where a link shared to the app waits (task 26.1b). The shell shows it for review once it
  /// knows the household's modules, and forgets it when the account or household changes.
  final SharedLinkInbox? sharedLinks;

  /// Where PDFs shared to the app wait (task 26.2). The shell reviews one once it knows the
  /// household's modules, and cancels it, with every copy, when the account or household changes.
  final SharedFilesInbox? sharedFiles;

  /// The host that takes a finished share's uploads instead of the shell's own, which hands the
  /// claims to the hosted Files page (task 26.2e). A test passes a fake. With neither a host
  /// nor [loadHostPage] no share is reviewed.
  final SharedUploadsHost? sharedUploads;

  /// Uploads one shared file; the account's resumable uploader when null. A test passes its own.
  final UploadFile? shareUpload;

  /// Where a hosted module saves a downloaded file; null leaves `ctx.objects.save` unavailable.
  final SaveDialog? saveDialog;

  /// The modules compiled into the app, by module id; a module in it is shown natively when the
  /// server's contract admits it (amendment A21), every other module as above.
  final Map<String, NativeModuleFactory> nativeModules;

  /// Asks for a fresh sign-in of [session]'s account; actions that need one are not offered when
  /// null.
  final StepUp? stepUp;

  /// Makes the reader of what this server offers, read at start and on each return.
  final DiscoveryAvailability Function()? discovery;

  /// Makes the account's notification list. Without it, or without [discovery], or on a server
  /// whose discovery names no list, there is no bell and nothing is asked.
  final NotificationsSourceFactory? notifications;

  /// The clock the once-a-minute reads are measured on.
  final DateTime Function() now;

  /// Offers the open page to the person's other devices, or withdraws it when null.
  final Future<void> Function(Uri? page) offerPage;

  @override
  State<ModuleShell> createState() => _ModuleShellState();
}

const _settingsId = 'settings';

/// Home's id among the tabs; no module id can hold a colon.
const _homeId = ':home';
const _filesId = 'files';

/// Modules that can run in the embedded web host.
const _webModules = {
  'files',
  'notes',
  'calendar',
  'music',
  'contacts',
  'workflows',
};

/// Modules whose own page has a search.
const _searchesInPage = {'files', 'notes', 'music', 'contacts', 'photos'};

class _ModuleShellState extends State<ModuleShell> with WidgetsBindingObserver {
  /// The household's modules as last read, or null before the first read and after a list that
  /// can no longer be used. The Modules screen follows it.
  final ValueNotifier<List<ModuleItem>?> _modules = ValueNotifier(null);

  /// Whether [_modules] is from a successful list read that no newer refresh has superseded.
  bool _modulesFresh = false;

  /// Session-only launcher entries from enabled providers; cleared on any session change.
  List<DynamicAppEntry> _dynamicApps = const [];
  int _dynamicRun = 0;

  /// What each provider listed last, for the household [_heldAppsFor], which a refused sign-in
  /// that has not ended puts back.
  final _heldApps = <String, List<DynamicAppEntry>>{};
  String? _heldAppsFor;

  /// Which parts of Home stay although reading them again was refused.
  bool _recentStale = false;
  bool _photosStale = false;
  bool _appsStale = false;
  bool _todayStale = false;
  final _homeStale = ValueNotifier(false);
  final _homeParts = HomeParts();

  /// The households [_today], [_recent] and [_newPhotos] were read for.
  String? _todayFor;
  String? _recentFor;
  String? _photosFor;
  Route<void>? _accountRoute;
  CheckedCopyLifetime? _copyLifetime;
  Route<void>? _modulesRoute;
  Route<void>? _linkRoute;
  NavigatorState? _navigator;
  StubeProblem? _problem;
  String _open = _homeId;

  /// What is on today on Home; [_todayRun] drops the answer of an earlier read.
  final _today = ValueNotifier<HomeToday?>(null);
  int _todayRun = 0;

  /// The files Home lists; [_recentRun] drops the answer of an earlier read.
  final _recent = ValueNotifier<List<RecentFile>>(const []);
  int _recentRun = 0;

  /// Moves on with each switch or sign-out, begun or finished, so work started before it stops.
  int _accountWork = 0;

  /// Moves on when another tab is chosen. A module's route that shows itself does not count.
  int _tabChoices = 0;

  /// The newest unseen photos on Home, and what they were read from.
  final _newPhotos = ValueNotifier<HomePhotos?>(null);
  NewestNewAlbum? _newestAlbum;
  int _newPhotosRun = 0;

  /// Moves on with each count read and each drop, so only the latest read reaches the card.
  int _countTurn = 0;
  int _generation = 0;
  int _linkRun = 0;
  int _intakeRun = 0;

  /// A shared text taken from the inbox that waits for the household's modules; never kept across
  /// a household switch, a sign-out or a list that cannot be read.
  String? _sharedText;
  final _refreshPending = ValueNotifier(false);

  /// Shared files taken from the inbox that wait for the household's modules; never kept across a
  /// household switch, a sign-out or a list that cannot be read.
  SharedFilesOffer? _filesOffer;
  Route<void>? _shareRoute;
  ShareReview? _share;
  int _shareRun = 0;

  /// The household a switch is moving to; the page is covered until the exchange answers.
  MyHousehold? _switching;
  bool _signingOut = false;

  /// The web mount of each hosted module for this account and household.
  final _mounts = <String, WebModuleMount>{};

  /// The native mount of each compiled-in module for this account and household.
  final _nativeMounts = <String, NativeModuleMount>{};

  /// The mounts whose page draws its own bar, by module.
  final _ownBars = <String, NativeModuleMount>{};

  DiscoveryAvailability? _discovery;
  StreamSubscription<DiscoverySnapshot>? _discovered;

  /// The notices of this household, while the server offers a list.
  NotificationsController? _notices;

  /// The language the notices were asked in.
  StubeLanguage? _noticeLanguage;
  Route<void>? _noticesRoute;

  /// What the Photos tab counts as new, of this household.
  final _photosCount = ReadCount();

  /// The native modules the person has opened since the household was loaded; a native page is
  /// built, and starts reading, only from its first visit and is then kept alive.
  final _visitedNative = <String>{};

  /// The running tasks of the hosted modules of this household, shown above the navigation.
  ///
  /// Made when the first host opens a source and ended with every mount: on sign-out, a household
  /// switch, a turned-off module list and disposal, so no row outlives the household it was
  /// reported for and the next household starts with none.
  ModuleProgressStore? _progress;

  /// The host a finished share goes to: the caller's, else the shell's own once Files can run as
  /// web content. It never outlives this shell, so it is bound to one account.
  late final SharedUploadsHost? _uploadsHost =
      widget.sharedUploads ??
      (widget.loadHostPage == null
          ? null
          : HostedUploadsHost(
              accountId: widget.session.record.accountId,
              registry: ModuleHostRegistry(const []),
              hostedModules: const {_filesId},
              isCurrent: _isCurrentHousehold,
              deliver: _showUploads,
            ));

  /// Changes whenever a mount's mode or route changes, for Settings → Modules.
  final _mountChanges = ValueNotifier<int>(0);

  static const _network = MethodChannel('dev.stube.general/reconnect');
  final _ios = defaultTargetPlatform == TargetPlatform.iOS;
  WatchShopping? _shopping;

  Future<Map<String, Object>> _watchRequest(MethodCall call) async {
    final session = widget.session;
    final home = session.tokens.household;
    if (_ended) return {'status': 'signedOut'};
    if (home == null || !_isCurrentHousehold(home) || _modules.value == null) {
      return {'status': 'reset'};
    }
    if (call.method != 'shopping' || call.arguments is! Map<Object?, Object?>) {
      return {'status': 'unavailable'};
    }
    final args = call.arguments as Map<Object?, Object?>;
    if (!_hostsTasks && args['list'] != 'today') return {'status': 'denied'};
    if (_shopping?.household != home) _forgetWatch();
    late final WatchShopping reader;
    reader = _shopping ??= WatchShopping(
      sessionApiClient(
        session,
        httpClient: _http,
        isCurrent: () =>
            identical(_shopping, reader) &&
            identical(session, widget.session) &&
            _isCurrentHousehold(home),
        onAuthenticationFailure: _endSession,
      ),
      home,
      session.record.accountId,
    );
    return reader.read(
      args,
      tasksEnabled: _hostsTasks,
      calendarEnabled: _hostsCalendar,
    );
  }

  FilesPlace? _place;

  /// Reads whether the Files app or Finder shows this household. A place of another one goes.
  void _readPlace() {
    final session = widget.session;
    final home = session.tokens.household;
    if (!(_ios || _mac) || home == null) return;
    final account = session.record.accountKey;
    var place = _place;
    if (place == null || place.household != home || place.account != account) {
      place?.dispose();
      bool current() =>
          identical(widget.session, session) &&
          !_ended &&
          _isCurrentHousehold(home);
      _place = place = FilesPlace(
        household: home,
        account: account,
        server: session.server.origin,
        api: () => sessionApiClient(
          session,
          httpClient: _http,
          isCurrent: current,
          onAuthenticationFailure: _endSession,
        ),
        isCurrent: current,
      );
    }
    unawaited(place.read());
    _readWatch();
  }

  WatchDirect? _watch;

  /// Reads whether the Watch has a sign-in of its own. One of another account or household ends.
  void _readWatch() {
    final session = widget.session;
    final home = session.tokens.household;
    if (!_ios || home == null) return;
    final account = session.record.accountId;
    var watch = _watch;
    if (watch == null || watch.household != home || watch.account != account) {
      watch?.dispose();
      bool current() =>
          identical(widget.session, session) &&
          !_ended &&
          _isCurrentHousehold(home);
      _watch = watch = WatchDirect(
        household: home,
        account: account,
        api: () => sessionApiClient(
          session,
          httpClient: _http,
          isCurrent: current,
          onAuthenticationFailure: _endSession,
        ),
        isCurrent: current,
      );
    }
    unawaited(watch.read());
  }

  /// The setting, while a Watch with Hub is paired.
  Widget _watchTile(List<ModuleItem> items) {
    final watch = _watch;
    if (watch == null) return const SizedBox.shrink();
    final says = HubTexts.of(context).devices;
    final offered = items.any((m) => m.id == _tasksId && m.enabled);
    return ListenableBuilder(
      listenable: watch,
      builder: (context, _) => switch (watch.status) {
        WatchDirectStatus.unknown => const SizedBox.shrink(),
        WatchDirectStatus.off when !offered => const SizedBox.shrink(),
        final status => StubeValueTile(
          icon: 'list',
          title: says.watchDirect,
          value: says.watchDirectState(status),
          onTap: () => _openAccountPage(watch: watch),
        ),
      },
    );
  }

  /// The setting, where the Files app or Finder can show this household.
  Widget _placeTile(List<ModuleItem> items) {
    final place = _place;
    if (place == null) return const SizedBox.shrink();
    final says = HubTexts.of(context).devices;
    final offered = items.any((m) => m.id == _filesId && m.enabled);
    return ListenableBuilder(
      listenable: place,
      builder: (context, _) => switch (place.status) {
        FilesPlaceStatus.unknown => const SizedBox.shrink(),
        FilesPlaceStatus.off when !offered && place.kept.isEmpty =>
          const SizedBox.shrink(),
        final status => StubeValueTile(
          icon: 'folder',
          title: says.filesPlace(finder: place.inFinder),
          value: place.kept.isNotEmpty
              ? says.filesPlaceKeptState
              : says.filesPlaceState(status),
          onTap: () => _openAccountPage(place: place),
        ),
      },
    );
  }

  void _forgetWatch() {
    if (_shopping == null) return;
    _shopping!.end();
    _shopping = null;
    unawaited(watchChannel.invokeMethod<void>('invalidate'));
  }

  final _mac = defaultTargetPlatform == TargetPlatform.macOS;
  MacReconnect? _reconnect;
  bool _ended = false;
  bool _checking = false;
  bool _checkPending = false;

  void _stopChecks({bool keepPending = false}) {
    if (!keepPending) _checkPending = false;
    _reconnect?.stop();
    _reconnect = null;
  }

  void _checkFolder() {
    if (!_mac ||
        !mounted ||
        _ended ||
        WidgetsBinding.instance.lifecycleState != AppLifecycleState.resumed) {
      return;
    }
    // A cancelled pass still owns the journal until its last native call
    // returns. Remember one signal for the newly active household.
    if (_switching != null || (_checking && _reconnect == null)) {
      _checkPending = true;
      return;
    }
    if (_checking) return;
    final session = widget.session;
    final home = session.tokens.household;
    if (home == null) {
      // A restart knows the household only once a request refreshed the token.
      _checkPending = true;
      return;
    }
    if (!_isCurrentHousehold(home)) return;
    final pass = _reconnect ??= MacReconnect(
      session: session,
      household: home,
      storage: widget.sessions.durableFor(session),
      httpClient: _http,
      isCurrent: () =>
          _isCurrentHousehold(home) && identical(widget.session, session),
      onAuthenticationFailure: _endSession,
      says: () => HubTexts.of(context).mac,
    );
    _checking = true;
    unawaited(
      pass.check().whenComplete(() {
        _checking = false;
        _resumePendingCheck();
      }),
    );
  }

  void _resumePendingCheck() {
    if (!_checkPending) return;
    _checkPending = false;
    _checkFolder();
  }

  @override
  void didUpdateWidget(ModuleShell oldWidget) {
    super.didUpdateWidget(oldWidget);
    if (!identical(widget.session, oldWidget.session)) {
      _forgetWatch();
      _copyLifetime?.stop();
      _stopChecks();
      _ended = false;
      _refused = false;
      _offerClosed = false;
      _http.forget();
      WidgetsBinding.instance.addPostFrameCallback((_) => _dropSignInOffer());
      _paired = null;
      _modulesFresh = false;
      _forgetDynamicApps(notify: false);
      _dropToday();
      _dropRecent();
      _dropNewPhotos();
      _readPlace();
    }
  }

  @override
  void initState() {
    super.initState();
    WidgetsBinding.instance.addObserver(this);
    GestureBinding.instance.pointerRouter.addGlobalRoute(_personActed);
    HardwareKeyboard.instance.addHandler(_keyPressed);
    SemanticsBinding.instance.addSemanticsActionListener(_assistiveActed);
    if (_ios) watchChannel.setMethodCallHandler(_watchRequest);
    _readPlace();
    if (_mac) {
      _network.setMethodCallHandler((call) async {
        if (call.method != 'online') return;
        _checkFolder();
        if (widget.session.tokens.household == null) unawaited(_refresh());
      });
      WidgetsBinding.instance.addPostFrameCallback((_) => _checkFolder());
    }
    widget.incomingLinks?.addListener(_linksChanged);
    _modules.addListener(_linksChanged);
    unawaited(widget.webSession.settle());
    unawaited(_refresh());
    widget.sharedLinks?.addListener(_takeShared);
    _takeShared();
    widget.sharedFiles?.addListener(_takeSharedFiles);
    _takeSharedFiles();
    _watchDiscovery();
  }

  DiscoveryIdentity get _identity => DiscoveryIdentity(
    origin: widget.session.server.origin,
    accountKey: widget.session.record.accountKey,
  );

  void _watchDiscovery() {
    final discovery = _discovery = widget.discovery?.call();
    if (discovery == null) return;
    _discovered = discovery.snapshots.listen((_) => _discoveryChanged());
    unawaited(discovery.bind(_identity, trigger: DiscoveryTrigger.launch));
  }

  @override
  void didChangeDependencies() {
    super.didChangeDependencies();
    final language = StubeLanguageScope.of(context);
    final changed = _noticeLanguage != null && _noticeLanguage != language;
    _noticeLanguage = language;
    // Not while the tree is being built: loading notifies the list.
    if (changed) scheduleMicrotask(() => unawaited(_notices?.reload()));
  }

  /// Follows what the server offers: each round that answers reads the count again.
  void _discoveryChanged() {
    if (!mounted) return;
    final capability = _discovery!.snapshot.capability('notifications');
    if (!capability.offered) {
      if (_notices != null) setState(_dropNotices);
      return;
    }
    if (!capability.confirmed) return;
    if (_notices case final notices?) {
      unawaited(notices.count(throttled: false));
    } else {
      _startNotices();
    }
  }

  void _startNotices() {
    final make = widget.notifications;
    if (make == null || !mounted || _notices != null) return;
    if (_signingOut || _switching != null) return;
    final capability = _discovery?.snapshot.capability('notifications');
    if (capability == null || !capability.confirmed) return;
    final session = widget.session;
    final household = session.tokens.household;
    NotificationsController? made;
    bool current() =>
        mounted &&
        identical(_notices, made) &&
        identical(session, widget.session) &&
        (household == null || _keeps(session, household));
    final notices = made = NotificationsController(
      make(session, isCurrent: current, onAuthenticationFailure: _endSession),
      now: widget.now,
    );
    setState(() => _notices = notices);
    unawaited(notices.count(throttled: false));
  }

  void _dropNotices() {
    final notices = _notices;
    final route = _noticesRoute;
    _notices = null;
    _noticesRoute = null;
    if (notices == null) return;
    // The list's page still listens until it has left the tree.
    WidgetsBinding.instance.addPostFrameCallback((_) => notices.dispose());
    if (route != null && route.isActive) _navigator?.removeRoute(route);
  }

  void _openNotices() {
    final notices = _notices;
    if (notices == null || _noticesRoute != null) return;
    final navigator = _navigator = Navigator.of(context);
    final route = MaterialPageRoute<void>(
      builder: (_) => NotificationsPage(
        controller: notices,
        onOpen: (notice) => _openNotice(notices, notice),
      ),
    );
    _noticesRoute = route;
    unawaited(
      navigator.push(route).whenComplete(() {
        if (_noticesRoute == route) _noticesRoute = null;
      }),
    );
  }

  /// Shows what [notice] is about and marks it read. One about something the account can no
  /// longer see leaves the list.
  Future<void> _openNotice(
    NotificationsController notices,
    Notice notice,
  ) async {
    final says = HubTexts.of(context);
    bool current() => mounted && identical(_notices, notices);
    void say(String message) {
      if (!current()) return;
      final messenger = ScaffoldMessenger.maybeOf(context);
      if (messenger != null && messenger.mounted) {
        showStubeToast(
          messenger,
          message,
          kind: StubeToastKind.error,
          says: StubeTexts.of(context),
        );
      }
    }

    final subject = notice.subject;
    if (subject == null) return notices.markRead(notice);
    final List<ObjectRef> found;
    try {
      found = await sessionObjectResolver(
        widget.session,
        httpClient: _http,
        isCurrent: current,
        onAuthenticationFailure: _endSession,
      )([subject.id]);
    } on StubeProblem catch (problem) {
      if (problem.status != 404) return say(says.notOpened);
      say(says.noLongerAvailable);
      return notices.drop(notice);
    } on Object {
      return say(says.notOpened);
    }
    if (!current()) return;
    final path = found
        .where((ref) => ref.id == subject.id)
        .firstOrNull
        ?.deepLink;
    if (path == null) {
      say(says.noLongerAvailable);
      return notices.drop(notice);
    }
    unawaited(notices.markRead(notice));
    void close() {
      final route = _noticesRoute;
      if (route != null && route.isActive) _navigator?.removeRoute(route);
    }

    const photos = '/$_photosId/';
    if (path.startsWith(photos) && _hostsPhotos) {
      close();
      _showPhotos(path.substring(photos.length - 1));
      return;
    }
    final origin = widget.session.server.origin;
    // The whole link, with any query or fragment a module puts in it.
    final url = origin.resolve('/app$path');
    if (path.startsWith('/$_filesId/') && widget.loadHostPage != null) {
      final error = await _filesLinkOpener(
        isCurrent: current,
        showRoute: (route) async {
          if (!current()) return false;
          close();
          return _showFilesRoute(route);
        },
      ).open(url.toString(), pasted: false);
      if (error != null) say(error);
      return;
    }
    if (!await _openModuleInBrowser(url)) say(says.notOpened);
  }

  @override
  void dispose() {
    _offerPage(null);
    _copyLifetime?.stop();
    _stopChecks();
    _place?.dispose();
    _watch?.dispose();
    if (_withdrawSignInOffer case final withdraw?) {
      WidgetsBinding.instance.addPostFrameCallback((_) => withdraw());
    }
    if (_ios) {
      watchSignedOut();
    }
    if (_mac) _network.setMethodCallHandler(null);
    WidgetsBinding.instance.removeObserver(this);
    GestureBinding.instance.pointerRouter.removeGlobalRoute(_personActed);
    HardwareKeyboard.instance.removeHandler(_keyPressed);
    SemanticsBinding.instance.removeSemanticsActionListener(_assistiveActed);
    widget.incomingLinks?.removeListener(_linksChanged);
    _modules.removeListener(_linksChanged);
    widget.sharedLinks?.removeListener(_takeShared);
    widget.sharedFiles?.removeListener(_takeSharedFiles);
    _intakeRun++;
    _sharedText = null;
    _dropShares();
    _generation++;
    final navigator = _navigator;
    for (final route in [
      _modulesRoute,
      _accountRoute,
      _linkRoute,
      _shareRoute,
      _noticesRoute,
    ]) {
      if (route == null || navigator == null) continue;
      // The tree is locked while this runs; take the screen off right after.
      WidgetsBinding.instance.addPostFrameCallback((_) {
        if (route.isActive) navigator.removeRoute(route);
      });
    }
    _retireMounts(notify: false, disposing: true);
    _dynamicRun++;
    _dynamicApps = const [];
    unawaited(_discovered?.cancel());
    _discovery?.unbind(reason: DiscoveryUnbind.signOut);
    _notices?.dispose();
    _photosCount.dispose();
    _mountChanges.dispose();
    _refreshPending.dispose();
    _modules.dispose();
    _recentRun++;
    _recent.dispose();
    _newPhotosRun++;
    _newPhotos.dispose();
    _homeStale.dispose();
    _homeParts.dispose();
    _today.dispose();
    super.dispose();
  }

  /// What the app runs [module] as right now: web only while its bundle is mounted.
  ModuleHostMode _hostModeOf(ModuleItem module) =>
      _mounts[module.id]?.mode ??
      _nativeMounts[module.id]?.mode ??
      ModuleHostMode.browser;

  /// Whether the page of the module [id] is the way to the browser, which has the app's name on it.
  bool _opensInBrowser(String id) {
    if (widget.nativeModules.containsKey(id)) {
      return _nativeMounts[id]?.opensInBrowser ?? false;
    }
    if (widget.loadHostPage != null && _webModules.contains(id)) {
      return _mounts[id]?.opensInBrowser ?? false;
    }
    return true;
  }

  WebModuleMount _mountFor(String id) {
    final existing = _mounts[id];
    if (existing != null && !existing.retired) return existing;
    return _mounts[id] = WebModuleMount(
      moduleId: id,
      session: widget.session,
      httpClient: _http,
      webSession: widget.webSession,
      loadHostPage: widget.loadHostPage!,
      openLink: widget.openInBrowser,
      onToast: _toast,
      onAuthenticationFailure: _endSession,
      openProgress: _openProgress,
      saveDialog: widget.saveDialog,
      onConnectPhone: () => _connectPhone(id),
      onOpenContact: (path) => _openContact(id, path),
      isBusy: () => _hasRunningTask(id),
    )..addListener(_mountChanged);
  }

  NativeModuleMount _nativeMountFor(String id) {
    final existing = _nativeMounts[id];
    if (existing != null && !existing.retired) return existing;
    return _nativeMounts[id] = NativeModuleMount(
      moduleId: id,
      session: widget.session,
      httpClient: _http,
      factories: [widget.nativeModules[id]!],
      openSourceFile: widget.loadHostPage == null
          ? null
          : (file, current) async {
              final origin = widget.session.server.origin;
              final url = origin
                  .replace(pathSegments: ['app', 'files', 'file', file])
                  .toString();
              final (link, _) = FilesLink.parse(url, origin);
              if (link?.id != file || link?.kind != 'file') return false;
              bool active() =>
                  current() &&
                  mounted &&
                  _open == id &&
                  !_signingOut &&
                  _switching == null;
              if (!active()) return false;
              final error = await _filesLinkOpener(
                isCurrent: active,
                showRoute: _showFilesRoute,
              ).open(url, pasted: false);
              return error == null;
            },
      onToast: _toast,
      onAuthenticationFailure: _endSession,
      openProgress: _openProgress,
      onBadge: id == _photosId ? _photosCount.report : null,
      // An older server has the module, but nothing a phone can sync.
      onConnectPhone: () =>
          (_modules.value ?? const <ModuleItem>[]).any(
            (m) => m.id == id && m.protocols.contains('caldav'),
          ) &&
          _connectPhone(id),
    )..addListener(_mountChanged);
  }

  /// Counts what is new for the Photos tab, while the household has Photos.
  void _countPhotos({bool throttled = true}) {
    if (!mounted || _signingOut || _switching != null) return;
    if (!_hostsPhotos) {
      _dropNewPhotos();
      _markHome(answered: HomePart.photos);
      return _photosCount.clear();
    }
    final session = widget.session;
    final household = session.tokens.household;
    unawaited(
      _photosCount.refresh(() async {
        final turn = ++_countTurn;
        // One read of its own, which only says it succeeded by notifying.
        final watch = _LastAnswer(_http);
        final albums = PhotosNewAlbums(
          session: session,
          httpClient: watch,
          isCurrent: () =>
              mounted &&
              identical(session, widget.session) &&
              session.tokens.household == household &&
              !_signingOut &&
              _switching == null,
        );
        int? count;
        NewestNewAlbum? newest;
        albums.addListener(() {
          count = albums.value;
          newest = albums.newest;
        });
        await albums.refresh();
        albums.dispose();
        // Photos may be off by now, or a newer read under way.
        if (mounted &&
            turn == _countTurn &&
            session.tokens.household == household) {
          if (count == null &&
              watch.refused &&
              !session.tokens.serverConfirmedRevocation &&
              _photosFor == household) {
            _newPhotosRun++;
            _photosStale = true;
            _markHome(answered: HomePart.photos);
          } else if (count == null) {
            // Unconfirmed: the card goes rather than show what may no longer be shared.
            _newPhotosRun++;
            _newPhotos.value = null;
            _markHome(answered: HomePart.photos);
          } else {
            _newestAlbum = newest;
            if (_open != _homeId) return count;
            unawaited(_loadNewPhotos());
          }
        }
        return count;
      }, throttled: throttled),
    );
  }

  /// A new sink for one host of [moduleId], or null when the household is not the one the store
  /// shows rows for, so a host of another household can feed nothing.
  ModuleProgressSink? _openProgress(String moduleId, String householdId) {
    if (!mounted) return null;
    final store = _progress ??= ModuleProgressStore(householdId: householdId);
    if (store.householdId != householdId) return null;
    return store.openSource(moduleId: moduleId, householdId: householdId);
  }

  /// Whether [moduleId] reports a task that is still running, such as an upload in its page.
  bool _hasRunningTask(String moduleId) =>
      _progress?.entries.any((entry) => entry.moduleId == moduleId) ?? false;

  /// The tray of the household's running tasks, or nothing while there are none.
  Widget? _progressTray(List<ModuleDestination> modules) {
    final store = _progress;
    if (store == null) return null;
    return ListenableBuilder(
      listenable: store,
      builder: (context, _) => StubeProgressTray(
        label: HubTexts.of(context).tasksInProgress,
        rows: [
          for (final entry in store.entries)
            Row(
              key: ValueKey((entry.moduleId, entry.taskId)),
              children: [
                Expanded(
                  child: StubeProgressRow(
                    label: entry.label,
                    done: entry.done,
                    total: entry.total,
                  ),
                ),
                for (final module in modules)
                  if (module.id == entry.moduleId && module.id != _open)
                    IconButton(
                      tooltip: HubTexts.of(context).returnTo(module.name),
                      icon: const StubeIcon('chevron-right'),
                      onPressed: () {
                        if (!_isCurrentHousehold(store.householdId) ||
                            _progress != store ||
                            !store.entries.contains(entry)) {
                          return;
                        }
                        _selectDestination(module.id);
                      },
                    ),
              ],
            ),
        ],
      ),
    );
  }

  /// Ends the mounts of [ids], or of every module, so their pages are blank and nothing they
  /// still have in flight reaches the app. Only sign-out and a household switch clear the
  /// cookie store; this does not.
  void _retireMounts({
    Set<String>? ids,
    bool notify = true,
    bool disposing = false,
  }) {
    if (ids == null || !_hostsTasks || ids.contains('calendar')) _forgetWatch();
    // The messenger outlives each page. A file name must not follow the
    // person into another household or onto the sign-in screen.
    if (!disposing && (ids == null || ids.isNotEmpty)) {
      ScaffoldMessenger.maybeOf(context)
        ?..clearSnackBars()
        ..removeCurrentSnackBar();
    }
    for (final id in [..._mounts.keys]) {
      if (ids != null && !ids.contains(id)) continue;
      final mount = _mounts.remove(id)!;
      mount.removeListener(_mountChanged);
      mount.retire(notify: false);
    }
    _visitedNative.removeWhere((id) => ids == null || ids.contains(id));
    for (final id in [..._nativeMounts.keys]) {
      if (ids != null && !ids.contains(id)) continue;
      final mount = _nativeMounts.remove(id)!;
      mount.removeListener(_mountChanged);
      mount.retire(notify: false);
    }
    if (ids == null || ids.contains(_photosId)) _photosCount.clear();
    // With the hosts gone no row can be left; the next household starts with a store of its own.
    if (ids == null) {
      _progress?.dispose();
      _progress = null;
    }
    if (notify && mounted) _mountChanged();
  }

  void _mountChanged() {
    if (!mounted) return;
    if (SchedulerBinding.instance.schedulerPhase ==
        SchedulerPhase.persistentCallbacks) {
      WidgetsBinding.instance.addPostFrameCallback((_) => _mountChanged());
      return;
    }
    _mountChanges.value++;
    setState(
      () => _ownBars.removeWhere(
        (_, mount) => mount.retired || mount.phase != NativeMountPhase.ready,
      ),
    );
  }

  /// Whether the page of [id] draws its own bar, so that Hub leaves out the one it has.
  bool _drawsBar(String id) {
    final mount = _ownBars[id];
    return mount != null && identical(mount, _nativeMounts[id]);
  }

  /// Shows a message of a hosted module in the app's current messenger.
  void _toast(String message, ToastKind kind) {
    if (!mounted) return;
    final messenger = ScaffoldMessenger.maybeOf(context);
    if (messenger == null || !messenger.mounted) return;
    showStubeToast(
      messenger,
      message,
      kind: StubeToastKind.values.byName(kind.name),
      says: StubeTexts.of(context),
    );
  }

  Future<bool> _openModuleInBrowser(Uri url) {
    // iOS may hand an associated app address straight back to this shell.
    widget.incomingLinks?.browsed(url.toString());
    return widget.openInBrowser(url);
  }

  bool _selectIncomingTab(ModuleItem module) {
    if (!_selectTab(module)) return false;
    _closeModules();
    return true;
  }

  void _refreshOnEntry(String next) {
    if (next == 'music' && next != _open) {
      unawaited(_mounts[next]?.refreshRoute());
    }
  }

  void _selectDestination(String next) {
    _clearFailedPrivatePendingPath(next);
    _refreshOnEntry(next);
    if (next != _open) _tabChoices++;
    _behind = null;
    setState(() => _open = next);
    if (next == _homeId) {
      _homeParts.begin();
      unawaited(_loadToday());
      unawaited(_loadRecent());
      // What was seen in Photos since is gone from the card.
      _countPhotos(throttled: false);
      if (_modules.value case final modules?) _refreshDynamicApps(modules);
    }
  }

  /// An explicit ordinary choice of a native module replaces a failed private app route with the
  /// module root. A ready page and a static deep link keep theirs.
  void _clearFailedPrivatePendingPath(String id) {
    final mount = _nativeMounts[id];
    if (mount == null ||
        mount.retired ||
        !isDynamicAppPath(mount.pendingPath)) {
      return;
    }
    switch (mount.phase) {
      case NativeMountPhase.idle:
      case NativeMountPhase.preparing:
      case NativeMountPhase.ready:
        return;
      case NativeMountPhase.browser:
      case NativeMountPhase.unavailable:
      case NativeMountPhase.denied:
      case NativeMountPhase.signInAgain:
      case NativeMountPhase.mismatch:
        mount.openRoute('');
    }
  }

  /// Drops the household apps for good: none of them comes back with a refused sign-in.
  void _forgetDynamicApps({bool notify = true}) {
    _heldApps.clear();
    _appsStale = false;
    _dropDynamicApps(notify: notify);
    _markHome();
  }

  void _markHome({HomePart? answered}) {
    _homeParts.update({
      if (_today.value != null) HomePart.today,
      if (_newPhotos.value != null) HomePart.photos,
      if (_recent.value.isNotEmpty) HomePart.files,
    }, answered: answered);
    _homeStale.value =
        (_todayStale && _today.value != null) ||
        (_recentStale && _recent.value.isNotEmpty) ||
        (_photosStale && _newPhotos.value != null) ||
        (_appsStale && _dynamicApps.isNotEmpty);
  }

  /// Reads Home again while it shows; done when its two lists were read.
  Future<void> _readHomeAgain() {
    _homeParts.begin(moving: false);
    final lists = Future.wait([_loadToday(), _loadRecent()]);
    _countPhotos(throttled: false);
    if (_modules.value case final modules? when _modulesFresh) {
      _refreshDynamicApps(modules);
    } else {
      unawaited(_refresh());
    }
    return lists;
  }

  void _dropDynamicApps({bool notify = true}) {
    _dynamicRun++;
    if (_dynamicApps.isEmpty) return;
    if (!notify || !mounted) {
      _dynamicApps = const [];
      return;
    }
    setState(() => _dynamicApps = const []);
  }

  void _refreshDynamicApps(List<ModuleItem> items) {
    if (!_modulesFresh || _refreshPending.value) return;
    _dynamicRun++;
    final run = _dynamicRun;
    if (_dynamicApps.isNotEmpty) setState(() => _dynamicApps = const []);
    final session = widget.session;
    final household = session.tokens.household;
    if (household == null || !_isCurrentHousehold(household)) return;
    final providers = [
      for (final module in dynamicAppProviders(items))
        if (session.tokens.hasScope('${module.id}:read')) module,
    ];
    if (_heldAppsFor != household) _heldApps.clear();
    _heldAppsFor = household;
    _heldApps.removeWhere((id, _) => !providers.any((p) => p.id == id));
    _appsStale = false;
    _markHome();
    if (providers.isEmpty) return;
    bool current() =>
        mounted &&
        _modulesFresh &&
        !_refreshPending.value &&
        run == _dynamicRun &&
        identical(session, widget.session) &&
        _isCurrentHousehold(household);
    final ids = [for (final provider in providers) provider.id];
    final found = <String, List<DynamicAppEntry>>{};
    for (final provider in providers) {
      unawaited(() async {
        List<DynamicAppEntry>? apps;
        try {
          apps = await readDynamicApps(
            moduleId: provider.id,
            session: session,
            httpClient: _http,
            isCurrent: current,
            onAuthenticationFailure: _endSession,
          );
        } on Object catch (error) {
          // A failed provider keeps its entries cleared and static modules usable, unless
          // only the sign-in was refused.
          if (!current()) return;
          if (_refusedOnly(error, session)) {
            apps = _heldApps[provider.id];
            _appsStale = true;
          } else {
            _heldApps.remove(provider.id);
          }
        }
        if (!current() || apps == null) return;
        _heldApps[provider.id] = apps;
        found[provider.id] = apps;
        setState(() {
          _dynamicApps = [for (final id in ids) ...?found[id]];
        });
        _markHome();
      }());
    }
  }

  Future<void> _openDynamicApp(DynamicAppEntry app) async {
    if (!mounted || _signingOut || _switching != null) return;
    final household = widget.session.tokens.household;
    if (household == null || !_isCurrentHousehold(household)) return;
    if (!_dynamicApps.any((entry) => entry.id == app.id)) return;
    _tabChoices++;
    final modules = _modules.value ?? const <ModuleItem>[];
    final module = modules
        .where((item) => item.id == app.moduleId && declaresDynamicApps(item))
        .firstOrNull;
    if (module == null ||
        !widget.session.tokens.hasScope('${module.id}:read')) {
      _failDynamicApp(app);
      return;
    }
    final path = '/app/${app.id}';
    if (moduleDestination(module) != null) {
      if (widget.nativeModules.containsKey(module.id)) {
        final mount = _nativeMounts[module.id];
        if (mount == null ||
            mount.retired ||
            switch (mount.phase) {
              NativeMountPhase.idle ||
              NativeMountPhase.preparing ||
              NativeMountPhase.ready => true,
              _ => false,
            }) {
          _closeModules();
          setState(() => _open = module.id);
          _nativeMountFor(module.id).openRoute(path);
          return;
        }
      } else if (_webModules.contains(module.id) &&
          widget.loadHostPage != null) {
        final mount = _mounts[module.id];
        if (mount == null ||
            mount.retired ||
            mount.phase != WebMountPhase.unavailable) {
          if (await _showWebRoute(module.id, path)) return;
          if (!mounted || !_isCurrentHousehold(household)) return;
        }
      }
    }
    _failDynamicApp(app);
  }

  void _failDynamicApp(DynamicAppEntry app) {
    if (!mounted) return;
    _toast(HubTexts.of(context).appCannotOpen(app.name), ToastKind.error);
    _refreshDynamicApps(_modules.value ?? const <ModuleItem>[]);
  }

  /// Whether [error] is the server refusing a sign-in that has not ended, which keeps what is
  /// on screen.
  bool _refusedOnly(Object error, AccountSession session) =>
      error is StubeProblem &&
      error.status == 401 &&
      !_ended &&
      !session.tokens.serverConfirmedRevocation;

  void _dropToday() {
    _todayRun++;
    _today.value = null;
    _todayStale = false;
    _markHome();
  }

  /// Reads what is on today. A half that fails is left out, and a refused one keeps the day.
  Future<void> _loadToday() async {
    final session = widget.session;
    final household = session.tokens.household;
    final calendar = _hostsCalendar;
    final tasks = _hostsTasks;
    final known = household != null && (calendar || tasks);
    if (!known || household != _todayFor) _dropToday();
    if (!known) return _markHome(answered: HomePart.today);
    _todayFor = household;
    final run = ++_todayRun;
    bool current() =>
        mounted &&
        run == _todayRun &&
        identical(session, widget.session) &&
        session.tokens.household == household;
    final now = widget.now();
    final zone = await deviceZone();
    if (!current()) return;
    final day = deviceTime(now, zone);
    final api = sessionApiClient(
      session,
      httpClient: _http,
      isCurrent: current,
      onAuthenticationFailure: _endSession,
    );
    var refused = false;
    Future<List<T>> half<T>(Future<List<T>> reading) async {
      try {
        return await reading;
      } on Object catch (error) {
        refused = refused || _refusedOnly(error, session);
        return [];
      }
    }

    final (events, due) = await (
      half<TodayEvent>(
        calendar && zone != null
            ? todaysEvents(api, now: now, day: day, timeZone: zone.name)
            : Future.value(const []),
      ),
      half<TodayTask>(
        tasks
            ? todaysTasks(api, accountId: session.record.accountId, day: day)
            : Future.value(const []),
      ),
    ).wait;
    if (!current()) return;
    _todayStale = refused && _today.value != null;
    if (!_todayStale) {
      _today.value = events.isEmpty && due.isEmpty
          ? null
          : HomeToday(events: events, tasks: due);
    }
    _markHome(answered: HomePart.today);
  }

  void _openTodaysEvent(TodayEvent event) {
    _tabChoices++;
    final contact = event.birthday && _hostsContacts
        ? contactPath(event.id)
        : null;
    final path = eventPath(event.id, '?day=${event.day}');
    if (contact != null) {
      unawaited(_showWebRoute('contacts', contact));
    } else if (path != null) {
      unawaited(_showWebRoute('calendar', path));
    } else {
      _selectDestination('calendar');
    }
  }

  void _openTodaysTask(TodayTask task) {
    _tabChoices++;
    _showTasks('/lists/stube:tasks:list:${task.listId}?task=${task.id}');
  }

  void _dropRecent() {
    _recentRun++;
    _recent.value = const [];
    _recentStale = false;
    _markHome();
  }

  /// Reads the files Home lists. A read that fails lists none, and a refused one keeps them.
  Future<void> _loadRecent() async {
    final household = widget.session.tokens.household;
    if (!_hostsFiles || household == null || household != _recentFor) {
      _dropRecent();
    }
    if (!_hostsFiles || household == null) {
      return _markHome(answered: HomePart.files);
    }
    _recentFor = household;
    final run = ++_recentRun;
    final session = widget.session;
    bool current() =>
        mounted &&
        run == _recentRun &&
        widget.session.tokens.household == household;
    var found = const <RecentFile>[];
    try {
      found = await recentFiles(
        session: widget.session,
        httpClient: _http,
        isCurrent: current,
        onAuthenticationFailure: _endSession,
      );
    } on Object catch (error) {
      if (current() && _refusedOnly(error, session)) {
        _recentStale = true;
        _markHome(answered: HomePart.files);
        return;
      }
      // The part stays away; the greeting and the apps do not depend on it.
    }
    if (!current()) return;
    _recentStale = false;
    _recent.value = found;
    _markHome(answered: HomePart.files);
  }

  void _dropNewPhotos() {
    _countTurn++;
    _newPhotosRun++;
    _newestAlbum = null;
    _newPhotos.value = null;
    _photosStale = false;
    _markHome();
  }

  /// Reads the pictures of [_newestAlbum] for Home's card. A read that fails shows no card.
  Future<void> _loadNewPhotos() async {
    final run = ++_newPhotosRun;
    final album = _newestAlbum;
    final session = widget.session;
    final household = session.tokens.household;
    if (household != _photosFor) _newPhotos.value = null;
    _photosFor = household;
    if (album == null || household == null) {
      _newPhotos.value = null;
      _photosStale = false;
      _markHome(answered: HomePart.photos);
      return;
    }
    bool current() =>
        mounted &&
        run == _newPhotosRun &&
        widget.session.tokens.household == household;
    NewPhotos? news;
    final watch = _LastAnswer(_http);
    try {
      news = await readNewPhotos(
        session: widget.session,
        httpClient: watch,
        isCurrent: current,
        onAuthenticationFailure: _endSession,
        albumId: album.id,
        neverOpened: album.neverOpened,
        count: album.count,
      );
    } on Object {
      // The greeting and the apps do not depend on the card.
    }
    if (!current()) return;
    final shown = _newPhotos.value;
    // A card stays over a refused read, and is not redrawn with fewer pictures for one.
    if (watch.refused &&
        !_ended &&
        !session.tokens.serverConfirmedRevocation &&
        shown != null &&
        (news == null || shown.albumId == album.id)) {
      _photosStale = true;
      _markHome(answered: HomePart.photos);
      return;
    }
    _photosStale = false;
    _newPhotos.value = news == null
        ? null
        : HomePhotos(
            albumId: album.id,
            title: album.title,
            count: album.count,
            changedAt: album.changedAt,
            news: news,
          );
    _markHome(answered: HomePart.photos);
  }

  Future<void> _openRecent(RecentFile file) async {
    final household = widget.session.tokens.household;
    final work = _accountWork;
    final choices = _tabChoices;
    // Another tab, or a switch even if it fails: the person has moved on from this file.
    bool current() =>
        mounted &&
        work == _accountWork &&
        choices == _tabChoices &&
        widget.session.tokens.household == household;
    final origin = widget.session.server.origin;
    final error =
        await _filesLinkOpener(
          isCurrent: current,
          showRoute: _showFilesRoute,
        ).open(
          '$origin/app/files/file/${Uri.encodeComponent(file.id)}',
          pasted: false,
        );
    if (error == null || !current()) return;
    _toast(error, ToastKind.error);
  }

  bool _selectTab(ModuleItem module) {
    if (moduleDestination(module) == null) return false;
    _selectDestination(module.id);
    return true;
  }

  /// The app whose page opened a contact, and the route of that contact. While it shows, Back
  /// leads to the app.
  ({String from, String path})? _behind;

  bool _openContact(String from, String path) {
    if (_open != from ||
        from == 'contacts' ||
        !_hostsContacts ||
        !isContactPath(path)) {
      return false;
    }
    unawaited(_showWebRoute('contacts', path));
    if (_open != 'contacts') return false;
    _behind = (from: from, path: path);
    return true;
  }

  /// Whether the setup opened. If not, the module says where else to find it.
  bool _connectPhone(String id) {
    if (!mounted || _open != id || _signingOut || _switching != null) {
      return false;
    }
    final module = _modules.value?.where((m) => m.id == id).firstOrNull;
    final app = module == null
        ? null
        : moduleDestination(
            module,
            language: StubeLanguageScope.tagOf(context),
          );
    return app != null && _openAccountPage(phone: app);
  }

  bool _openAccountPage({
    ModuleDestination? phone,
    MyHousehold? household,
    bool offline = false,
    bool copy = false,
    FilesPlace? place,
    WatchDirect? watch,
    String? paired,
  }) {
    final confirmed = widget.session.tokens.household;
    final home = confirmed ?? paired;
    if (_accountRoute != null) return false;
    if (phone != null && home == null) return false;
    if (household != null && !_isCurrentHousehold(household.id)) return false;
    final session = widget.session;
    final navigator = _navigator = Navigator.of(context);
    late final MaterialPageRoute<void> route;
    bool current() =>
        mounted &&
        identical(widget.session, session) &&
        _accountRoute == route &&
        // Setting up this device is a page above the one for a phone.
        (phone == null ? route.isCurrent : route.isActive) &&
        !_signingOut &&
        _switching == null &&
        (household == null || _isCurrentHousehold(household.id));
    final lifetime = _copyLifetime = copy ? CheckedCopyLifetime() : null;
    bool copying() =>
        lifetime != null &&
        !lifetime.stopped &&
        current() &&
        home != null &&
        _isCurrentHousehold(home);
    route = MaterialPageRoute<void>(
      builder: (context) => lifetime != null
          ? StubeTranslated(
              child: CheckedCopyPage(
                lifetime: lifetime,
                source: DesktopFolder.forSession(
                  session,
                  httpClient: _http,
                  isCurrent: copying,
                  onAuthenticationFailure: _endSession,
                ),
                active: copying,
              ),
            )
          : offline && home != null
          ? StubeTranslated(
              child: MacFolderPage(
                storage: widget.sessions.durableFor(session),
                session: session,
                household: home,
                httpClient: _http,
                isCurrent: () =>
                    current() &&
                    (widget.session.tokens.household ?? paired) == home,
                onAuthenticationFailure: _endSession,
                unconfirmed: confirmed == null,
              ),
            )
          : place != null
          ? StubeTranslated(child: FilesPlacePage(place: place))
          : watch != null
          ? StubeTranslated(child: WatchDirectPage(watch: watch))
          : phone != null
          ? StubeTranslated(
              child: ConnectPhonePage(
                appName: phone.name,
                stepUp: widget.stepUp,
                client: AppPasswordsClient(
                  session: session,
                  household: home!,
                  app: phone.id,
                  httpClient: _http,
                  isCurrent: () => current() && _isCurrentHousehold(home),
                  onAuthenticationFailure: _endSession,
                ),
              ),
            )
          : household == null
          ? StubeTranslated(
              child: SessionsPage(
                client: MySessionsClient(
                  session: session,
                  httpClient: _http,
                  isCurrent: current,
                  onAuthenticationFailure: _endSession,
                ),
              ),
            )
          : StubeTranslated(
              child: HouseholdMembersPage(
                household: household,
                stepUp: widget.stepUp,
                onLeft: () => _leftHousehold(session, household.name),
                client: HouseholdMembersClient(
                  session: session,
                  httpClient: _http,
                  isCurrent: current,
                  onAuthenticationFailure: _endSession,
                ),
              ),
            ),
    );
    _accountRoute = route;
    unawaited(
      navigator.push(route).whenComplete(() {
        lifetime?.stop();
        if (_accountRoute == route) {
          _accountRoute = null;
          _copyLifetime = null;
          if (paired != null && mounted) {
            unawaited(
              session.tokens.household == null ? _findPaired() : _refresh(),
            );
          }
        }
      }),
    );
    return true;
  }

  void _openModules() {
    final household = widget.session.tokens.household;
    final navigator = _navigator = Navigator.of(context);
    final route = MaterialPageRoute<void>(
      builder: (context) => StubeTranslated(
        child: ListenableBuilder(
          listenable: Listenable.merge([_modules, _mountChanges]),
          builder: (context, _) {
            final modules = _modules.value;
            return Scaffold(
              appBar: AppBar(
                title: Text(HubTexts.of(context).appList),
                actions: [
                  ValueListenableBuilder<bool>(
                    valueListenable: _refreshPending,
                    builder: (context, pending, _) => IconButton(
                      tooltip: pending
                          ? HubTexts.of(context).refreshingApps
                          : HubTexts.of(context).refreshApps,
                      onPressed: pending
                          ? null
                          : () {
                              if (!_refreshPending.value) unawaited(_refresh());
                            },
                      icon: pending
                          ? SizedBox.square(
                              dimension: Theme.of(context)
                                  .extension<StubeTokens>()!
                                  .iconMd,
                              child: CircularProgressIndicator(
                                semanticsLabel: HubTexts.of(context)
                                    .refreshingApps,
                              ),
                            )
                          : const Icon(Icons.refresh),
                    ),
                  ),
                ],
              ),
              body: modules == null
                  ? StubeLoading(label: HubTexts.of(context).loading)
                  : ModulesIndex(
                      modules: modules,
                      serverOrigin: widget.session.server.origin,
                      hostModeOf: _hostModeOf,
                      openInHub: household == null
                          ? null
                          : (module) {
                              if (!_isCurrentHousehold(household) ||
                                  !context.mounted ||
                                  ModalRoute.isCurrentOf(context) != true ||
                                  !identical(modules, _modules.value) ||
                                  _hostModeOf(module) ==
                                      ModuleHostMode.browser) {
                                return;
                              }
                              if (_selectTab(module)) navigator.pop();
                            },
                      openInBrowser: _openModuleInBrowser,
                      turnOn: household == null
                          ? null
                          : (module) => _turnOn(module, household),
                    ),
            );
          },
        ),
      ),
    );
    _modulesRoute = route;
    unawaited(
      navigator.push(route).whenComplete(() {
        if (_modulesRoute == route) _modulesRoute = null;
      }),
    );
  }

  void _closeModules() {
    final account = _accountRoute;
    if (account != null && account.isActive) {
      _navigator?.removeRoute(account);
    }
    final route = _modulesRoute;
    if (route != null && route.isActive) _navigator?.removeRoute(route);
    final link = _linkRoute;
    if (link != null && link.isActive) _navigator?.removeRoute(link);
  }

  String _searchQuery = '';

  void _searchHousehold() {
    final household = widget.session.tokens.household;
    if (household == null || _linkRoute != null) return;
    final navigator = _navigator = Navigator.of(context);
    final origin = widget.session.server.origin;
    late final Route<void> route;
    bool current() => _isCurrentHousehold(household) && route.isCurrent;

    String address(SearchItem item) =>
        '$origin/app/${item.type_}/${Uri.encodeComponent(item.id)}';
    ({String title, String label, String icon})? source(
      SearchItem item,
      BuildContext context,
    ) {
      final says = HubTexts.of(context);
      ({String title, String label, String icon}) row(
        String icon,
        String app, [
        String? detail,
        String? title,
      ]) => (
        title: title ?? item.title,
        label: [app, ?detail].join(' · '),
        icon: icon,
      );
      final url = address(item);
      if ((item.type_ == 'files/file' || item.type_ == 'files/folder') &&
          _hostsFiles &&
          FilesLink.parse(url, origin).$1?.id == item.id) {
        // The endings that Files opens as a note.
        final note = RegExp(r'\.(md|markdown)$', caseSensitive: false);
        final isNote = item.type_ == 'files/file' && note.hasMatch(item.title);
        final space = item.sharedSpace;
        return row(
          item.icon,
          says.files,
          isNote ? says.note : null,
          space?.itself ?? false ? says.filesOf(space?.ownerName) : null,
        );
      }
      if (_hostsTasks && _tasksPath(item) != null) {
        final isList = item.type_ == 'tasks/list';
        return row(
          'list',
          says.tasks,
          isList ? says.taskList : null,
          isList ? _firstListName(item, says.tasksTexts) : null,
        );
      }
      if (item.type_ == 'photos/asset' &&
          _photosPath(url) == '/asset/${item.id}') {
        return row('photos', says.photos);
      }
      if (item.type_ == 'photos/album' &&
          _photosPath(url) == '/album/${item.id}') {
        return row('photos', says.photos, says.album);
      }
      if (item.type_ == 'photos/person' &&
          _photosPath(url) == '/person/${item.id}') {
        return row('user', says.photos, says.person);
      }
      final music = switch (item.type_) {
        'music/track' => says.track,
        'music/album' => says.album,
        'music/artist' => says.artist,
        _ => null,
      };
      final kind = item.type_.split('/').last;
      if (music != null &&
          _hostsMusic &&
          musicObjectPath(item.id) == '/$kind/${item.id}') {
        return row('music', says.music, music);
      }
      if (item.type_ == 'contacts/card' &&
          _hostsContacts &&
          contactPath(item.id) != null) {
        // Ends with the address book, Private or Household.
        return row(
          'user',
          says.contacts,
          searchLine(context, item, DateTime.now()),
        );
      }
      if (item.type_ == 'calendar/event' &&
          _hostsCalendar &&
          eventPath(item.id, item.deepLink) != null) {
        // The next day of the event, and its calendar.
        return row(
          'calendar',
          says.calendar,
          searchLine(context, item, DateTime.now()),
          item.line?.untitled ?? false ? says.untitled : null,
        );
      }
      return null;
    }

    route = MaterialPageRoute<void>(
      builder: (_) => HouseholdSearchPage(
        initialQuery: _searchQuery,
        remember: (query) {
          if (current()) _searchQuery = query;
        },
        search: (query, cursor, fresh) => searchHousehold(
          session: widget.session,
          httpClient: _http,
          isCurrent: () => current() && fresh(),
          onAuthenticationFailure: _endSession,
          query: query,
          cursor: cursor,
        ),
        source: source,
        mayKeep: () =>
            !_ended &&
            !widget.session.tokens.serverConfirmedRevocation &&
            _isCurrentHousehold(household),
        open: (item, fresh) async {
          bool active() => current() && fresh();
          if (!active()) return false;
          if (source(item, context) == null) return false;
          switch (item.type_.split('/').first) {
            case 'tasks':
              navigator.pop();
              _showTasks(_tasksPath(item)!);
              return true;
            case 'photos':
              navigator.pop();
              _showPhotos(_photosPath(address(item))!);
              return true;
            case 'music':
              // The bundle reads the item anew and says when it can't.
              navigator.pop();
              unawaited(_showWebRoute('music', musicObjectPath(item.id)!));
              return true;
            case 'contacts':
              navigator.pop();
              unawaited(_showWebRoute('contacts', contactPath(item.id)!));
              return true;
            case 'calendar':
              navigator.pop();
              unawaited(
                _showWebRoute('calendar', eventPath(item.id, item.deepLink)!),
              );
              return true;
            default:
              final error = await _filesLinkOpener(
                isCurrent: active,
                showRoute: _showFilesRoute,
              ).open(address(item), pasted: false);
              if (error != null || !active()) return false;
              navigator.pop();
              return true;
          }
        },
      ),
    );
    _linkRoute = route;
    unawaited(
      navigator.push(route).whenComplete(() {
        if (_linkRoute == route) _linkRoute = null;
      }),
    );
  }

  /// Opens the "Open a link" screen. Its answers belong to this screen: closing it, for any
  /// reason, drops a check that is still running before it can show anything.
  void _openLink({String? sharedText}) {
    final navigator = _navigator = Navigator.of(context);
    final earlier = _linkRoute;
    final replacing = earlier != null && earlier.isCurrent;
    if (earlier != null && earlier.isActive && !replacing) {
      navigator.removeRoute(earlier);
    }
    final household = widget.session.tokens.household;
    final run = ++_linkRun;
    final route = MaterialPageRoute<void>(
      builder: (context) {
        final says = HubTexts.of(context);
        final language = StubeLanguageScope.of(context).tag;
        return OpenLinkPage(
          hostsFiles: _hostsFiles,
          hostsPhotos: _hostsPhotos,
          hostsMusic: _hostsMusic,
          namesItem: (text) => _itemOf(text) != null,
          appNameForAddress: (text) {
            final app = _appForAddress(text);
            return app == null
                ? null
                : moduleDestination(app, language: language)?.name;
          },
          serverOrigin: widget.session.server.origin,
          sharedText: sharedText,
          open: (text) async {
            bool current() =>
                household != null &&
                _isCurrentHousehold(household) &&
                run == _linkRun &&
                context.mounted &&
                ModalRoute.isCurrentOf(context) == true;
            if (!current()) {
              return says.linkInOtherHousehold;
            }

            final module = _appForAddress(text);
            if (module != null) {
              // A browser tab shows its own confirmation. Never launch the pasted URL.
              if (_selectTab(module)) return null;
              return says.appHasNoTab;
            }
            if (_musicPath(text) case final path?) {
              if (await _showWebRoute('music', path)) return null;
              return says.noMusicHere;
            }
            if (_photosPath(text) case final path?) {
              // This page closes itself next; a page opened before that would close instead.
              unawaited(
                ModalRoute.of(context)!.popped.then((_) {
                  if (household != null && _isCurrentHousehold(household)) {
                    _showPhotos(path);
                  }
                }),
              );
              return null;
            }
            if (_itemOf(text) case final page?) {
              if (!_hostsWeb(page.module) &&
                  !widget.nativeModules.containsKey(page.module)) {
                return says.appHasNoTab;
              }
              // As above: this page closes itself next.
              unawaited(
                ModalRoute.of(context)!.popped.then((_) async {
                  if (household != null && _isCurrentHousehold(household)) {
                    await _showPage(page);
                  }
                }),
              );
              return null;
            }
            if (!_hostsFiles) {
              final (file, _) = FilesLink.parse(
                text,
                widget.session.server.origin,
              );
              return file == null ? says.pasteAppAddress : says.noFilesHere;
            }
            return _filesLinkOpener(
              isCurrent: current,
              showRoute: _showFilesRoute,
            ).open(text);
          },
        );
      },
    );
    _linkRoute = route;
    unawaited(
      (replacing ? navigator.pushReplacement(route) : navigator.push(route))
          .whenComplete(() {
            if (_linkRoute == route) {
              _linkRoute = null;
              _linkRun++;
            }
          }),
    );
  }

  FilesLinkOpener _filesLinkOpener({
    required bool Function() isCurrent,
    required Future<bool> Function(String path) showRoute,
  }) => FilesLinkOpener(
    session: widget.session,
    httpClient: _http,
    isCurrent: isCurrent,
    onAuthenticationFailure: _endSession,
    showRoute: showRoute,
    says: HubTexts.of(context),
  );

  void _linksChanged() {
    // Never inside the notifier that fired: `_loaded` is still changing the state it reads.
    scheduleMicrotask(_takeIncomingLink);
  }

  /// Opens the link that waits in [IncomingLinks], once there is a household whose modules are
  /// loaded to check it against and no account change is under way (task 26.1d).
  void _takeIncomingLink() {
    final links = widget.incomingLinks;
    if (!mounted ||
        links == null ||
        _modules.value == null ||
        _problem != null ||
        _switching != null ||
        _signingOut) {
      return;
    }
    final link = links.take();
    if (link != null) unawaited(_openIncomingLink(links, link));
  }

  /// Checks [link] as a pasted link is checked and shows what went wrong as a notice: nothing
  /// is fetched, the text is never repeated, and an answer that arrives after a newer link, a
  /// household switch, a sign-out or disposal opens nothing and says nothing.
  Future<void> _openIncomingLink(IncomingLinks links, String link) async {
    final says = HubTexts.of(context);
    final run = ++_intakeRun;
    bool current() => mounted && run == _intakeRun;
    String? message;
    try {
      final web = PrivateLink.webUrlFromSystem(link);
      if (UniversalLink.looksLike(link)) {
        message = await _openUniversalLink(links, link, current);
      } else if (web == null) {
        message = says.linkNotForHub;
      } else if (_appForAddress(web) case final module?) {
        if (current() && !_selectIncomingTab(module)) {
          message = says.appHasNoTab;
        }
      } else if (musicTrackPath(web, widget.session.server.origin)
          case final path?) {
        if (current()) message = await _openIncomingTrack(path);
      } else if (_photosPath(web) case final path?) {
        if (current()) _showPhotos(path);
      } else if (_pageOf(web) case final page?) {
        if (current() && !await _showPage(page)) message = says.appHasNoTab;
      } else if (widget.loadHostPage == null) {
        message = says.linkRefused(
          FilesLinkRefusal.filesUnsupported,
          host: widget.session.server.origin.host,
        );
      } else {
        message = await _filesLinkOpener(
          isCurrent: current,
          showRoute: (path) async {
            if (!current()) return false;
            // A Settings screen above the tabs would hide the folder that opens below it.
            _closeModules();
            return _showFilesRoute(path);
          },
        ).open(web, pasted: false);
      }
    } on Object {
      message = says.linkNotOpened;
    } finally {
      links.done(link);
    }
    if (message == null || !current()) return;
    final messenger = ScaffoldMessenger.maybeOf(context);
    if (messenger != null && messenger.mounted) {
      showStubeToast(
        messenger,
        message,
        kind: StubeToastKind.error,
        says: StubeTexts.of(context),
      );
    }
  }

  /// Selects an exact app tab or opens a verified Files object. Unsupported
  /// pages go to the browser. Access and server errors stay in Hub.
  Future<String?> _openUniversalLink(
    IncomingLinks links,
    String link,
    bool Function() current,
  ) async {
    final says = HubTexts.of(context);
    final url = UniversalLink.parse(link);
    if (url == null) return says.linkNotForHub;

    final module = _appForAddress(link);
    if (module != null && current() && _selectIncomingTab(module)) return null;
    if (musicTrackPath(link, widget.session.server.origin) case final path?) {
      if (!current()) return null;
      return _openIncomingTrack(path);
    }
    if (_photosPath(link) case final path?) {
      if (current()) _showPhotos(path);
      return null;
    }
    if (_pageOf(link) case final page?) {
      if (!current()) return null;
      return await _showPage(page) ? null : says.appHasNoTab;
    }

    Future<String?> inBrowser() async {
      if (!current()) return null;
      links.browsed(link);
      final opened = await widget.openInBrowser(url);
      return opened ? null : says.linkNotInBrowser;
    }

    final origin = widget.session.server.origin;
    final (files, refusal) = FilesLink.parse(link, origin);
    if (files == null) {
      return fallbackFor(refusal!) == UniversalLinkFallback.browser
          ? inBrowser()
          : says.linkRefused(refusal, host: origin.host, pasted: false);
    }
    if (widget.loadHostPage == null) return inBrowser();

    FilesLinkRefusal? why;
    final message = await _filesLinkOpener(
      isCurrent: current,
      showRoute: (path) async {
        if (!current()) return false;
        // A Settings screen above the tabs would hide the folder that opens below it.
        _closeModules();
        return _showFilesRoute(path);
      },
    ).open(link, pasted: false, onRefusal: (reason) => why = reason);
    final reason = why;
    if (reason != null &&
        fallbackFor(reason) == UniversalLinkFallback.browser) {
      return inBrowser();
    }
    return message;
  }

  /// Stop work tied to the departing household or account.
  void _dropAccountWork() {
    // No frame may come while the window is hidden.
    _offerPage(null);
    _accountWork++;
    _modulesFresh = false;
    _forgetDynamicApps();
    _dropToday();
    _dropRecent();
    _dropNewPhotos();
    _dropNotices();
    _copyLifetime?.stop();
    _searchQuery = '';
    _intakeRun++;
    widget.incomingLinks?.clear();
    _sharedText = null;
    widget.sharedLinks?.clear();
    _dropShares();
  }

  /// Cancels every shared file that waits, is under review or is being uploaded, and deletes every
  /// copy: the household or account it was meant for is going away.
  void _dropShares() {
    _shareRun++;
    final waiting = _filesOffer;
    _filesOffer = null;
    if (waiting != null) unawaited(waiting.source.discard());
    widget.sharedFiles?.clear();
    final review = _share;
    final route = _shareRoute;
    _share = null;
    _shareRoute = null;
    if (review != null) unawaited(review.cancel());
    if (route != null && route.isActive && mounted) {
      _navigator?.removeRoute(route);
    }
  }

  /// Takes what was shared to the app and shows it as soon as the household's modules are known.
  void _takeShared() {
    final text = widget.sharedLinks?.take();
    if (text == null) return;
    _sharedText = text;
    _deliverShared();
  }

  // Match only the exact addresses Modules emits, without fetching a pasted URL.
  ModuleItem? _appForAddress(String text) {
    final address = text.trim();
    final origin = widget.session.server.origin;
    for (final module in _modules.value ?? const <ModuleItem>[]) {
      if (module.enabled &&
          moduleAppUrl(origin, module.id)?.toString() == address) {
        return module;
      }
    }
    return null;
  }

  static const _photosId = 'photos';
  static const _tasksId = 'tasks';

  bool get _hostsPhotos =>
      widget.nativeModules.containsKey(_photosId) &&
      moduleDestinations(_modules.value ?? const <ModuleItem>[])
          .any((m) => m.id == _photosId);

  /// The path in Photos when [text] is a Photos link this household's Photos tab can take.
  String? _photosPath(String text) =>
      _hostsPhotos ? photosLinkPath(text, widget.session.server.origin) : null;

  /// Objects whose links have a reader of their own, which also refuses a malformed id.
  static final _readElsewhere = RegExp(
    '^/(files/(file|folder)|photos/(asset|album|person)|music/track)/',
  );

  /// The page of an enabled app that [text] names, unless its link has its own reader.
  ({String module, String path})? _pageOf(String text) {
    final page = modulePage(
      text,
      widget.session.server.origin,
      _modules.value ?? const <ModuleItem>[],
    );
    return page == null ||
            _readElsewhere.hasMatch('/${page.module}${page.path}')
        ? null
        : page;
  }

  /// The list in Tasks or the appointment in Calendar that [text] names.
  ({String module, String path})? _itemOf(String text) => itemPage(
    text,
    widget.session.server.origin,
    _modules.value ?? const <ModuleItem>[],
  );

  /// Selects the app of [page] and shows its path. False when Hub has no tab that can.
  Future<bool> _showPage(({String module, String path}) page) async {
    final (module: id, :path) = page;
    if (!widget.nativeModules.containsKey(id)) {
      if (!_webModules.contains(id) || !_hostsWeb(id)) return false;
      _closeModules();
      return _showWebRoute(id, path);
    }
    if (!mounted ||
        _signingOut ||
        _switching != null ||
        !moduleDestinations(_modules.value ?? const <ModuleItem>[])
            .any((m) => m.id == id)) {
      return false;
    }
    _closeModules();
    _behind = null;
    setState(() => _open = id);
    // A native app compares ids as text.
    _nativeMountFor(id)
        .openRoute(path.split('/').map(Uri.decodeComponent).join('/'));
    return true;
  }

  /// Selects Photos and shows what [path] names. Photos reads it as this account and says when it can't.
  void _showPhotos(String path) {
    if (!mounted || _signingOut || _switching != null || !_hostsPhotos) return;
    // A Settings screen above the tabs would hide it.
    _closeModules();
    setState(() => _open = _photosId);
    _nativeMountFor(_photosId).openRoute(path);
  }

  Future<String?> _openIncomingTrack(String path) async {
    final says = HubTexts.of(context);
    if (_hostsMusic) {
      _closeModules();
      if (await _showWebRoute('music', path)) return null;
    }
    return says.noMusicHere;
  }

  bool get _hostsTasks =>
      widget.nativeModules.containsKey(_tasksId) &&
      moduleDestinations(_modules.value ?? const <ModuleItem>[])
          .any((m) => m.id == _tasksId);

  /// The name of a first list that nobody renamed. Only such a list comes with
  /// its German name as its text, which German words show.
  String? _firstListName(SearchItem item, TasksTexts says) {
    final name = says.listName(
      item.title,
      private: false,
      first: item.title.toLowerCase(),
    );
    return item.snippet.replaceAll(RegExp('</?b>'), '') == name ? name : null;
  }

  /// The path inside Tasks that a hit opens: one of its lists, at the task that was found. The
  /// server names only the list, because an older Hub knows no other path.
  String? _tasksPath(SearchItem item) {
    final list = _taskLink.firstMatch(item.deepLink)?.group(1);
    return switch (item.type_) {
      'tasks/list' => list,
      'tasks/item' || 'tasks/chore' when list != null =>
        '$list?task=${item.id.split(':').last}',
      _ => null,
    };
  }

  static final _taskLink = RegExp(
    r'^/tasks(/shopping|/chores|/lists/stube:tasks:list:[A-Za-z0-9-]+)'
    r'(?:\?task=[A-Za-z0-9-]+)?$',
  );

  /// Selects Tasks and shows the list [path] names.
  void _showTasks(String path) {
    if (!mounted || _signingOut || _switching != null || !_hostsTasks) return;
    _closeModules();
    setState(() => _open = _tasksId);
    _nativeMountFor(_tasksId).openRoute(path);
  }

  bool _hostsWeb(String id) =>
      widget.loadHostPage != null &&
      moduleDestinations(_modules.value ?? const <ModuleItem>[])
          .any((m) => m.id == id);

  bool get _hostsMusic => _hostsWeb('music');

  String? _musicPath(String text) =>
      _hostsMusic ? musicTrackPath(text, widget.session.server.origin) : null;

  bool get _hostsContacts => _hostsWeb('contacts');

  bool get _hostsCalendar => _hostsWeb('calendar');

  bool get _hostsFiles => _hostsWeb(_filesId);

  /// Opens the shared text on the Open a link screen, for the person to check and open. It waits
  /// for the first list of modules, and is dropped, never kept, when the account is being
  /// changed. App addresses can be reviewed independently of Files.
  void _deliverShared() {
    final text = _sharedText;
    if (text == null) return;
    if (!mounted || _signingOut || _switching != null) {
      _sharedText = null;
      return;
    }
    final modules = _modules.value;
    if (modules == null) {
      // Wait for a read that is running; with none, the list cannot be read and nothing is kept.
      if (!_refreshPending.value) _sharedText = null;
      return;
    }
    _sharedText = null;
    if (!_hostsFiles) {
      final address = addressInMessage(text) ?? text;
      final app = _appForAddress(address);
      if ((app == null || moduleDestination(app) == null) &&
          _photosPath(address) == null &&
          _musicPath(address) == null) {
        final earlier = _linkRoute;
        if (earlier != null && earlier.isActive) {
          _linkRun++;
          _navigator?.removeRoute(earlier);
        }
        ScaffoldMessenger.of(context).showSnackBar(
          SnackBar(content: Text(HubTexts.of(context).noFilesHere)),
        );
        return;
      }
    }
    _openLink(sharedText: text);
  }

  /// Takes the files shared to the app and reviews them as soon as the household's modules are
  /// known (task 26.2d).
  void _takeSharedFiles() {
    final offer = widget.sharedFiles?.take();
    if (offer == null) return;
    final earlier = _filesOffer;
    if (earlier != null) unawaited(earlier.source.discard());
    _filesOffer = offer;
    _deliverSharedFiles();
  }

  /// Opens the review of the shared files. It waits for the first list of modules, and is
  /// dropped, never kept, when the account is being changed or no host takes uploads.
  void _deliverSharedFiles() {
    final offer = _filesOffer;
    if (offer == null) return;
    if (!mounted || _signingOut || _switching != null) {
      _dropShares();
      return;
    }
    if (_modules.value == null) {
      // Wait for a read that is running; with none, the list cannot be read and nothing is kept.
      if (!_refreshPending.value) _dropShares();
      return;
    }
    _filesOffer = null;
    final host = _uploadsHost;
    final household = widget.session.tokens.household;
    if (host == null || household == null) {
      unawaited(offer.source.discard());
      return;
    }
    _openShare(offer, host, household);
  }

  /// Shows the review of [offer]. Its answers belong to this screen: closing it, for any reason,
  /// cancels a running upload and deletes every copy, and a newer share replaces it.
  void _openShare(
    SharedFilesOffer offer,
    SharedUploadsHost host,
    String household,
  ) {
    final navigator = _navigator = Navigator.of(context);
    final earlier = _share;
    final earlierRoute = _shareRoute;
    _shareRun++;
    final run = _shareRun;
    _share = null;
    _shareRoute = null;
    if (earlier != null) unawaited(earlier.cancel());
    if (earlierRoute != null && earlierRoute.isActive) {
      navigator.removeRoute(earlierRoute);
    }
    bool current() =>
        mounted && run == _shareRun && _isCurrentHousehold(household);
    final client = widget.shareUpload == null ? uploadHttpClient() : null;
    final review = ShareReview(
      offer: offer,
      householdId: household,
      readManifest: () => UiManifestClient.forSession(
        widget.session,
        httpClient: _http,
        isCurrent: current,
      ).read(),
      host: host,
      uploader:
          widget.shareUpload ??
          accountUploader(
            session: widget.session,
            httpClient: client!,
            isCurrent: current,
            onAuthenticationFailure: _endSession,
          ).upload,
      isCurrent: current,
    );
    final route = MaterialPageRoute<void>(
      builder: (context) => StubeTranslated(
        child: ShareReviewPage(
          review: review,
          serverHost: widget.session.server.origin.host,
        ),
      ),
    );
    _share = review;
    _shareRoute = route;
    unawaited(
      navigator.push(route).whenComplete(() {
        client?.close();
        if (_shareRoute == route) {
          _shareRoute = null;
          _share = null;
          _shareRun++;
        }
      }),
    );
  }

  /// Whether the account is signed in to [household] and no sign-out or switch is under way.
  bool _isCurrentHousehold(String household) =>
      mounted &&
      !_signingOut &&
      _switching == null &&
      _keeps(widget.session, household);

  /// Whether [session] is still [household]'s. An ended sign-in forgets its household; its
  /// pages still count as current, so their refused request reports the end.
  bool _keeps(AccountSession session, String household) =>
      session.tokens.household == household ||
      session.tokens.serverConfirmedRevocation;

  /// Opens the hosted module's route for [handoff] and gives its page the claims. False, with
  /// nothing shown, when the module is no longer a destination, the account is changing, or its
  /// page is busy and must be left alone.
  Future<bool> _showUploads(UploadsHandoff handoff) async {
    final id = handoff.moduleId;
    if (!_isCurrentHousehold(handoff.householdId) ||
        widget.loadHostPage == null ||
        id != _filesId ||
        !moduleDestinations(_modules.value ?? const <ModuleItem>[])
            .any((module) => module.id == id)) {
      return false;
    }
    final mount = _mountFor(id);
    if (!await mount.offerUploads(handoff)) return false;
    if (!_isCurrentHousehold(handoff.householdId) || mount.retired) {
      return false;
    }
    // A Settings screen above the tabs would hide the page that opens below it.
    _closeModules();
    setState(() => _open = id);
    return true;
  }

  Future<bool> _showFilesRoute(String path) => _showWebRoute(_filesId, path);

  Future<bool> _showWebRoute(String id, String path) async {
    if (!mounted ||
        _signingOut ||
        _switching != null ||
        widget.loadHostPage == null ||
        !_webModules.contains(id) ||
        !moduleDestinations(_modules.value ?? const <ModuleItem>[])
            .any((module) => module.id == id)) {
      return false;
    }
    final mount = _mountFor(id);
    _behind = null;
    setState(() => _open = id);
    await mount.openRoute(path);
    return true;
  }

  @override
  void didChangeAppLifecycleState(AppLifecycleState state) {
    if (state == AppLifecycleState.resumed) {
      _offerClosed = false;
      // The system may have stopped offering the page while Hub was away.
      if (_offered case final page?) unawaited(widget.offerPage(page));
      // The greeting and the ages on Home follow the clock, whatever the reads below say.
      setState(() {});
      _checkFolder();
      if (_open == 'music') unawaited(_mounts[_open]?.refreshRoute());
      unawaited(widget.webSession.settle());
      unawaited(_refresh());
      _readPlace();
      if (_open == _homeId) _homeParts.begin();
      // On Home the card must not outlive the access behind it, so the count is read anew.
      _countPhotos(throttled: _open != _homeId);
      // Read apart from the app list: a file no longer shared must leave even if that fails.
      if (_open == _homeId && _switching == null && !_signingOut) {
        unawaited(_loadToday());
        unawaited(_loadRecent());
      }
      unawaited(_discovery?.refresh(DiscoveryTrigger.foreground));
    } else {
      _stopChecks();
      if (state == AppLifecycleState.paused) _place?.pause();
    }
  }

  /// Set once the server confirms this account left its household, so whichever request
  /// notices the ended sign-in first, the person reads why.
  String? _leftNotice;
  VoidCallback? _withdrawSignInOffer;

  /// The server refused this sign-in although it has not ended. Pages then leave signing in to
  /// the banner.
  var _refused = false;

  late final _http = RefusalWatch(
    () => widget.httpClient,
    onAllAccepted: _acceptedAgain,
  );

  /// Everything refused has loaded again, so nobody has to sign in.
  void _acceptedAgain() {
    if (!mounted || !_refused) return;
    _dropSignInOffer();
    setState(() {
      _refused = false;
      _offerClosed = false;
    });
  }

  /// "Close" keeps the banner away until the person does something again, so that no read of
  /// Hub's own brings it back.
  var _offerClosed = false;

  void _personActed(PointerEvent event) {
    if (event is PointerDownEvent) _offerClosed = false;
  }

  /// A screen reader also reports where its focus goes, which is not the person doing anything.
  void _assistiveActed(SemanticsActionEvent event) {
    if (_assistiveActions.contains(event.type)) _offerClosed = false;
  }

  static const _assistiveActions = {
    SemanticsAction.tap,
    SemanticsAction.longPress,
    SemanticsAction.increase,
    SemanticsAction.decrease,
    SemanticsAction.scrollUp,
    SemanticsAction.scrollDown,
    SemanticsAction.scrollLeft,
    SemanticsAction.scrollRight,
    SemanticsAction.scrollToOffset,
    SemanticsAction.customAction,
    SemanticsAction.setText,
  };

  bool _keyPressed(KeyEvent event) {
    // Not the release of the key that pressed "Close".
    if (event is KeyDownEvent) _offerClosed = false;
    return false;
  }

  Future<void> _leftHousehold(AccountSession session, String household) {
    _leftNotice = HubTexts.signedOutOf(context).leftHousehold(household);
    return _endSession(session);
  }

  /// Ends the account if its sign-in really ended. A server that refuses even a fresh token has
  /// not ended it: Hub offers to sign in again and the person stays. Leaving a household ([_leftNotice])
  /// ends it too, before any request has learned of it.
  Future<void> _endSession(AccountSession session) async {
    final recoveries = _http.recoveries;
    if (_leftNotice == null &&
        !session.tokens.serverConfirmedRevocation &&
        await session.tokens.presence() != TokenPresence.absent) {
      // Looking for the token takes a moment, in which the server may have accepted it again.
      if (recoveries == _http.recoveries) _offerSignIn(session);
      return;
    }
    if (!mounted) return;
    _ended = true;
    _dropSignInOffer();
    _stopChecks();
    _dropAccountWork();
    // A page over this one would keep showing what the account could read.
    _closeModules();
    _retireMounts();
    final custom = widget.onAuthenticationFailure;
    if (custom != null) return custom(session);
    final outcome = await widget.sessions.signOut(session);
    if (mounted && outcome is AccountSignedOut) {
      widget.onSignedOut(
        session.server,
        _leftNotice ?? HubTexts.of(context).signInAgain,
      );
    }
  }

  /// One banner over whichever page is showing, so none needs its own way to sign in again.
  void _offerSignIn(AccountSession session) {
    if (!mounted || !identical(session, widget.session)) return;
    if (!_refused) setState(() => _refused = true);
    // Without an app list the page itself offers it.
    if (_modules.value == null || _offerClosed) return;
    if (_withdrawSignInOffer != null) return;
    final says = HubTexts.of(context);
    final messenger = ScaffoldMessenger.of(context);
    final offer = messenger.showMaterialBanner(
      MaterialBanner(
        content: Text(says.signInAgain),
        actions: [
          TextButton(
            onPressed: () {
              messenger.hideCurrentMaterialBanner();
              widget.onSignInAgain();
            },
            child: Text(says.signInOnceMore),
          ),
          TextButton(
            onPressed: () {
              _offerClosed = true;
              messenger.hideCurrentMaterialBanner();
            },
            child: Text(says.transfers.close),
          ),
        ],
      ),
    );
    void withdraw() {
      if (messenger.mounted) offer.close();
    }

    _withdrawSignInOffer = withdraw;
    unawaited(
      offer.closed.whenComplete(() {
        if (_withdrawSignInOffer == withdraw) _withdrawSignInOffer = null;
      }),
    );
  }

  void _dropSignInOffer() {
    _withdrawSignInOffer?.call();
    _withdrawSignInOffer = null;
  }

  Future<void> _turnOn(ModuleItem module, String household) async {
    final on = await HouseholdModulesClient(
      session: widget.session,
      httpClient: _http,
      isCurrent: () => _isCurrentHousehold(household),
      onAuthenticationFailure: _endSession,
    ).turnOn(module.id);
    if (!_isCurrentHousehold(household)) return;
    // The write's answer shows it on even if reading the list again fails.
    if (_modules.value case final items?) {
      _loaded([for (final item in items) item.id == on.id ? on : item]);
    }
    await _refresh();
  }

  Future<void> _refresh() async {
    _refreshPending.value = true;
    _modulesFresh = false;
    if (_switching != null || _signingOut) return;
    _dropDynamicApps();
    final generation = ++_generation;
    final session = widget.session;
    bool current() =>
        mounted &&
        !_ended &&
        !_signingOut &&
        _switching == null &&
        identical(widget.session, session) &&
        generation == _generation;
    final client = HouseholdModulesClient(
      session: session,
      httpClient: _http,
      isCurrent: current,
      onAuthenticationFailure: _endSession,
    );
    List<ModuleItem> found;
    try {
      found = withApps(await client.listModules());
    } on StubeProblem catch (problem) {
      if (!current()) return;
      _failed(problem);
      return;
    } on Object {
      if (!current()) return;
      _failed(
        const StubeProblem(
          type: 'urn:stube:problem:unavailable',
          title: "Couldn't load your apps",
          status: 503,
        ),
      );
      return;
    } finally {
      if (generation == _generation) {
        _refreshPending.value = false;
        _resumePendingCheck();
        // A restart knows the household only once this request renewed the token.
        if (current() && _place?.account != session.record.accountKey) {
          _readPlace();
        }
      }
    }
    if (!current()) return;
    _modulesFresh = true;
    _loaded(found);
  }

  /// Moves the account to [target] and, once the server moved the token, drops everything read
  /// for the old household and reads the new household's modules.
  ///
  /// Ignore old replies as soon as the switch starts. Even a denied list request must
  /// leave the switching screen in place until the exchange settles.
  Future<HouseholdSwitch> _switchHousehold(MyHousehold target) async {
    if (_switching != null) return HouseholdSwitch.failed;
    final session = widget.session;
    _stopChecks(keepPending: true);
    _dropAccountWork();
    _generation++;
    _retireMounts(notify: false);
    setState(() => _switching = target);
    HouseholdSwitch outcome;
    try {
      outcome = await session.tokens.switchHousehold(target.id);
    } on Object {
      outcome = HouseholdSwitch.failed;
    }
    // The old household's web session goes before its page is uncovered, and only once the token
    // has moved: a refused or failed switch leaves the household, and its web session, as it was.
    final webCleared =
        outcome != HouseholdSwitch.switched || await widget.webSession.clear();
    if (!mounted) return outcome;
    // Invalidate reads started while the old household was covered, too.
    widget.sharedLinks?.clear();
    switch (outcome) {
      case HouseholdSwitch.switched:
        _rememberHousehold();
        _modulesFresh = false;
        setState(() {
          _switching = null;
          _modules.value = null;
          _problem = null;
          _open = _homeId;
        });
        _readPlace();
        ScaffoldMessenger.of(context).showSnackBar(
          SnackBar(
            content: Text(
              webCleared
                  ? HubTexts.of(context).switchedTo(target.name)
                  : HubTexts.of(context).switchedWithDataLeft(target.name),
            ),
          ),
        );
      case HouseholdSwitch.notAMember || HouseholdSwitch.signInRequired:
        setState(() => _switching = null);
      case HouseholdSwitch.failed:
        setState(() => _switching = null);
        if (widget.session.tokens.serverConfirmedRevocation) {
          await _endSession(widget.session);
          return outcome;
        }
    }
    // A switch that did not happen leaves this household, and no load follows to bring its
    // notices, photos and files back.
    if (outcome != HouseholdSwitch.switched) {
      _startNotices();
      if (_open == _homeId) {
        _homeParts.begin();
        _countPhotos(throttled: false);
        unawaited(_loadToday());
        unawaited(_loadRecent());
      }
    }
    _resumePendingCheck();
    // Any refused or failed switch left this household active, but its freshness and launcher
    // entries were dropped for the attempt. Re-read the list once for the session that is still
    // valid so its dynamic apps return; a pending foreground refresh is the same one read.
    final household = widget.session.tokens.household;
    if (mounted &&
        !_ended &&
        !_signingOut &&
        _switching == null &&
        identical(widget.session, session) &&
        !widget.session.tokens.serverConfirmedRevocation &&
        household != null &&
        widget.session.tokens.accessToken != null &&
        _isCurrentHousehold(household)) {
      unawaited(_refresh());
    }
    return outcome;
  }

  bool _mustSignInAgain(StubeProblem problem) =>
      problem.status == 401 || problem.type == 'urn:stube:problem:forbidden';

  /// The paired household, for the local Stop while the apps cannot load.
  String? _paired;

  Future<void> _findPaired() async {
    if (!_mac || !mounted) return;
    final session = widget.session;
    String? found;
    try {
      found = await pairedHousehold(
        session,
        widget.sessions.durableFor(session),
      );
    } on Exception {
      // Nothing to offer.
    }
    if (mounted && identical(widget.session, session)) {
      setState(() => _paired = found);
    }
  }

  void _failed(StubeProblem problem) {
    _modulesFresh = false;
    _dropDynamicApps();
    // A sign-in that ended never gets here: it signs out first. So a 401 is a refusal, which the
    // banner says, and takes nothing away.
    final refused = problem.status == 401;
    if (!refused) _forgetDynamicApps();
    if (_modules.value case final modules?
        when refused || !_mustSignInAgain(problem)) {
      if (refused && _heldAppsFor == widget.session.tokens.household) {
        setState(
          () => _dynamicApps = [
            for (final provider in dynamicAppProviders(modules))
              ...?_heldApps[provider.id],
          ],
        );
        _appsStale = true;
        _markHome();
      }
      if (!refused) {
        ScaffoldMessenger.of(context).showSnackBar(
          SnackBar(content: Text(HubTexts.of(context).appsNotRefreshed)),
        );
      }
      return;
    }
    _dropSignInOffer();
    // Only the paired folder opens over this screen, and it needs no server.
    if (_problem == null || _mustSignInAgain(problem)) _closeModules();
    _retireMounts(notify: false);
    _modules.value = null;
    if (!refused) {
      _dropToday();
      _dropRecent();
      _dropNewPhotos();
    }
    _sharedText = null;
    _dropShares();
    setState(() => _problem = problem);
    unawaited(_findPaired());
  }

  void _rememberHousehold() {
    if (widget.session.tokens.household case final home? when _mac) {
      rememberHousehold(widget.sessions.durableFor(widget.session), home);
    }
  }

  void _loaded(List<ModuleItem> items) {
    _rememberHousehold();
    final language = StubeLanguageScope.of(context).tag;
    final found = moduleDestinations(items);
    final before = _modules.value == null
        ? null
        : moduleDestinations(_modules.value!, language: language);
    var turnedOff = '';
    var open = _open;
    final wasOpen = _open;
    final hadFiles = _hostsFiles;
    final hadToday = (_hostsCalendar, _hostsTasks);
    if (open != _homeId &&
        open != _settingsId &&
        !found.any((m) => m.id == open)) {
      final gone = before?.where((m) => m.id == open);
      turnedOff = gone == null || gone.isEmpty ? '' : gone.first.name;
      open = _homeId;
    }
    _modules.value = items;
    // A module that is no longer a destination (turned off) leaves no web page behind.
    _retireMounts(
      ids: {
        for (final id in [..._mounts.keys, ..._nativeMounts.keys])
          if (!found.any((m) => m.id == id)) id,
      },
      notify: false,
    );
    _refreshOnEntry(open);
    setState(() {
      _problem = null;
      _open = open;
    });
    if (turnedOff.isNotEmpty) {
      ScaffoldMessenger.of(context).showSnackBar(
        SnackBar(content: Text(HubTexts.of(context).turnedOff(turnedOff))),
      );
    }
    _deliverShared();
    _deliverSharedFiles();
    final entered = before == null || wasOpen != _open;
    if (_open == _homeId && entered) _homeParts.begin();
    _countPhotos();
    _startNotices();
    _refreshDynamicApps(items);
    // Read a list when what Home shows changes; a return reads them on its own.
    if (_open == _homeId && (entered || hadFiles != _hostsFiles)) {
      unawaited(_loadRecent());
    }
    if (_open == _homeId &&
        (entered || hadToday != (_hostsCalendar, _hostsTasks))) {
      unawaited(_loadToday());
    }
  }

  /// The page last offered to the person's other devices.
  Uri? _offered;

  /// The address of the open page, or null when there is none to continue elsewhere.
  Uri? _openPage() {
    if (_ended || _signingOut || _switching != null || _problem != null) {
      return null;
    }
    for (final module in _modules.value ?? const <ModuleItem>[]) {
      if (module.id != _open || moduleDestination(module) == null) continue;
      final route = _mounts[_open]?.route ?? _nativeMounts[_open]?.route ?? '/';
      return handoffAddress(widget.session.server.origin, module, route);
    }
    return null;
  }

  void _offerPage(Uri? page) {
    if (page == _offered) return;
    _offered = page;
    unawaited(widget.offerPage(page));
  }

  @override
  Widget build(BuildContext context) {
    // Every change of tab, route, household or sign-in rebuilds the shell.
    WidgetsBinding.instance.addPostFrameCallback((_) {
      if (mounted) _offerPage(_openPage());
    });
    final problem = _problem;
    if (problem != null) {
      final says = HubTexts.of(context);
      return StubeTranslated(
        child: Scaffold(
          body: SafeArea(
            child: Column(
              children: <Widget>[
                Expanded(
                  child: StubeScrollWhenTall(
                    child: StubeProblemView(
                      problem: problem,
                      unanswered: says.appsNotLoaded,
                      onRetry: _mustSignInAgain(problem)
                          ? null
                          : () => unawaited(_refresh()),
                    ),
                  ),
                ),
                if (_mustSignInAgain(problem))
                  Padding(
                    padding: EdgeInsets.all(
                      Theme.of(context).extension<StubeTokens>()!.space4,
                    ),
                    child: FilledButton(
                      onPressed: widget.onSignInAgain,
                      child: Text(says.signInOnceMore),
                    ),
                  ),
                if (_paired case final paired?)
                  Padding(
                    padding: EdgeInsets.all(
                      Theme.of(context).extension<StubeTokens>()!.space4,
                    ),
                    child: TextButton(
                      onPressed: () =>
                          _openAccountPage(offline: true, paired: paired),
                      child: Text(says.openOfflineFolder),
                    ),
                  ),
              ],
            ),
          ),
        ),
      );
    }
    final items = _modules.value;
    if (items == null) {
      return Scaffold(body: StubeLoading(label: HubTexts.of(context).loading));
    }
    final modules = moduleDestinations(
      items,
      language: StubeLanguageScope.of(context).tag,
    );
    final enabled = items.where((module) => module.enabled).length;
    final hostsFiles = _hostsFiles;
    final says = HubTexts.of(context);
    final searchable = [
      if (hostsFiles) says.files,
      if (_hostsPhotos) says.photos,
      if (_hostsMusic) says.music,
      if (_hostsTasks) says.tasks,
      if (_hostsCalendar) says.calendar,
      if (_hostsContacts) says.contacts,
    ];
    final hasAppAddress = modules.any(
      (m) => moduleAppUrl(widget.session.server.origin, m.id) != null,
    );
    final settings = SignedInPage(
      session: widget.session,
      // Without web pages Notes never ran here.
      kept: widget.loadHostPage == null
          ? null
          : KeptText(widget.session.server.origin),
      onOpenNotes: _hostsWeb('notes')
          ? () => _selectDestination('notes')
          : null,
      sessions: widget.sessions,
      onSignedOut: widget.onSignedOut,
      onSigningOutChanged: (busy) {
        if (busy) {
          _stopChecks();
          _dropAccountWork();
          _retireMounts(notify: false);
        }
        setState(() => _signingOut = busy);
        if (busy) {
          _generation++;
        } else if (_refreshPending.value) {
          WidgetsBinding.instance.addPostFrameCallback((_) {
            if (mounted) unawaited(_refresh());
          });
        }
      },
      household: HouseholdSwitcher(
        key: ValueKey(widget.session.record.accountKey),
        session: widget.session,
        httpClient: _http,
        switchTo: _switchHousehold,
        openMembers: (household) => _openAccountPage(household: household),
        onSignInAgain: widget.onSignInAgain,
        refused: _refused,
        onAuthenticationFailure: _endSession,
      ),
      extra: Column(
        crossAxisAlignment: CrossAxisAlignment.stretch,
        children: <Widget>[
          StubeValueTile(
            icon: 'grid',
            title: says.apps,
            value: says.appsOn(enabled),
            onTap: _openModules,
          ),
          if (searchable.isNotEmpty)
            StubeValueTile(
              icon: 'search',
              title: says.searchHousehold,
              value: searchable.length == 1
                  ? searchable.single
                  : says.both(
                      searchable.take(searchable.length - 1).join(', '),
                      searchable.last,
                    ),
              onTap: _searchHousehold,
            ),
          StubeValueTile(
            icon: 'key',
            title: says.sessions,
            value: says.sessionsMeaning,
            onTap: _openAccountPage,
          ),
          _placeTile(items),
          _watchTile(items),
          if (defaultTargetPlatform == TargetPlatform.macOS &&
              widget.session.tokens.household != null)
            StubeValueTile(
              icon: 'cloud-off',
              title: says.offlineFolder,
              value: says.offlineFolderMeaning,
              onTap: () => _openAccountPage(offline: true),
            ),
          if (hostsFiles &&
              defaultTargetPlatform == TargetPlatform.macOS &&
              widget.session.tokens.household != null)
            StubeValueTile(
              icon: 'download',
              title: says.checkedCopy,
              value: says.checkedCopyMeaning,
              onTap: () => _openAccountPage(copy: true),
            ),
          if (hostsFiles || hasAppAddress)
            StubeValueTile(
              icon: 'link',
              title: says.openLink,
              value: says.openLinkMeaning(files: hostsFiles),
              onTap: _openLink,
            ),
          BackupHealth(
            key: ValueKey(widget.session),
            session: widget.session,
            httpClient: _http,
            onAuthenticationFailure: _endSession,
          ),
          const StubeLanguageTile(icon: 'language'),
          const StubeLicensesTile(appName: 'Stube Hub'),
        ],
      ),
    );
    final byId = {for (final module in items) module.id: module};
    final covered = _signingOut || _switching != null;
    bool hosted(ModuleDestination module) =>
        widget.loadHostPage != null && _webModules.contains(module.id);
    bool native(ModuleDestination module) =>
        widget.nativeModules.containsKey(module.id);
    if (widget.nativeModules.containsKey(_open)) {
      _visitedNative.add(_open);
    }
    bool visited(ModuleDestination module) =>
        native(module) && _visitedNative.contains(module.id);
    final account = widget.session.record;
    final bell = [
      if (_notices case final notices?)
        NotificationsBell(
          unread: notices.unread,
          onPressed: _openNotices,
          onShownAgain: () => unawaited(notices.count(throttled: true)),
        ),
    ];
    String? nameOf(String id) => [
      for (final module in modules)
        if (module.id == id) module.name,
    ].firstOrNull;
    final home = HomePage(
      name: account.name?.trim() ?? '',
      now: widget.now,
      household: HouseholdSwitcher(
        // A switch starts the row over, even when no frame was drawn in between.
        key: ValueKey((account.accountKey, widget.session.tokens.household)),
        compact: true,
        session: widget.session,
        httpClient: _http,
        switchTo: _switchHousehold,
        openMembers: (household) => _openAccountPage(household: household),
        onSignInAgain: widget.onSignInAgain,
        refused: _refused,
        onAuthenticationFailure: _endSession,
      ),
      actions: [
        ...bell,
        IconButton(
          tooltip: says.accountAndSettings,
          onPressed: () => _selectDestination(_settingsId),
          icon: const StubeIcon('user'),
        ),
      ],
      stale: _homeStale,
      onRetry: () => unawaited(_readHomeAgain()),
      onRefresh: _readHomeAgain,
      onNewDay: () => unawaited(_loadToday()),
      parts: _homeParts,
      today: _today,
      todayApps: (
        calendar: _hostsCalendar ? nameOf('calendar') : null,
        tasks: _hostsTasks ? nameOf(_tasksId) : null,
      ),
      openEvent: _openTodaysEvent,
      openTask: _openTodaysTask,
      openApp: _selectDestination,
      photos: _newPhotos,
      openAlbum: (photos) => _showPhotos('/album/${photos.albumId}'),
      recent: _recent,
      openFile: (file) => unawaited(_openRecent(file)),
      tiles: [
        for (final module in modules)
          HomeTile(
            id: module.id,
            label: module.name,
            icon: module.icon,
            onTap: () => _selectDestination(module.id),
          ),
        for (final app in _dynamicApps)
          HomeTile(
            id: app.id,
            label: app.name,
            icon: app.icon,
            onTap: () => unawaited(_openDynamicApp(app)),
          ),
        if (searchable.isNotEmpty)
          HomeTile(
            id: 'search',
            label: says.search,
            icon: 'search',
            onTap: _searchHousehold,
          ),
      ],
      empty: modules.isEmpty ? says.noApps : null,
    );
    final destinations = <StubeDestination>[
      StubeDestination(
        id: _homeId,
        label: says.home,
        icon: 'household',
        page: home,
      ),
      for (final module in modules)
        StubeDestination(
          id: module.id,
          label: module.name,
          icon: module.icon,
          titled:
              !_opensInBrowser(module.id) &&
              // The page of Contacts has its name as a heading.
              !(module.id == 'contacts' &&
                  _hostModeOf(byId[module.id]!) == ModuleHostMode.web),
          // A hosted module's webview stays mounted while another destination is open.
          // Constant, so the pages keep one place in the tree while one is built or dropped.
          keepAlive: hosted(module) || native(module),
          newCount: module.id == _photosId ? _photosCount : null,
          // iOS and macOS have no system Back, so a file opened in Files needs one here.
          onBack: _backInside(module.id),
          page: native(module)
              ? covered || !visited(module)
                    ? const SizedBox.shrink()
                    : NotificationListener<StubePageBarNotification>(
                        onNotification: (notice) {
                          setState(
                            () => notice.covers
                                ? _ownBars[module.id] = _nativeMountFor(
                                    module.id,
                                  )
                                : _ownBars.remove(module.id),
                          );
                          return true;
                        },
                        child: _underOneBar(
                          module.id,
                          bell,
                          NativeModulePage(
                            key: ValueKey<String>(module.id),
                            mount: _nativeMountFor(module.id),
                            module: byId[module.id]!,
                            serverName: widget.session.server.info.name,
                            serverOrigin: widget.session.server.origin,
                            openInBrowser: _openModuleInBrowser,
                            onSignInAgain: widget.onSignInAgain,
                            refused: _refused,
                          ),
                        ),
                      )
              : hosted(module)
              ? covered
                    ? const SizedBox.shrink()
                    : HostedModulePage(
                        key: ValueKey<String>(module.id),
                        mount: _mountFor(module.id),
                        module: byId[module.id]!,
                        serverName: widget.session.server.info.name,
                        serverOrigin: widget.session.server.origin,
                        openInBrowser: _openModuleInBrowser,
                        holdsReadScope: () =>
                            widget.session.tokens.hasScope('${module.id}:read'),
                        onSignInAgain: widget.onSignInAgain,
                        refused: _refused,
                      )
              : ModuleBrowserLanding(
                  key: ValueKey<String>(module.id),
                  module: byId[module.id]!,
                  serverName: widget.session.server.info.name,
                  serverOrigin: widget.session.server.origin,
                  openInBrowser: _openModuleInBrowser,
                ),
        ),
      StubeDestination(
        id: _settingsId,
        label: says.settings,
        icon: 'settings',
        title: says.settings,
        page: settings,
      ),
    ];
    final ids = [_homeId, for (final module in modules) module.id, _settingsId];
    final current = ids.indexOf(_open).clamp(0, ids.length - 1);
    return _coverDuringAccountChange(
      StubeTranslated(
        child: StubeScaffold(
          actions: [
            // Home has a tile for it. A wide window has one search to a page.
            if (searchable.isNotEmpty &&
                !(StubeScaffold.isWide(context) &&
                    // Settings has a row for it.
                    (_open == _settingsId ||
                        _searchesInPage.contains(_open) &&
                            !_opensInBrowser(_open))))
              IconButton(
                tooltip: says.searchHousehold,
                onPressed: _searchHousehold,
                icon: const StubeIcon('search'),
              ),
            ...bell,
          ],
          // Home draws its own top line.
          showBar: ids[current] != _homeId && !_drawsBar(ids[current]),
          destinations: destinations,
          current: current,
          onSelected: (index) => _selectDestination(ids[index]),
          aboveNavigation: _progressTray(modules),
        ),
      ),
    );
  }

  /// On a phone the Library's row is the whole bar of the Photos tab: it has the photo search, and
  /// takes the [bell] from Hub's bar.
  Widget _underOneBar(String id, List<Widget> bell, Widget page) =>
      id == _photosId
      ? Builder(
          builder: (context) => PhotosRowAsBar(
            replacesBar: !StubeScaffold.isWide(context),
            actions: bell,
            child: page,
          ),
        )
      : page;

  VoidCallback? _backInside(String id) {
    final mount = _mounts[id];
    final behind = _behind;
    if (id == 'contacts' && behind != null && mount?.route == behind.path) {
      return () {
        _behind = null;
        if (mount!.canGoBack) unawaited(mount.goBack());
        setState(() => _open = behind.from);
      };
    }
    if (mount == null || !mount.canGoBack) return null;
    return () => unawaited(mount.goBack());
  }

  /// Keep Settings mounted until sign-out or a household change finishes.
  Widget _coverDuringAccountChange(Widget page) {
    final target = _switching;
    final covered = _signingOut || target != null;
    final back = _backInside(_open);
    return PopScope(
      // Back inside hosted Files goes to the previous folder before it leaves Hub (task 25.6).
      canPop: back == null,
      onPopInvokedWithResult: (didPop, _) {
        if (!didPop) back?.call();
      },
      child: _coverStack(page, target, covered),
    );
  }

  Widget _coverStack(Widget page, MyHousehold? target, bool covered) {
    return Stack(
      children: <Widget>[
        Positioned.fill(
          child: ExcludeFocus(
            excluding: covered,
            child: ExcludeSemantics(excluding: covered, child: page),
          ),
        ),
        if (covered)
          Positioned.fill(
            child: AbsorbPointer(
              child: Material(
                color: Theme.of(context).colorScheme.surface,
                child: StubeLoading(
                  label: target == null
                      ? HubTexts.of(context).signingOut
                      : HubTexts.of(context).switchingTo(target.name),
                ),
              ),
            ),
          ),
      ],
    );
  }
}

/// Notes whether the latest answer of one read was a refused sign-in.
final class _LastAnswer extends http.BaseClient {
  _LastAnswer(this.inner);

  final http.Client inner;

  /// Whether the latest answer was a 401.
  bool refused = false;

  @override
  Future<http.StreamedResponse> send(http.BaseRequest request) async {
    final response = await inner.send(request);
    refused = response.statusCode == 401;
    return response;
  }
}
