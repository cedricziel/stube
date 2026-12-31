import 'dart:async';

import 'package:flutter/foundation.dart' show ValueListenable;
import 'package:http/http.dart' as http;
import 'package:material_ui/material_ui.dart';
import 'package:stube_core/stube_core.dart';
import 'package:stube_photos/stube_photos.dart';
import 'package:stube_ui/stube_ui.dart';

import 'backup_pill.dart' show BackupSummary, WaitingToBackUp;
import 'photos_library_navigation.dart';
import 'photos_settings_page.dart';
import 'photos_sign_out.dart';
import 'texts/photos_texts.dart';

/// A saved account that Settings offers to switch to.
typedef SignedInAccountChoice = ({
  String accountKey,
  String label,
  String name,
  String? email,
  String address,
  String? explanation,
  VoidCallback? onSelected,
});

/// Where a signed-in person lands.
class SignedInScreen extends StatefulWidget {
  /// Creates the screen for [session].
  const SignedInScreen({
    required this.session,
    this.httpClient,
    this.isSessionActive,
    this.onAuthenticationFailure,
    this.onReauthenticate,
    this.now,
    this.retryDeadline,
    this.onRetryAfter,
    this.copies,
    this.filledByBackup,
    this.onSignOut,
    this.notice,
    this.accountChoices = const [],
    this.libraryContentBuilder,
    this.countNewAlbums = true,
    this.onLibraryReturned,
    this.onLibraryWillHide,
    this.searchOffered,
    this.onSearch,
    this.onBackup,
    this.backupPill,
    this.backupSummary,
    this.backupRunning,
    this.backupChanges,
    this.waitingToBackUp,
    this.sharedStillAdding,
    this.importsOffered,
    this.onImports,
    this.aboveNavigation,
    this.recoveryOffered,
    this.onRecoverImports,
    this.busy = false,
    super.key,
  });

  /// The signed-in account.
  final AccountSession session;

  /// The app's shared client for authenticated Photos requests.
  final http.Client? httpClient;

  /// Confirms requests and auth callbacks still belong to the active app session.
  final bool Function(AccountSession session)? isSessionActive;

  /// Routes an expired account through account-scoped sign-out and recovery.
  final Future<void> Function(AccountSession session)? onAuthenticationFailure;

  /// Signs in again in place, keeping the account, once the server ended its session.
  final void Function(AccountSession session)? onReauthenticate;

  /// Clock used by album retry countdowns, with wall time as the default.
  final DateTime Function()? now;

  /// Latest session-scoped owner album retry deadline.
  final DateTime? Function(AccountSession session)? retryDeadline;

  /// Records a server retry deadline for this account and server.
  final void Function(AccountSession session, DateTime deadline)? onRetryAfter;

  /// Saves a photo opened from an album to this device.
  final PhotosSendCopyService? copies;

  /// Whether backup on this phone puts new photos into an album of the account.
  final Future<bool> Function(AccountSession session, String album)?
  filledByBackup;

  /// Confirms and signs out this active session only.
  final Future<void> Function(AccountSession session)? onSignOut;

  /// Said quietly under the greeting, for example that a choice could not be saved.
  final String? notice;

  /// Accounts available from the saved account restore.
  final List<SignedInAccountChoice> accountChoices;

  /// Whether the Albums tab counts albums with something new. Tests that time the token
  /// requests of something else turn it off.
  final bool countNewAlbums;

  /// Optional signed-in Library content. Unset until a real content loader is available.
  final Widget Function(AccountSession session)? libraryContentBuilder;

  /// Called after the active account deliberately returns from Albums to Library.
  final void Function(AccountSession session)? onLibraryReturned;

  /// Invalidates pending Library work before Albums becomes visible.
  final void Function(AccountSession session)? onLibraryWillHide;

  /// Whether the Library offers Search for [session] now; null offers none.
  final ValueListenable<bool>? Function(AccountSession session)? searchOffered;

  /// Opens the search screen for [session].
  final void Function(AccountSession session, {required bool focusQuery})?
  onSearch;

  /// Opens the Backup screen for [session]; null offers none.
  final void Function(AccountSession session)? onBackup;

  /// The pill that says how the account's backup stands.
  final Widget Function(AccountSession session)? backupPill;

  /// How the backup stands, for its row in Settings; null shows no state.
  final Future<BackupSummary?> Function(AccountSession session)? backupSummary;

  /// Whether a backup run goes, and what tells when one started or ended.
  final bool Function(AccountSession session)? backupRunning;

  /// Changes when a run started or ended.
  final Listenable? backupChanges;

  /// How many items wait to be backed up, for the sign-out question; null when it cannot say.
  final Future<WaitingToBackUp?> Function(AccountSession session)?
  waitingToBackUp;

  /// Whether shared items are still being added; null when it cannot say.
  final Future<bool?> Function(AccountSession session)? sharedStillAdding;

  /// Whether [session] has imports to show; null, or a listenable that is false, offers none.
  final ValueListenable<bool>? Function(AccountSession session)? importsOffered;

  /// Opens the Imports screen for [session]; null offers none.
  final void Function(AccountSession session)? onImports;

  /// What sits above the Library's navigation: a backup notice and the shares that run; null for
  /// nothing.
  final Widget? aboveNavigation;

  /// The session the app offers to remove unfinished import copies for (an account whose import
  /// is closed because what a sign-out left is unknown); null, or a listenable holding null or
  /// another session, offers none for this one.
  final ValueListenable<AccountSession?>? recoveryOffered;

  /// Asks to remove [session]'s unfinished import copies; the app confirms and does it.
  final void Function(AccountSession session)? onRecoverImports;

  /// Whether an account action is already running.
  final bool busy;

  @override
  State<SignedInScreen> createState() => _SignedInScreenState();
}

class _SignedInScreenState extends State<SignedInScreen> {
  MaterialPageRoute<void>? _settingsRoute;
  NavigatorState? _settingsNavigator;
  AccountSession? _settingsSession;
  MaterialPageRoute<void>? _closingSettingsRoute;
  DialogRoute<bool>? _signOutConfirmationRoute;
  NavigatorState? _signOutNavigator;
  AccountSession? _signOutSession;
  var _signOutConfirmationCompleting = false;
  var _routesDismissing = false;
  var _routeDismissalGeneration = 0;
  final _albumFinds = ValueNotifier(0);
  final _newAlbum = PhotosNewAlbumAction();
  final _libraryRequests = ValueNotifier(0);

  /// The counts for the Albums tab, where there is one.
  PhotosNewAlbums? _newAlbums;

  void _bindNewAlbums() {
    final session = widget.session;
    final client = widget.httpClient;
    final wanted =
        client != null &&
        widget.isSessionActive != null &&
        widget.onAuthenticationFailure != null &&
        widget.libraryContentBuilder != null &&
        widget.countNewAlbums;
    final bound = _newAlbums;
    if (wanted &&
        identical(bound?.session, session) &&
        identical(bound?.httpClient, client)) {
      return;
    }
    bound?.dispose();
    _newAlbums = !wanted
        ? null
        : (PhotosNewAlbums(
            session: session,
            httpClient: client,
            isCurrent: () => _isCurrentSession(session),
          )..start());
  }

  @override
  void initState() {
    super.initState();
    _bindNewAlbums();
  }

  AccountSession get session => widget.session;
  http.Client? get httpClient => widget.httpClient;
  bool Function(AccountSession session)? get isSessionActive =>
      widget.isSessionActive;
  Future<void> Function(AccountSession session)? get onAuthenticationFailure =>
      widget.onAuthenticationFailure;
  DateTime Function()? get now => widget.now;
  DateTime? Function(AccountSession session)? get retryDeadline =>
      widget.retryDeadline;
  void Function(AccountSession session, DateTime deadline)? get onRetryAfter =>
      widget.onRetryAfter;
  Future<void> Function(AccountSession session)? get onSignOut =>
      widget.onSignOut;
  String? get notice => widget.notice;
  List<SignedInAccountChoice> get accountChoices => widget.accountChoices;
  Widget Function(AccountSession session)? get libraryContentBuilder =>
      widget.libraryContentBuilder;
  bool get busy => widget.busy;

  @override
  void didUpdateWidget(covariant SignedInScreen oldWidget) {
    super.didUpdateWidget(oldWidget);
    _bindNewAlbums();
    if (!identical(oldWidget.session, widget.session) ||
        !(widget.isSessionActive?.call(widget.session) ?? true) ||
        (!oldWidget.busy && widget.busy) ||
        !_sameChoices(oldWidget.accountChoices, widget.accountChoices) ||
        (oldWidget.onSignOut == null) != (widget.onSignOut == null)) {
      _scheduleDismissOwnedRoutes();
    } else if (_settingsRoute case final route?) {
      // The page is a route of its own: it hears of new words only when told.
      WidgetsBinding.instance.addPostFrameCallback((_) {
        if (mounted && identical(_settingsRoute, route)) {
          route.changedExternalState();
        }
      });
    }
  }

  @override
  void dispose() {
    _scheduleDismissOwnedRoutes();
    _albumFinds.dispose();
    _newAlbum.dispose();
    _libraryRequests.dispose();
    _newAlbums?.dispose();
    super.dispose();
  }

  bool _isCurrentSession(AccountSession expected) =>
      mounted &&
      identical(widget.session, expected) &&
      (widget.isSessionActive?.call(expected) ?? true);

  bool _ownsSettings(MaterialPageRoute<void> route, AccountSession expected) {
    final navigator = _settingsNavigator;
    return identical(_settingsRoute, route) &&
        !identical(_closingSettingsRoute, route) &&
        identical(_settingsSession, expected) &&
        navigator?.mounted == true &&
        identical(route.navigator, navigator) &&
        route.isActive &&
        route.isCurrent &&
        _isCurrentSession(expected);
  }

  static bool _sameChoices(
    List<SignedInAccountChoice> left,
    List<SignedInAccountChoice> right,
  ) {
    if (left.length != right.length) return false;
    for (var index = 0; index < left.length; index++) {
      final a = left[index];
      final b = right[index];
      if (a.accountKey != b.accountKey ||
          a.name != b.name ||
          a.email != b.email ||
          a.address != b.address ||
          (a.explanation == null) != (b.explanation == null) ||
          (a.onSelected == null) != (b.onSelected == null)) {
        return false;
      }
    }
    return true;
  }

  void _scheduleDismissOwnedRoutes() {
    final settingsRoute = _settingsRoute;
    final settingsNavigator = _settingsNavigator;
    final confirmationRoute = _signOutConfirmationRoute;
    final confirmationNavigator = _signOutNavigator;
    _settingsRoute = null;
    _settingsNavigator = null;
    _settingsSession = null;
    _closingSettingsRoute = null;
    _signOutConfirmationRoute = null;
    _signOutNavigator = null;
    _signOutSession = null;
    if (settingsRoute == null && confirmationRoute == null) return;
    final generation = ++_routeDismissalGeneration;
    _routesDismissing = true;
    WidgetsBinding.instance.addPostFrameCallback((_) {
      if (confirmationRoute != null &&
          confirmationNavigator?.mounted == true &&
          confirmationRoute.isActive) {
        confirmationNavigator!.removeRoute(confirmationRoute);
      }
      if (settingsRoute != null &&
          settingsNavigator?.mounted == true &&
          settingsRoute.isActive) {
        settingsNavigator!.removeRoute(settingsRoute);
      }
      if (mounted && generation == _routeDismissalGeneration) {
        _routesDismissing = false;
      }
    });
  }

  @override
  Widget build(BuildContext context) {
    final renderedSession = session;
    final tokens = Theme.of(context).extension<StubeTokens>()!;
    final text = Theme.of(context).textTheme;
    final name = session.record.name?.trim();
    final serverName = session.server.info.name.trim();
    final albums =
        httpClient == null ||
            isSessionActive == null ||
            onAuthenticationFailure == null
        ? null
        : OwnerAlbumsSection(
            key: ObjectKey(session),
            session: session,
            httpClient: httpClient!,
            isSessionActive: isSessionActive!,
            onAuthenticationFailure: onAuthenticationFailure!,
            onReauthenticate: widget.onReauthenticate == null
                ? null
                : () => widget.onReauthenticate!(session),
            onSignInAgain: widget.onReauthenticate == null
                ? null
                : (refused) async => widget.onReauthenticate!(refused),
            retryDeadline: retryDeadline ?? (_) => null,
            onRetryAfter: onRetryAfter ?? (_, _) {},
            copies: widget.copies,
            filledByBackup: widget.filledByBackup == null
                ? null
                : (album) => widget.filledByBackup!(session, album),
            now: now,
            findRequests: _albumFinds,
            newAlbums: _newAlbums,
            newAlbum: libraryContentBuilder == null ? null : _newAlbum,
            fillsPage: libraryContentBuilder != null,
            onBack: libraryContentBuilder == null
                ? null
                : () => _libraryRequests.value++,
          );
    if (libraryContentBuilder case final buildLibrary?) {
      if (albums case final ownerAlbums?) {
        return PhotosLibraryNavigation(
          key: ObjectKey(session),
          library: buildLibrary(session),
          albums: ownerAlbums,
          accountName: name ?? '',
          onAccount: busy
              ? null
              : () => _showSettings(context, renderedSession),
          backupPill: widget.backupPill?.call(renderedSession),
          onLibraryReturned: () =>
              widget.onLibraryReturned?.call(renderedSession),
          onLibraryWillHide: () =>
              widget.onLibraryWillHide?.call(renderedSession),
          notice: notice,
          aboveNavigation: widget.aboveNavigation,
          searchOffered: widget.searchOffered?.call(renderedSession),
          onFindAlbum: () => _albumFinds.value++,
          newAlbum: _newAlbum,
          newAlbums: _newAlbums,
          libraryRequests: _libraryRequests,
          onSearch: widget.onSearch == null
              ? null
              : ({required focusQuery}) =>
                    widget.onSearch!(renderedSession, focusQuery: focusQuery),
        );
      }
    }
    return Scaffold(
      appBar: AppBar(title: const Text('Photos')),
      body: SafeArea(
        child: Center(
          child: ConstrainedBox(
            constraints: BoxConstraints(maxWidth: tokens.breakpointCompact),
            child: ListView(
              padding: EdgeInsets.all(tokens.space4),
              children: <Widget>[
                Semantics(
                  header: true,
                  child: Text(
                    name == null || name.isEmpty
                        ? 'Signed in'
                        : 'Signed in as $name',
                    style: text.titleLarge,
                  ),
                ),
                SizedBox(height: tokens.space4),
                if (accountChoices.isNotEmpty) ...<Widget>[
                  TextButton(
                    onPressed: busy
                        ? null
                        : () => _showSettings(context, renderedSession),
                    style: touchTarget(),
                    child: const Text('Switch account'),
                  ),
                  SizedBox(height: tokens.space2),
                ],
                TextButton(
                  onPressed: busy || onSignOut == null
                      ? null
                      : () => _confirmSignOut(renderedSession),
                  style: touchTarget(),
                  child: const Text('Sign out'),
                ),
                StubeSettingsGroup(
                  title: 'Account details',
                  children: <Widget>[
                    StubeValueTile(
                      title: 'Server',
                      address: true,
                      value: [
                        if (serverName.isNotEmpty) serverName,
                        shownAddress(session.record.server),
                      ].join('\n'),
                      icon: 'info',
                    ),
                  ],
                ),
                if (albums case final ownerAlbums?)
                  StubeSettingsGroup(
                    title: 'Albums',
                    children: <Widget>[ownerAlbums],
                  ),
                StubeSettingsGroup(
                  title: 'Backup',
                  children: <Widget>[
                    StubeValueTile(
                      title: 'Photo backup',
                      value: widget.onBackup == null
                          ? 'Not available yet'
                          : 'What is backed up, and when',
                      icon: 'photos',
                      onTap: widget.onBackup == null || busy
                          ? null
                          : () => _openBackup(renderedSession),
                    ),
                  ],
                ),
                if (widget.importsOffered?.call(renderedSession)
                    case final offered?)
                  ValueListenableBuilder<bool>(
                    valueListenable: offered,
                    builder: (context, shown, _) => !shown
                        ? const SizedBox.shrink()
                        : StubeSettingsGroup(
                            children: <Widget>[
                              StubeValueTile(
                                title: 'Shared photos',
                                value: 'Progress and what was left out',
                                icon: 'photos',
                                onTap: widget.onImports == null || busy
                                    ? null
                                    : () => _openImports(renderedSession),
                              ),
                            ],
                          ),
                  ),
                if (widget.recoveryOffered case final offered?)
                  ValueListenableBuilder<AccountSession?>(
                    valueListenable: offered,
                    builder: (context, offeredFor, _) =>
                        !identical(offeredFor, renderedSession)
                        ? const SizedBox.shrink()
                        : StubeSettingsGroup(
                            title: 'Unfinished imports',
                            children: <Widget>[
                              StubeValueTile(
                                title: 'Remove unfinished imports',
                                value: 'Stube Photos is holding copies it cannot use',
                                icon: 'photos',
                                onTap: widget.onRecoverImports == null || busy
                                    ? null
                                    : () => _recoverImports(renderedSession),
                              ),
                            ],
                          ),
                  ),
                const StubeLicensesTile(appName: 'Stube Photos'),
                if (notice case final said?) ...<Widget>[
                  SizedBox(height: tokens.space4),
                  Semantics(
                    liveRegion: true,
                    child: Text(said, style: text.bodyMedium),
                  ),
                ],
              ],
            ),
          ),
        ),
      ),
    );
  }

  Future<void> _confirmSignOut(
    AccountSession capturedSession, {
    MaterialPageRoute<void>? settings,
  }) async {
    if (!_isCurrentSession(capturedSession) ||
        busy ||
        onSignOut == null ||
        _routesDismissing ||
        _signOutConfirmationRoute != null) {
      return;
    }
    // Over Settings, only from that very page.
    if (!identical(_settingsRoute, settings)) return;
    final navigator = Navigator.of(context, rootNavigator: true);
    // Read while the question is up: it starts with what is true either way.
    final waiting = widget.waitingToBackUp?.call(capturedSession);
    final sharing = widget.sharedStillAdding?.call(capturedSession);
    late final DialogRoute<bool> route;
    route = DialogRoute<bool>(
      context: context,
      barrierLabel: StubeTranslated.materialOf(context)
          .modalBarrierDismissLabel,
      builder: (context) => StubeTranslated(
        child: Builder(
          builder: (context) => StubeConfirmDialog(
            title: PhotosTexts.of(context).signOutQuestion,
            body: PhotosSignOutWords(waiting: waiting, sharing: sharing),
            cancelLabel: StubeTexts.of(context).cancel,
            confirmLabel: StubeTexts.of(context).signOut,
            onCancel: () =>
                _completeSignOutConfirmation(route, navigator, false),
            onConfirm: () =>
                _completeSignOutConfirmation(route, navigator, true),
          ),
        ),
      ),
      themes: InheritedTheme.capture(from: context, to: navigator.context),
      settings: const RouteSettings(name: 'photos.sign-out-confirmation'),
      traversalEdgeBehavior: TraversalEdgeBehavior.closedLoop,
    );
    _signOutConfirmationRoute = route;
    _signOutNavigator = navigator;
    _signOutSession = capturedSession;
    _signOutConfirmationCompleting = false;
    final confirmed = await navigator.push<bool>(route);
    if (!mounted) return;
    final stillOwned =
        identical(_signOutConfirmationRoute, route) &&
        identical(_signOutSession, capturedSession);
    if (!stillOwned) return;
    if (!_isCurrentSession(capturedSession)) {
      _scheduleDismissOwnedRoutes();
      return;
    }
    final signOut = widget.onSignOut;
    final isBusy = widget.busy;
    _clearSignOutConfirmation(route);
    if (confirmed == true && !isBusy && signOut != null) {
      // What the sign-out has to say is said on the Library, not behind Settings.
      if (settings != null) _closeSettings(settings);
      await signOut(capturedSession);
    }
  }

  void _clearSignOutConfirmation(DialogRoute<bool> route) {
    if (!identical(_signOutConfirmationRoute, route)) return;
    _signOutConfirmationRoute = null;
    _signOutNavigator = null;
    _signOutSession = null;
    _signOutConfirmationCompleting = false;
  }

  void _completeSignOutConfirmation(
    DialogRoute<bool> route,
    NavigatorState navigator,
    bool confirmed,
  ) {
    final capturedSession = _signOutSession;
    if (!mounted ||
        capturedSession == null ||
        !_isCurrentSession(capturedSession) ||
        !navigator.mounted ||
        !identical(_signOutNavigator, navigator) ||
        !identical(route.navigator, navigator) ||
        !route.isActive ||
        !route.isCurrent ||
        !identical(_signOutConfirmationRoute, route) ||
        _signOutConfirmationCompleting ||
        _routesDismissing) {
      return;
    }
    _signOutConfirmationCompleting = true;
    navigator.pop(confirmed);
  }

  void _showSettings(
    BuildContext screenContext,
    AccountSession capturedSession,
  ) {
    if (!_isCurrentSession(capturedSession)) return;
    if (!screenContext.mounted ||
        busy ||
        _routesDismissing ||
        _settingsRoute != null ||
        _signOutConfirmationRoute != null) {
      return;
    }
    final navigator = Navigator.of(screenContext);
    late final MaterialPageRoute<void> route;
    route = MaterialPageRoute<void>(
      builder: (_) =>
          StubeTranslated(child: _settingsPage(capturedSession, route)),
      settings: const RouteSettings(name: 'photos.settings'),
    );
    _settingsRoute = route;
    _settingsNavigator = navigator;
    _settingsSession = capturedSession;
    unawaited(
      navigator.push<void>(route).then<void>((_) {
        _clearSettings(route);
      }),
    );
  }

  void _clearSettings(MaterialPageRoute<void> route) {
    if (identical(_settingsRoute, route)) {
      _settingsRoute = null;
      _settingsNavigator = null;
      _settingsSession = null;
    }
    if (identical(_closingSettingsRoute, route)) {
      _closingSettingsRoute = null;
    }
  }

  Widget _settingsPage(
    AccountSession capturedSession,
    MaterialPageRoute<void> route,
  ) {
    if (!_isCurrentSession(capturedSession)) return const SizedBox.shrink();
    // A row acts only from the page in front, for the account it was drawn for.
    VoidCallback? from(VoidCallback? action) => action == null || busy
        ? null
        : () {
            if (_ownsSettings(route, capturedSession) && !busy) action();
          };
    final summary = widget.backupSummary;
    final imports = widget.onImports == null
        ? null
        : widget.importsOffered?.call(capturedSession);
    final recovery = widget.onRecoverImports == null
        ? null
        : widget.recoveryOffered;
    return PhotosSettingsPage(
      key: const ValueKey<String>('photos-settings'),
      name: capturedSession.record.name ?? '',
      serverName: capturedSession.server.info.name,
      serverAddress: canonicalOrigin(capturedSession.record.server).toString(),
      serverVersion: capturedSession.server.info.version,
      now: widget.now ?? DateTime.now,
      backupSummary: summary == null ? null : () => summary(capturedSession),
      backupRunning: widget.backupRunning == null
          ? null
          : () => widget.backupRunning!(capturedSession),
      backupChanges: widget.backupChanges,
      onBackup: from(
        widget.onBackup == null ? null : () => _openBackup(capturedSession),
      ),
      imports: imports,
      onImports: from(() => _openImports(capturedSession)),
      recovery: recovery,
      recoveryFor: capturedSession,
      onRecover: from(() => _recoverImports(capturedSession)),
      accounts: <PhotosSettingsAccount>[
        for (final choice in accountChoices)
          (
            label: choice.label,
            name: choice.name,
            email: choice.email,
            address: choice.address,
            explanation: choice.explanation,
            onTap: choice.onSelected == null || busy
                ? null
                : () => _selectAccountChoice(capturedSession, choice, route),
          ),
      ],
      signOutOffered: onSignOut != null,
      onSignOut: from(
        onSignOut == null
            ? null
            : () =>
                  unawaited(_confirmSignOut(capturedSession, settings: route)),
      ),
    );
  }

  void _selectAccountChoice(
    AccountSession capturedSession,
    SignedInAccountChoice displayedChoice,
    MaterialPageRoute<void> route,
  ) {
    if (!_ownsSettings(route, capturedSession) || busy) return;
    SignedInAccountChoice? currentChoice;
    for (final candidate in accountChoices) {
      if (candidate.accountKey == displayedChoice.accountKey &&
          candidate.name == displayedChoice.name &&
          candidate.email == displayedChoice.email &&
          candidate.address == displayedChoice.address) {
        currentChoice = candidate;
        break;
      }
    }
    final action = currentChoice?.onSelected;
    if (action == null || !_closeSettings(route)) return;
    if (_isCurrentSession(capturedSession) && !busy) {
      action();
    }
  }

  void _openBackup(AccountSession capturedSession) {
    if (_isCurrentSession(capturedSession) && !busy && !_routesDismissing) {
      widget.onBackup?.call(capturedSession);
    }
  }

  void _recoverImports(AccountSession capturedSession) {
    if (_isCurrentSession(capturedSession) && !busy && !_routesDismissing) {
      widget.onRecoverImports?.call(capturedSession);
    }
  }

  void _openImports(AccountSession capturedSession) {
    if (_isCurrentSession(capturedSession) && !busy && !_routesDismissing) {
      widget.onImports?.call(capturedSession);
    }
  }

  bool _closeSettings(MaterialPageRoute<void> route) {
    final navigator = _settingsNavigator;
    final capturedSession = _settingsSession;
    if (!mounted ||
        capturedSession == null ||
        !_isCurrentSession(capturedSession) ||
        !identical(_settingsRoute, route) ||
        identical(_closingSettingsRoute, route) ||
        navigator?.mounted != true ||
        !identical(route.navigator, navigator) ||
        !route.isActive ||
        !route.isCurrent) {
      return false;
    }
    _closingSettingsRoute = route;
    navigator!.pop();
    return true;
  }
}
