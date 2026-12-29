import 'dart:async';

import 'package:flutter/foundation.dart' show ValueListenable;
import 'package:http/http.dart' as http;
import 'package:material_ui/material_ui.dart';
import 'package:stube_core/stube_core.dart';
import 'package:stube_photos/stube_photos.dart';
import 'package:stube_ui/stube_ui.dart';

import 'device_word.dart';
import 'photos_library_navigation.dart';

/// A saved account offered by the signed-in account picker.
typedef SignedInAccountChoice = ({
  String accountKey,
  String label,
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
  ModalBottomSheetRoute<void>? _accountPickerRoute;
  NavigatorState? _accountPickerNavigator;
  AccountSession? _accountPickerSession;
  ModalBottomSheetRoute<void>? _closingAccountPickerRoute;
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

  bool _ownsAccountPicker(
    ModalBottomSheetRoute<void> route,
    AccountSession expected,
  ) {
    final navigator = _accountPickerNavigator;
    return identical(_accountPickerRoute, route) &&
        !identical(_closingAccountPickerRoute, route) &&
        identical(_accountPickerSession, expected) &&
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
          a.label != b.label ||
          a.explanation != b.explanation ||
          (a.onSelected == null) != (b.onSelected == null)) {
        return false;
      }
    }
    return true;
  }

  void _scheduleDismissOwnedRoutes() {
    final pickerRoute = _accountPickerRoute;
    final pickerNavigator = _accountPickerNavigator;
    final confirmationRoute = _signOutConfirmationRoute;
    final confirmationNavigator = _signOutNavigator;
    _accountPickerRoute = null;
    _accountPickerNavigator = null;
    _accountPickerSession = null;
    _closingAccountPickerRoute = null;
    _signOutConfirmationRoute = null;
    _signOutNavigator = null;
    _signOutSession = null;
    if (pickerRoute == null && confirmationRoute == null) return;
    final generation = ++_routeDismissalGeneration;
    _routesDismissing = true;
    WidgetsBinding.instance.addPostFrameCallback((_) {
      if (confirmationRoute != null &&
          confirmationNavigator?.mounted == true &&
          confirmationRoute.isActive) {
        confirmationNavigator!.removeRoute(confirmationRoute);
      }
      if (pickerRoute != null &&
          pickerNavigator?.mounted == true &&
          pickerRoute.isActive) {
        pickerNavigator!.removeRoute(pickerRoute);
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
          onAccount: busy ? null : () => _pickAccount(context, renderedSession),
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
                        : () => _pickAccount(context, renderedSession),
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
                      value: [
                        if (serverName.isNotEmpty) serverName,
                        canonicalOrigin(session.record.server).toString(),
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
                          : 'Set up, back up now and status',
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
                            title: 'Imports',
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
    ModalBottomSheetRoute<void>? closingPicker,
  }) async {
    if (!_isCurrentSession(capturedSession) ||
        busy ||
        onSignOut == null ||
        _routesDismissing ||
        _signOutConfirmationRoute != null) {
      return;
    }
    final pickerRoute = _accountPickerRoute;
    if (pickerRoute != null &&
        (!identical(pickerRoute, closingPicker) ||
            !identical(_closingAccountPickerRoute, pickerRoute))) {
      return;
    }
    if (closingPicker != null &&
        (!identical(pickerRoute, closingPicker) ||
            !identical(_closingAccountPickerRoute, closingPicker))) {
      return;
    }
    final navigator = Navigator.of(context, rootNavigator: true);
    late final DialogRoute<bool> route;
    route = DialogRoute<bool>(
      context: context,
      builder: (_) => AlertDialog(
        scrollable: true,
        title: const Text('Sign out of Stube Photos?'),
        content: Builder(
          builder: (context) {
            final tokens = Theme.of(context).extension<StubeTokens>();
            return Column(
              mainAxisSize: MainAxisSize.min,
              crossAxisAlignment: CrossAxisAlignment.start,
              children: [
                Text(
                  'Stube Photos signs this ${deviceWord()} out and asks Stube '
                  'to end its session, if Stube can be reached. It removes the '
                  'sign-in and the copies kept for viewing from this '
                  '${deviceWord()}. Your backup history stays, so signing in '
                  'again won’t send the same photos and videos again.',
                ),
                SizedBox(height: tokens?.space3 ?? 0),
                const Text(
                  'Anything you shared to Stube Photos that is still being added '
                  'stops. The originals stay where they are, and files already '
                  'added stay in your library.',
                ),
              ],
            );
          },
        ),
        actions: [
          TextButton(
            onPressed: () =>
                _completeSignOutConfirmation(route, navigator, false),
            child: const Text('Cancel'),
          ),
          FilledButton(
            onPressed: () =>
                _completeSignOutConfirmation(route, navigator, true),
            child: const Text('Sign out'),
          ),
        ],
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

  void _pickAccount(
    BuildContext screenContext,
    AccountSession capturedSession,
  ) {
    if (!_isCurrentSession(capturedSession)) return;
    if (!screenContext.mounted ||
        busy ||
        _routesDismissing ||
        _accountPickerRoute != null ||
        _signOutConfirmationRoute != null) {
      return;
    }
    final navigator = Navigator.of(screenContext);
    final localizations = MaterialLocalizations.of(screenContext);
    late final ModalBottomSheetRoute<void> route;
    route = ModalBottomSheetRoute<void>(
      builder: (sheetContext) =>
          _accountPickerSheet(sheetContext, capturedSession, route),
      capturedThemes: InheritedTheme.capture(
        from: screenContext,
        to: navigator.context,
      ),
      barrierLabel: localizations.scrimLabel,
      barrierOnTapHint: localizations.scrimOnTapHint(
        localizations.bottomSheetLabel,
      ),
      isScrollControlled: true,
      useSafeArea: true,
      settings: const RouteSettings(name: 'photos.account-picker'),
    );
    _accountPickerRoute = route;
    _accountPickerNavigator = navigator;
    _accountPickerSession = capturedSession;
    unawaited(
      navigator.push<void>(route).then<void>((_) {
        _clearAccountPicker(route);
      }),
    );
  }

  void _clearAccountPicker(ModalBottomSheetRoute<void> route) {
    if (identical(_accountPickerRoute, route)) {
      _accountPickerRoute = null;
      _accountPickerNavigator = null;
      _accountPickerSession = null;
    }
    if (identical(_closingAccountPickerRoute, route)) {
      _closingAccountPickerRoute = null;
    }
  }

  Widget _accountPickerSheet(
    BuildContext sheetContext,
    AccountSession capturedSession,
    ModalBottomSheetRoute<void> route,
  ) {
    if (!_isCurrentSession(capturedSession)) return const SizedBox.shrink();
    final tokens = Theme.of(sheetContext).extension<StubeTokens>()!;
    final topInset = MediaQuery.viewPaddingOf(sheetContext).top;
    final bottomInset = MediaQuery.viewPaddingOf(sheetContext).bottom;
    return KeyedSubtree(
      key: const ValueKey<String>('photos-account-picker'),
      child: Padding(
        padding: EdgeInsets.only(top: topInset, bottom: bottomInset),
        child: ConstrainedBox(
          constraints: BoxConstraints(
            maxHeight: MediaQuery.sizeOf(sheetContext).height * 0.9,
          ),
          child: Padding(
            padding: EdgeInsets.all(tokens.space4),
            child: Column(
              mainAxisSize: MainAxisSize.min,
              children: [
                Flexible(
                  child: ListView(
                    primary: false,
                    shrinkWrap: true,
                    padding: EdgeInsets.zero,
                    children: [
                      for (final choice in accountChoices)
                        ListTile(
                          title: Text(choice.label),
                          subtitle: choice.explanation == null
                              ? null
                              : Text(choice.explanation!),
                          enabled: choice.onSelected != null && !busy,
                          onTap: choice.onSelected == null || busy
                              ? null
                              : () => _selectAccountChoice(
                                  capturedSession,
                                  choice,
                                  route,
                                ),
                        ),
                    ],
                  ),
                ),
                if (widget.onBackup != null)
                  TextButton(
                    onPressed: busy
                        ? null
                        : () =>
                              _backupFromAccountPicker(capturedSession, route),
                    style: touchTarget(),
                    child: const Text('Backup'),
                  ),
                if (widget.onImports != null)
                  if (widget.importsOffered?.call(capturedSession)
                      case final offered?)
                    ValueListenableBuilder<bool>(
                      valueListenable: offered,
                      builder: (context, shown, _) => !shown
                          ? const SizedBox.shrink()
                          : TextButton(
                              onPressed: busy
                                  ? null
                                  : () => _importsFromAccountPicker(
                                      capturedSession,
                                      route,
                                    ),
                              style: touchTarget(),
                              child: const Text('Imports'),
                            ),
                    ),
                if (widget.onRecoverImports != null)
                  if (widget.recoveryOffered case final offered?)
                    ValueListenableBuilder<AccountSession?>(
                      valueListenable: offered,
                      builder: (context, offeredFor, _) =>
                          !identical(offeredFor, capturedSession)
                          ? const SizedBox.shrink()
                          : TextButton(
                              onPressed: busy
                                  ? null
                                  : () => _recoverFromAccountPicker(
                                      capturedSession,
                                      route,
                                    ),
                              style: touchTarget(),
                              child: const Text('Remove unfinished imports'),
                            ),
                    ),
                if (onSignOut != null)
                  TextButton(
                    onPressed: busy
                        ? null
                        : () =>
                              _signOutFromAccountPicker(capturedSession, route),
                    style: touchTarget(),
                    child: const Text('Sign out'),
                  ),
                TextButton(
                  onPressed: () => _closeAccountPicker(route),
                  child: const Text('Cancel'),
                ),
              ],
            ),
          ),
        ),
      ),
    );
  }

  void _selectAccountChoice(
    AccountSession capturedSession,
    SignedInAccountChoice displayedChoice,
    ModalBottomSheetRoute<void> route,
  ) {
    if (!_ownsAccountPicker(route, capturedSession) || busy) return;
    SignedInAccountChoice? currentChoice;
    for (final candidate in accountChoices) {
      if (candidate.accountKey == displayedChoice.accountKey &&
          candidate.label == displayedChoice.label &&
          candidate.explanation == displayedChoice.explanation) {
        currentChoice = candidate;
        break;
      }
    }
    final action = currentChoice?.onSelected;
    if (action == null || !_closeAccountPicker(route)) return;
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

  void _recoverFromAccountPicker(
    AccountSession capturedSession,
    ModalBottomSheetRoute<void> route,
  ) {
    if (!_ownsAccountPicker(route, capturedSession) ||
        busy ||
        widget.onRecoverImports == null ||
        !_closeAccountPicker(route)) {
      return;
    }
    _recoverImports(capturedSession);
  }

  void _importsFromAccountPicker(
    AccountSession capturedSession,
    ModalBottomSheetRoute<void> route,
  ) {
    if (!_ownsAccountPicker(route, capturedSession) ||
        busy ||
        widget.onImports == null ||
        !_closeAccountPicker(route)) {
      return;
    }
    _openImports(capturedSession);
  }

  void _backupFromAccountPicker(
    AccountSession capturedSession,
    ModalBottomSheetRoute<void> route,
  ) {
    if (!_ownsAccountPicker(route, capturedSession) ||
        busy ||
        widget.onBackup == null ||
        !_closeAccountPicker(route)) {
      return;
    }
    _openBackup(capturedSession);
  }

  void _signOutFromAccountPicker(
    AccountSession capturedSession,
    ModalBottomSheetRoute<void> route,
  ) {
    if (!_ownsAccountPicker(route, capturedSession) ||
        busy ||
        onSignOut == null ||
        !_closeAccountPicker(route)) {
      return;
    }
    if (_isCurrentSession(capturedSession) && !busy) {
      unawaited(_confirmSignOut(capturedSession, closingPicker: route));
    }
  }

  bool _closeAccountPicker(ModalBottomSheetRoute<void> route) {
    final navigator = _accountPickerNavigator;
    final capturedSession = _accountPickerSession;
    if (!mounted ||
        capturedSession == null ||
        !_isCurrentSession(capturedSession) ||
        !identical(_accountPickerRoute, route) ||
        identical(_closingAccountPickerRoute, route) ||
        navigator?.mounted != true ||
        !identical(route.navigator, navigator) ||
        !route.isActive ||
        !route.isCurrent) {
      return false;
    }
    _closingAccountPickerRoute = route;
    navigator!.pop();
    return true;
  }
}
