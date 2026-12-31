import 'dart:async';
import 'dart:io';

import 'package:flutter/foundation.dart'
    show defaultTargetPlatform, kDebugMode, visibleForTesting;
import 'package:flutter/services.dart';
import 'package:http/http.dart' as http;
import 'package:material_ui/material_ui.dart';
import 'package:stube_core/stube_core.dart';
import 'package:stube_module/platform_save_dialog.dart';
import 'package:stube_photos/stube_photos.dart';
import 'package:stube_ui/stube_ui.dart';
import 'package:url_launcher/url_launcher.dart';

import 'account_labels.dart';
import 'account_selection.dart';
import 'app_storage.dart';
import 'backup/account_scope.dart' show AccountScope;
import 'backup/automatic_backup.dart' show keepScheduledFor, reapplyOff;
import 'backup/background_tasks.dart';
import 'backup/backup_enrollment.dart';
import 'backup/backup_news.dart';
import 'backup/device_conditions.dart' show deviceConditionsFrom;
import 'backup/ledger_file.dart' show openExistingBackupLedger;
import 'backup/native_account_cleanup.dart';
import 'backup/native_uploads.dart';
import 'backup/overdue_backup.dart';
import 'backup/restore_attention.dart';
import 'backup/run_keeper.dart';
import 'backup/staging_space.dart' show freeBytesOf;
import 'backup/stuck_notice.dart';
import 'backup_pill.dart';
import 'import/album_guard.dart' show AlbumListing;
import 'import/albums_adapter.dart' show SdkAlbums;
import 'import/foreground_import.dart' show ForegroundImport;
import 'import/import_binding.dart';
import 'import/import_composition.dart'
    show ImportComposition, ImportSessionStamp;
import 'import/import_gate.dart';
import 'import/import_queue_file.dart';
import 'import/import_queue_holder.dart';
import 'import/import_queue_screen.dart';
import 'import/import_queue_source.dart';
import 'import/import_session.dart';
import 'import/import_sign_out.dart';
import 'import/import_tray.dart';
import 'import/imports_live_source.dart';
import 'import/imports_offer.dart';
import 'import/inbox_takeover.dart' show ShareInboxOf;
import 'import/share_flow.dart';
import 'import/share_import_setup.dart';
import 'import/share_notice.dart';
import 'import/share_run_hold.dart';
import 'import/share_sheet.dart' show ShareAccount, ShareIdentity;
import 'import/share_snapshot_feed.dart'
    show SnapshotAccountInput, shareSignInId;
import 'import/share_snapshot_setup.dart';
import 'import/share_work_schedule.dart';
import 'overdue_backup_notice.dart';
import 'photos_backup_composition.dart';
import 'photos_backup_offer.dart';
import 'photos_backup_onboarding.dart';
import 'photos_backup_page.dart';
import 'photos_sign_out.dart';
import 'sign_out_import_hook.dart';
import 'sign_out_ledger.dart';
import 'signed_in_screen.dart';
import 'stuck_notice_tile.dart';
import 'texts/en.dart';
import 'texts/import_words.dart';
import 'texts/photos_texts.dart';
import 'texts/share_words.dart';

/// What Photos asks the server for when it signs in: its own callback and the scopes of
/// the modules it shows.
const photosOAuthApp = OAuthApp(
  redirect: 'dev.stube.photos.auth:/oauth/callback',
  modules: ['photos', 'files'],
);

/// What Photos says on a first launch.

/// What the app has once account storage is granted.
class _Services {
  _Services(
    this.registry,
    this.sessions,
    this.selection,
    this.discovery,
    this.directories,
  );

  final ServerRegistry registry;
  final AccountSessions sessions;
  final AccountSelection selection;

  /// Keeps the active server's discovery capabilities current; bound to the open account.
  final DiscoveryAvailability discovery;

  /// The account folders under the granted base, the same ones [sessions] uses.
  final AccountDirectories directories;
}

/// Another signed-in account the person can open from a page that is about something else. It is
/// offered, never taken: nothing is selected until the person taps it.
class _Open {
  const _Open(this.session, this.label, [this.explanation]);

  final AccountSession session;
  final String label;
  final String? explanation;
}

sealed class _Page {
  const _Page();

  /// The signed-in accounts this page offers to open.
  List<_Open> get openable => const [];

  _Page withOpenable(List<_Open> openable) => this;
}

class _Opening extends _Page {
  const _Opening();
}

/// The folder could not be kept out of backups, so no account is touched.
class _NotPrivate extends _Page {
  const _NotPrivate();
}

class _TryAgain extends _Page {
  const _TryAgain(
    this.message, {
    this.refresh,
    this.canRetry = true,
    this.openable = const [],
  });

  @override
  final List<_Open> openable;

  @override
  _Page withOpenable(List<_Open> openable) => _TryAgain(
    message,
    refresh: refresh,
    canRetry: canRetry,
    openable: openable,
  );

  final String message;

  /// A saved server whose sign-in setup could not be confirmed: trying again asks it once more,
  /// and the person can always leave for the address screen.
  final Server? refresh;

  /// Whether asking again could plausibly change the answer.
  final bool canRetry;
}

class _Connect extends _Page {
  const _Connect([
    this.notice,
    this.openable = const [],
    this.back,
    this.pending,
    this.initialAddress,
  ]) : firstLaunch = false;

  /// Nothing is set up on this phone, so the app says what it is first.
  const _Connect.firstLaunch()
    : firstLaunch = true,
      notice = null,
      openable = const [],
      back = null,
      pending = null,
      initialAddress = null;

  final bool firstLaunch;

  final String? notice;

  /// The page the person left for this one; the system's back goes there, and nothing is asked
  /// of any server on the way.
  final _Page? back;

  /// The server the person chose to follow, when they came here from its sign-in step: it is kept
  /// until another server is saved.
  final String? pending;

  /// The safe canonical origin left by an explicit sign-out when it is not in the registry.
  final String? initialAddress;

  @override
  final List<_Open> openable;

  @override
  _Page withOpenable(List<_Open> openable) => openable.isEmpty
      ? this
      : _Connect(notice, openable, back, pending, initialAddress);
}

class _SignIn extends _Page {
  const _SignIn(
    this.server,
    this.notice, [
    this.openable = const [],
    this.pending,
  ]);

  final Server server;
  final String notice;

  /// The canonical origin of a server the person chose to follow, when this is its step; the step
  /// then offers to stop following it.
  final String? pending;

  @override
  final List<_Open> openable;

  @override
  _Page withOpenable(List<_Open> openable) =>
      _SignIn(server, notice, openable, pending);
}

class _SignedIn extends _Page {
  const _SignedIn(this.session, this.notice, this.accountChoices);

  final AccountSession session;

  /// The other saved accounts, worded when they are shown: the language of the account can
  /// arrive after this page.
  final List<SignedInAccountChoice> Function(PhotosTexts texts) accountChoices;

  /// Said quietly under the greeting, for example that the choice could not be saved, and worded when it is shown too.
  final String Function(PhotosTexts texts)? notice;
}

/// The notice that tells a held share to wait for an account. A snack bar can be closed only
/// while it is the one shown (a queued one, or one that already went, cannot be closed through its
/// controller), so a notice that is not shown yet is closed the moment it would be, and one that is
/// gone is left alone: whatever else is shown then is not ours.
final class _SignInNotice {
  _SignInNotice(this.messenger);

  final ScaffoldMessengerState messenger;
  ScaffoldFeatureController<SnackBar, SnackBarClosedReason>? controller;
  bool visible = false;
  bool _dropped = false;

  void becameVisible() {
    visible = true;
    // It is the one shown now; it was dropped while it waited, so it goes without being seen.
    if (_dropped) messenger.removeCurrentSnackBar();
  }

  void drop() {
    _dropped = true;
    if (visible) controller?.close();
  }
}

/// Whether a confirmation still refers to the exact session shown before the dialog opened.
@visibleForTesting
bool isCurrentSignOutSession(
  AccountSession confirmed,
  AccountSession? active,
) => identical(confirmed, active);

/// How long to wait before asking again for the token that gives a cold start its household, after
/// a refresh that gave none; null when asking again would not help or would do harm.
///
/// No answer at all (offline) is cheap to ask again, every [every]. A request that timed out is asked
/// again after a quarter of that: the server may have rotated the token, and it accepts the old one
/// for only 60 s after that, of which the time-out took 30 (design A12). An answer that is not a
/// token (an error, 401, 403, 5xx) waits twice as long each time, up to [longest]: a server that is
/// failing is not helped by being asked every few seconds. A refresh token the server declared
/// dead, or none stored, is not asked again: the sign-in is over.
@visibleForTesting
Duration? bindingRetryDelay({
  required RefreshFailure failure,
  required int failures,
  required Duration every,
  required Duration longest,
}) {
  switch (failure) {
    case RefreshFailure.revoked:
    case RefreshFailure.noToken:
      return null;
    case RefreshFailure.unreachable:
      return every;
    case RefreshFailure.timedOut:
      return every ~/ 4;
    case RefreshFailure.refused:
    case RefreshFailure.busy:
      var wait = every;
      for (var i = 0; i < failures && wait < longest; i++) {
        wait *= 2;
      }
      return wait < longest ? wait : longest;
  }
}

/// Opens [url] in the platform browser, never a view inside the app; true when the platform
/// took it.
Future<bool> openInPlatformBrowser(Uri url) =>
    launchUrl(url, mode: LaunchMode.externalApplication);

/// The app's start: open the private folder, read the saved servers, restore the saved accounts
/// and show the screen that fits (mobile-apps group 17).
///
/// The folder is created and kept out of backups before anything is built on it, so no account or
/// server file is written earlier. Accounts are touched only when [AppStorage.accounts] is
/// granted: on a refusal, even over records an earlier run left, nothing account-related is built,
/// read or written, and the person can try again. Restoring only reads; whatever it cannot use is
/// explained in plain words and nothing is deleted.
///
/// A sign-in never changes what was saved about other accounts. It adds or updates the account
/// that signed in and signs nothing out, forgets nothing and revokes nothing. The selection file is
/// written only by a successful, current choice: an Open, or a sign-in that was kept while the
/// page was still open. A sign-in whose page was closed before it was kept may leave the new
/// account stored, but never selected. So on the next start:
///
/// * a selected account that is live opens, whatever else is stored;
/// * a selected account that is signed out or unavailable shows its own page, with an "Open"
///   choice for each other live account (including one that signed in after the page closed);
/// * with nothing selected, the oldest live account opens, which is the only live one when a
///   single sign-in just finished.
class AppRoot extends StatefulWidget {
  /// Creates the root.
  const AppRoot({
    required this.httpClient,
    required this.openStorage,
    required this.secrets,
    required this.browser,
    this.openInBrowser = openInPlatformBrowser,
    this.lockTimeout,
    this.createSessions,
    this.createSessionsWithHooks,
    this.debugServers,
    this.selectionLog,
    this.selectionWrite,
    this.selectionRead,
    this.selectionAfterWrite,
    this.signOutRuns,
    this.storedServerGone,
    this.now,
    this.sendCopy,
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
    this.offerBackupAfterSignIn = false,
    this.nativeUploads,
    this.backgroundTasks,
    this.stuckNotice,
    this.offerAutomaticBackup = true,
    super.key,
  });

  /// The platform's one-shot schedule of the backup tasks, kept in step with the person's choice
  /// to back up automatically when an account signs in or the account list changes. None means the
  /// platform's own where it has one (iPhone and Android) and nothing elsewhere; a test passes a fake.
  final BackgroundTasks? backgroundTasks;

  /// The phone's side of the notice for a stuck backup; the platform's own when null.
  final StuckNoticePlatform? stuckNotice;

  /// Whether the Backup screen and the setup offer "Keep backing up automatically". Only where
  /// there is a system schedule to ask ([backgroundTasks], the phone's own): without one the
  /// choice would change nothing, so nothing is offered. A choice already saved is kept scheduled
  /// either way.
  final bool offerAutomaticBackup;

  /// The system's background uploads, whose sessions end with the account that owns them. None
  /// means the platform's own where it has them (iPhone) and nothing elsewhere; a test passes a
  /// fake.
  final NativeUploads? nativeUploads;

  /// The client every server request goes through.
  final http.Client httpClient;

  /// Opens the private folder; a test passes one over a temp directory.
  final Future<AppStorage> Function() openStorage;

  /// Where refresh tokens are kept.
  final SecretStore secrets;

  /// Opens the server's sign-in page.
  final BrowserAuthenticator browser;

  /// Opens a pasted invitation in the person's browser.
  final Future<bool> Function(Uri url) openInBrowser;

  /// How long a start waits for another task's lock; the account defaults when null.
  final Duration? lockTimeout;

  /// Builds the account sessions over a granted folder; a test passes one that records calls.
  final AccountSessions Function(Directory base)? createSessions;

  /// Like [createSessions], and handed the app's own sign-out hooks, which a test builds its sessions
  /// with to run the real durable import sign-out. [createSessions] wins when both are given.
  final AccountSessions Function(Directory base, AccountSignOutHooks hooks)?
  createSessionsWithHooks;

  /// Whether plain-http servers on loopback are allowed, as in debug builds (the default of a
  /// debug build). A release build follows only https, and never offers a move to anything else.
  final bool? debugServers;

  /// Takes the code of a stored selection that could not be used, once each; the log when null.
  final void Function(String code)? selectionLog;

  /// Writes the selection file; a test passes one that fails. The atomic writer when null.
  final Future<void> Function(File file, String contents)? selectionWrite;

  /// Reads the selection file; a test can fail one read and then recover.
  final Future<String> Function(File file)? selectionRead;

  /// Runs after a selection write has released its cross-instance transaction lock.
  @visibleForTesting
  final Future<void> Function(File file, String contents)? selectionAfterWrite;

  /// The sign-out runs the hook looks up; the state makes its own when null.
  final SignOutRuns? signOutRuns;

  /// Whether the saved server at an origin should read as gone, for a test; the registry's own
  /// list when null.
  @visibleForTesting
  final bool Function(Uri origin)? storedServerGone;

  /// Sends a copy of a Library original through the system share sheet; the platform sheets
  /// when null, and a test passes one with a fake sheet.
  final PhotosSendCopyService? sendCopy;

  /// Clock used by session-scoped owner album retry deadlines.
  final DateTime Function()? now;

  /// Whether the Albums tab counts albums with something new. Tests that time the token
  /// requests of something else turn it off.
  final bool countNewAlbums;

  /// Optional Library slot used by an integrating signed-in Photos shell.
  final Widget Function(AccountSession session)? libraryContentBuilder;

  /// Opens an account's existing backup ledger file for the Backup screen; none means
  /// `openExistingBackupLedger` (production). Tests inject a recorder or a failing opener.
  final OpenBackupLedger? openBackupLedger;

  /// How the backup pill reads the ledger, apart from the Backup screen's; [openBackupLedger]
  /// when null.
  final OpenBackupLedger? openPillLedger;

  /// Builds the account's backup for the Backup screen; none means the real one (the phone's own
  /// library, permissions, network and free space). Tests inject one over fakes. [isCurrent] says
  /// whether the session is still the signed-in one.
  final PhotosBackup Function(
    AccountSession session,
    bool Function() isCurrent,
  )?
  backupBuilder;

  /// Opens an account's existing import queue file for the Imports screen; none means
  /// `openExistingImportQueue` (production), which never creates one. Tests inject a recorder
  /// or a failing opener.
  final OpenImportQueue? openImportQueue;

  /// A test's import binding for a session (household, token generation, ACL epoch), or null for
  /// none. Without it (production) the binding is the app's own: the household of the session's
  /// live token, hidden while it is blank, signed out or revoked, with no network refresh.
  final ImportSessionStamp? Function(AccountSession session)? importStamp;

  /// How often a session that shows with no household (no token yet, offline) asks for its token
  /// again.
  final Duration bindingRetryEvery;

  /// The longest wait between two asks for the token while the server answers but gives none.
  final Duration bindingRetryLongest;

  /// Arms the share intake (photos-share-import 4.2 and 4.3): the platform bridge and the
  /// answers it needs. None in production: nothing is constructed or listened to and the app is
  /// no share target. Arming it is its own reviewed change.
  final ShareImportSetup? shareImport;

  /// Arms the App Group snapshot the iPhone Share extension reads; none means the app writes none.
  final ShareSnapshotSetup? shareSnapshot;

  /// What the backup setup offered after a sign-in calls (mobile-apps 68); none means the ports
  /// of the Backup screen.
  final PhotosBackupOnboardingPorts? backupOnboarding;

  /// Whether a sign-in offers backup setup with the ports of the Backup screen, where the phone
  /// can back up. Giving [backupOnboarding] offers it too.
  final bool offerBackupAfterSignIn;

  @override
  State<AppRoot> createState() => AppRootState();
}

/// What the app's consumers may read of the active server's discovery availability: the latest
/// snapshot and its changes. There is no way through it to bind, refresh or unbind.
final class DiscoveryView {
  const DiscoveryView._(this._discovery);

  final DiscoveryAvailability _discovery;

  /// What the latest round of the bound account established; idle while nobody is bound.
  DiscoverySnapshot get snapshot => _discovery.snapshot;

  /// One event for every change of [snapshot].
  Stream<DiscoverySnapshot> get snapshots => _discovery.snapshots;
}

/// What the Library's Search action reads for one session: whether the Library's bucket list read
/// succeeded, and the offer made of that and the coordinator's current snapshot.
final class _SearchScope {
  _SearchScope(this.session, DiscoveryView discovery)
    : libraryRead = PhotosLibraryReadSignal() {
    offer = PhotosSearchOffer(
      identity: DiscoveryIdentity(
        origin: session.server.origin,
        accountKey: session.record.accountKey,
      ),
      snapshot: () => discovery.snapshot,
      snapshots: discovery.snapshots,
      libraryRead: libraryRead,
    );
  }

  final AccountSession session;
  final PhotosLibraryReadSignal libraryRead;
  late final PhotosSearchOffer offer;

  void dispose() {
    offer.dispose();
    libraryRead.dispose();
  }
}

/// The state of [AppRoot]; public only so tests can read what it keeps.
class AppRootState extends State<AppRoot> with WidgetsBindingObserver {
  AppStorage? _storage;
  _Services? _services;
  List<AccountSession> _restoredSessions = const [];
  List<UnavailableAccount> _unavailableAccounts = const [];
  List<AccountRecord> _signedOutAccounts = const [];
  Set<String> _suppressedAccounts = const {};
  final Set<String> _authenticatedThisRun = {};
  _Page _shown = const _Opening();

  /// What the person sees. An address typed for one person is not kept once an account is open.
  _Page get _page => _shown;
  set _page(_Page page) {
    if (page is _SignedIn) {
      _bindDiscoveryTo(page.session);
      _draft = '';
      if (!identical(_libraryRefreshSession, page.session)) {
        _libraryRefreshSession = page.session;
        _libraryRefreshRequest = 0;
        _libraryRequestGeneration = 0;
      }
    }
    _shown = page;
  }

  bool _checking = false;

  /// Counts the person's explicit actions: Try again, Use a different address, Open, Don't
  /// follow. What an action started (a restore, a save) shows nothing once a later action
  /// happened, so the last action wins and a late answer is never seen, not even for a frame.
  int _choice = 0;

  /// What was typed on the address screen; it survives a trip back and forth.
  String _draft = '';

  /// The address typed so far, for tests of what is kept and when it is let go.
  @visibleForTesting
  String get addressDraft => _draft;

  /// Whether one explicit action is in flight: an Open or a Don't follow saving its choice, or a
  /// sign-in being kept. They share this flag, so only one runs at a time. While it is set the
  /// page's competing controls are disabled, and the system's Back is held by the sign-in page's
  /// own pop scope and by the address screen's `holdBack`, on first run too. Whoever sets it
  /// clears it when the action ends, however it ends.
  bool _saving = false;
  AccountSession? _pendingAuthenticationFailure;
  final Map<String, DateTime> _ownerAlbumRetryDeadlines = {};
  AccountSession? _libraryRefreshSession;
  var _libraryRefreshRequest = 0;
  var _newPhotosRequest = 0;

  /// The accounts told of since the last look: a look is only for the Library on screen.
  final _newPhotosFor = <String>{};
  late final _newPhotosPacer = NewPhotosPacer(_lookForNewPhotos);
  BackupNews? _backupNews;

  void _lookForNewPhotos() {
    final page = _page;
    if (!mounted || page is! _SignedIn) return;
    if (!_newPhotosFor.contains(page.session.record.accountKey)) return;
    setState(() => _newPhotosRequest++);
  }

  /// How many times the Library was told of new photos, for tests.
  @visibleForTesting
  int get newPhotosRequests => _newPhotosRequest;
  var _libraryRequestGeneration = 0;
  var _libraryReauthenticationOpen = false;

  /// The session an open Library reauthentication is replacing. An authentication failure for it
  /// waits, so signing it out cannot cancel the replacement that is being installed.
  AccountSession? _libraryReauthenticationFor;

  /// The one browser sign-in at a time. Reaching its commit point holds every competing action
  /// ([_saving]) until the sign-in is kept.
  late final PhotosSendCopyService _sendCopy =
      widget.sendCopy ??
      PhotosSendCopyService(
        sharer: const SharePlusCopySharer(),
        saver: const PlatformCopySaver(),
        archiveDialog: defaultTargetPlatform == TargetPlatform.iOS
            ? const PlatformSaveDialog()
            : null,
      );

  late final SignInFlow _flow = SignInFlow(
    generation: () => _choice,
    hold: _setSaving,
    log: (code) => _services?.selection.noteUnusable(code),
  );

  /// The discovery coordinator, once the folder is granted; tests read what it holds.
  @visibleForTesting
  DiscoveryAvailability? get discovery => _services?.discovery;

  /// The read-only discovery availability of the active server; null until the folder is granted.
  DiscoveryView? get discoveryView {
    final services = _services;
    return services == null ? null : DiscoveryView._(services.discovery);
  }

  /// The identity the coordinator was last bound to, null while it is unbound.
  DiscoveryIdentity? _discoveryBound;

  /// The session the coordinator is bound to; showing it again, with a notice, binds nothing.
  AccountSession? _discoverySession;

  _SearchScope? _searchScope;
  ImportQueueHolder? _imports;

  /// What the screens listen to for the Imports entry: it follows whichever holder is current, so
  /// a holder that was replaced (a resume, another household) takes its subscribers with it.
  final _importsOffer = ImportsOffer();

  /// The session whose unfinished import copies the person may ask to remove, with the ledger
  /// entries the offer was made for; null when there is none.
  final _recoveryOffer = ValueNotifier<AccountSession?>(null);
  Set<String> _recoveryShown = const {};
  var _recovering = false;
  AccountSession? _importsSession;
  ImportSessionStamp? _importsBound;

  final _importBinding = ImportBinding();

  /// The import binding of [session] now, from its live token and nothing else (see
  /// [ImportBinding]): null while the session is not the active one or the token has no
  /// household or has been revoked by the server. No refresh is made.
  ImportSessionStamp? _liveImportStamp(AccountSession session) {
    if (!_isActiveSession(session)) return null;
    // A revocation the server confirmed ends the binding at once: the token manager sets the
    // flag before it awaits the keystore's delete and forgets the household only after it, so
    // in that window the household is still there but the session is already dead.
    final revoked = session.tokens.serverConfirmedRevocation;
    return _importBinding.stamp(
      session: session,
      scope: backupScopeFor(session.record.server, session.record.accountId),
      household: revoked ? null : session.tokens.household,
    );
  }

  ImportSessionStamp? Function(AccountSession) get _importStampOf =>
      widget.importStamp ?? _liveImportStamp;

  AccountSession? _bindingAwaited;

  /// A cold start knows no household until the first token exists, and nothing else says when it
  /// does: a session that shows with no binding is given its token once (a refresh the library
  /// makes shares it), and the import is looked at again when it answers, whatever it says. Asked
  /// again on every return to the front, and, while the app is in front, when the failure is one
  /// that can pass (see [bindingRetryDelay]).
  void _awaitBinding(AccountSession session) {
    if (identical(_bindingAwaited, session)) return;
    if (!_isActiveSession(session)) return;
    // A request that starts now is the one that counts: a retry still waiting is not a second one.
    _bindingRetry?.cancel();
    _bindingAwaited = session;
    // What failed for one account says nothing of another's.
    if (!identical(_bindingFailuresOf, session)) {
      _bindingFailuresOf = session;
      _bindingFailures = 0;
    }
    final turn = ++_bindingTurn;
    unawaited(() async {
      RefreshFailure? failure;
      try {
        final token = await session.tokens.accessTokenFor();
        failure = token == null
            ? session.tokens.lastRefreshFailure ?? RefreshFailure.refused
            : null;
      } on Object {
        // Not an answer of the server (the keystore, say): treated as one that may pass.
        failure = RefreshFailure.refused;
      }
      final page = _page;
      // A newer request (the return to the front asked while this one was out) says what is next.
      if (turn != _bindingTurn ||
          !mounted ||
          page is! _SignedIn ||
          !identical(page.session, session)) {
        return;
      }
      _reevaluateShareImport(poll: false);
      _reevaluateImports();
      // The token carries the household a cold start did not know.
      _publishShareSnapshot();
      if (failure == null) {
        StubeLanguageHost.maybeOf(context)?.askAgain(session);
        _bindingFailures = 0;
        // The server answers again after a failure: a Library that shows its saved copy or its
        // failure for want of the server looks again; one that shows the server's own answer does
        // not (it would only scroll and flicker for nothing).
        if (_bindingFailed) _lookAgainIfCutOff(session);
        _bindingFailed = false;
      } else {
        _bindingFailed = true;
        _retryBinding(session, failure);
      }
    }());
  }

  Timer? _bindingRetry;
  int _bindingFailures = 0;
  bool _bindingFailed = false;
  AccountSession? _bindingFailuresOf;
  int _bindingTurn = 0;
  bool _inBackground = false;

  // A cold start that is offline gets its household when the network returns, not only when the
  // person leaves the app and comes back (design A12). Not in the background: the return asks.
  void _retryBinding(AccountSession session, RefreshFailure failure) {
    _bindingRetry?.cancel();
    _bindingFailures = failure == RefreshFailure.unreachable
        ? 0
        : _bindingFailures + 1;
    final wait = bindingRetryDelay(
      failure: failure,
      failures: _bindingFailures,
      every: widget.bindingRetryEvery,
      longest: widget.bindingRetryLongest,
    );
    if (wait == null) return;
    if (_inBackground) return;
    _bindingRetry = Timer(wait, () {
      if (!mounted || !identical(_bindingAwaited, session)) return;
      _bindingAwaited = null;
      _awaitBinding(session);
    });
  }

  /// What the Imports entry offers for [session]: its own holder, replaced (and the old one
  /// disposed) when another session shows, none does, or the session's binding is no longer the
  /// one the holder was made under (another household). The queue file is looked for once the
  /// holder is made, after the frame, and never created. Asked on every build, when the menu
  /// opens, when the entry is tapped and when the app resumes, so a stale holder never stays.
  ImportQueueHolder? _importsOf(AccountSession session) {
    final stampOf = _importStampOf;
    final now = stampOf(session);
    final kept = _imports;
    if (now != null &&
        kept != null &&
        identical(_importsSession, session) &&
        _importsBound == now) {
      return kept;
    }
    _dropImports();
    final services = _services;
    if (now == null) _awaitBinding(session);
    if (now == null || services == null) return null;
    final record = session.record;
    final holder = ImportQueueHolder(
      file: importQueueFileFor(
        services.directories.durableFor(record.server, record.accountId),
      ),
      scope: backupScopeFor(record.server, record.accountId),
      stamp: () => stampOf(session),
      open: widget.openImportQueue,
    );
    _imports = holder;
    _importsOffer.follow(holder.offered);
    _importsSession = session;
    _importsBound = now;
    // Outside a build (a resume) nothing else asks for the frame that starts it.
    WidgetsBinding.instance
      ..addPostFrameCallback((_) {
        if (identical(_imports, holder)) unawaited(holder.start());
      })
      ..ensureVisualUpdate();
    return holder;
  }

  /// Disposes the holder once the frame that may still listen to it is done.
  void _dropImports() {
    final dropped = _imports;
    if (dropped == null) return;
    _imports = null;
    _importsOffer.follow(null);
    _importsSession = null;
    _importsBound = null;
    WidgetsBinding.instance
      ..addPostFrameCallback((_) => dropped.dispose())
      ..ensureVisualUpdate();
  }

  // ---- Share intake (photos-share-import 4.2 and 4.3), armed only by `widget.shareImport`.

  ShareFlow? _shareFlow;
  ImportSession? _shareImport;
  // The composition of `_shareImport` while it is published, for the tray above the navigation; it
  // follows the import's own `published` and is only ever set outside a build.
  final _shareComposition = ValueNotifier<ImportComposition?>(null);

  // Holds the phone's foreground service while a share of the published import runs.
  ShareRunHold? _shareHold;
  ShareWorkSchedule? _shareWork;
  ForegroundImport? _heldImport;
  VoidCallback? _stopShareNotices;
  static const _shareNotices = MethodChannelShareNotices();

  bool get _tellsShares =>
      widget.shareImport != null &&
      defaultTargetPlatform == TargetPlatform.android;

  /// Tells the person of the shown account's shares that a week did not finish.
  void _followShareNotices(ForegroundImport? engine) {
    _stopShareNotices?.call();
    _stopShareNotices = null;
    final session = _shareImportSession;
    final directories = _services?.directories;
    if (engine == null ||
        session == null ||
        directories == null ||
        !_tellsShares) {
      return;
    }
    final record = session.record;
    _stopShareNotices = followShareNotices(
      engine,
      ShareNotices(
        record: shareNoticesFileFor(
          directories.durableFor(record.server, record.accountId),
        ),
        account: record.accountKey,
        poster: _shareNotices,
      ),
    );
  }

  static const _shareWorkChannel = MethodChannel('dev.stube.photos/share_work');

  // Android's share work, while the app is alive, asks whether it is still needed. Unknown is yes:
  // no import is open yet, or another account may have a share the app does not show.
  Future<Object?> _shareWorkAsks(MethodCall call) async {
    if (call.method != 'unfinished') return null;
    final work = _shareWork;
    return work == null || work.unfinished || _restoredSessions.length > 1;
  }

  void _followShareRun() {
    final engine = _shareComposition.value?.engine;
    if (identical(engine, _heldImport)) return;
    _shareHold?.dispose();
    _shareWork?.dispose();
    _heldImport = engine;
    _followShareNotices(engine);
    final queue = _shareImport?.queue;
    _shareWork =
        engine == null ||
            queue == null ||
            defaultTargetPlatform != TargetPlatform.android
        ? null
        : ShareWorkSchedule(
            progress: engine.progress,
            readings: engine.readings,
            usesMobileData: (batches) async => (await queue.batches()).any(
              (b) => batches.contains(b.id) && b.cellularOk,
            ),
            ask: BackgroundTasks().scheduleShares,
          );
    _shareHold = engine == null
        ? null
        : ShareRunHold(
            progress: engine.progress,
            readings: engine.readings,
            keeper: MethodChannelRunKeeper.share(),
          );
  }

  VoidCallback? _shareCompositionRelay;
  AccountSession? _shareImportSession;
  ImportSessionStamp? _shareImportBound;
  // The import (one per session and binding) the platform was last asked for a share for; a poll
  // made while the session had no binding consumed nothing, so it is asked again once there is one.
  ImportSession? _polledImport;
  Route<void>? _shareProgressRoute;
  NavigatorState? _shareProgressNavigator;
  QueueImportSource? _shareProgressSource;

  /// The writable import of [session] while it is the shown one and holds a binding; replaced
  /// (and the old one ended) when another session shows, none does, or the binding moved.
  /// Nothing is made for it until a share has passed the app's eligibility.
  ImportSession? _shareImportOf(AccountSession session) {
    final setup = widget.shareImport;
    if (setup == null) return null;
    final now = _importStampOf(session);
    final kept = _shareImport;
    if (now != null &&
        kept != null &&
        identical(_shareImportSession, session) &&
        _shareImportBound == now &&
        !kept.isEnded) {
      return kept;
    }
    _endShareImport();
    final services = _services;
    if (now == null) _awaitBinding(session);
    if (now == null || services == null) return null;
    final record = session.record;
    final made = ImportSession(
      session: session,
      durable: services.directories.durableFor(record.server, record.accountId),
      scope: backupScopeFor(record.server, record.accountId),
      stamp: () => _importStampOf(session),
      bridge: setup.bridge,
      httpClient: widget.httpClient,
      conditions: setup.conditions ?? deviceConditionsFrom(),
      freeSpace: setup.freeSpace ?? (dir) => freeBytesOf(dir)(),
      onAuthenticationFailure: _authenticationFailure,
      ledger: services.selection,
      photosModuleOn: setup.photosModuleOn,
      inbox: setup.inbox,
      openWriter: setup.openWriter,
      clock: setup.clock,
      bounds: setup.bounds,
      stopWait: setup.stopWait,
      watchEvery: setup.watchEvery,
      newBatchId: setup.newBatchId,
    );
    _shareImport = made;
    _shareImportSession = session;
    _shareImportBound = now;
    _relayShareComposition(made);
    return made;
  }

  void _relayShareComposition(ImportSession made) {
    void relay() {
      if (identical(_shareImport, made)) {
        _shareComposition.value = made.published.value;
        _watchLibraryOf(made);
      }
    }

    _shareCompositionRelay = relay;
    made.published.addListener(relay);
  }

  // The share import's engine says the library holds assets of a finished share: the Library looks
  // again, by the path of a return to it (the same one that keeps its scroll position).
  StreamSubscription<String>? _libraryChanges;
  ImportComposition? _libraryWatched;

  void _watchLibraryOf(ImportSession made) {
    final composition = made.published.value;
    if (composition == null || identical(composition, _libraryWatched)) return;
    _libraryWatched = composition;
    unawaited(_libraryChanges?.cancel());
    _libraryChanges = composition.engine.libraryChanged.listen((_) {
      final session = _shareImportSession;
      if (mounted &&
          identical(_shareImport, made) &&
          session != null &&
          _isActiveSession(session)) {
        setState(() => _newPhotosRequest++);
      }
    });
  }

  void _stopWatchingLibrary() {
    unawaited(_libraryChanges?.cancel());
    _libraryChanges = null;
    _libraryWatched = null;
  }

  /// The engine of the share import, for tests.
  @visibleForTesting
  ForegroundImport? get shareEngine => _shareImport?.composition?.engine;

  /// How many times the Library was asked to look again, for tests.
  @visibleForTesting
  int get libraryRefreshRequests => _libraryRefreshRequest;

  /// Ends the writable import and takes its screens away.
  void _endShareImport() => unawaited(_endShareImportNow());

  /// [_endShareImport], for a caller that waits until the run has stopped (bounded).
  Future<void> _endShareImportNow() {
    final ended = _shareImport;
    if (ended == null) return Future.value();
    _shareImport = null;
    _shareImportSession = null;
    _shareImportBound = null;
    _shareFlow?.sessionEnded(ended);
    _retireShareProgress();
    final relay = _shareCompositionRelay;
    _shareCompositionRelay = null;
    _stopWatchingLibrary();
    // The tray goes with the import, but not inside a build: this runs from one when another
    // session shows.
    scheduleMicrotask(() {
      if (relay != null) ended.published.removeListener(relay);
      if (mounted) _shareComposition.value = _shareImport?.published.value;
    });
    return ended.end();
  }

  ImportSession? _currentShareImport() {
    final page = _page;
    if (!mounted || page is! _SignedIn) return null;
    return _shareImportOf(page.session);
  }

  /// Looks at the share import's binding again, outside a build, and asks the platform for a
  /// share it holds once per sign-in and on every return to the front.
  void _reevaluateShareImport({required bool poll}) {
    if (widget.shareImport == null) return;
    final page = _page;
    if (!mounted || page is! _SignedIn) {
      _endShareImport();
      _polledImport = null;
      // A share held while nobody is signed in is looked at on a return to the front, to tell the
      // person to sign in.
      if (poll) _shareFlow?.poll();
      return;
    }
    final import = _shareImportOf(page.session);
    // Evaluated first, whatever [poll] says: a binding the resume brings is recorded by it, so
    // the rebuild after does not ask for it again.
    final first = _firstPollFor(import);
    if (first || poll) _resumeConfirmedImport(import);
    // The phone's network, as it is now: what the cache holds is as old as the last time the app
    // was in front, and a batch paused for the network goes on once it reads right.
    if (poll) unawaited(import?.refreshConditions());
    if (poll || first) _shareFlow?.poll();
  }

  /// Takes up what an earlier run confirmed and left: only when the account already has a queue
  /// file (nothing is made for one that never shared), and only by opening the import, which is
  /// where every condition of a resume is checked.
  ///
  /// The open is asked again, a bounded number of times, while another engine owns the account
  /// ([ImportHeldElsewhere]); anything else ends the loop (the import is closed, the session ended
  /// or moved, a transient failure). Giving up is not final while the session lives: each return to
  /// the front starts it again. Never two loops for one import, and none outlives its import.
  void _resumeConfirmedImport(ImportSession? import) {
    if (!mounted || import == null || import.isEnded) return;
    // An import that is already made takes up what the iPhone extension confirmed meanwhile.
    if (import.composition != null) {
      unawaited(
        import.resumeInbox().whenComplete(
          () => _refreshImports(import.session),
        ),
      );
      return;
    }
    if (identical(_resuming, import)) return;
    _resuming = import;
    unawaited(
      _resumeIfWork(import).whenComplete(() {
        if (identical(_resuming, import)) _resuming = null;
      }),
    );
  }

  // Nothing is made for an account that never shared: it needs a queue file, or something the
  // iPhone extension confirmed for it.
  Future<void> _resumeIfWork(ImportSession import) async {
    if (!importQueueFileFor(import.durable).existsSync() &&
        !await _inboxHolds(widget.shareImport?.inbox, import.scope)) {
      return;
    }
    await _resumeLoop(import);
  }

  ImportSession? _resuming;

  Future<void> _resumeLoop(ImportSession import) async {
    final setup = widget.shareImport;
    if (setup == null) return;
    try {
      // After the sign-out cleanup that may be owed: both open the queue file, and two opens at
      // once can fail on its lock, which would leave the confirmed work untaken.
      await _owedPassOf(import.session);
      for (var tried = 0; ; tried++) {
        // An import that ended (the session moved or ended, the app went) answers closed.
        final opening = await import.tryOpen();
        // The open took up what an earlier run or the iPhone extension left, and made the queue
        // file the Imports entry looks for: look again now, not at the next start.
        if (opening is ImportOpened) _refreshImports(import.session);
        if (opening is! ImportHeldElsewhere) return;
        if (tried >= setup.resumeRetries) return;
        await Future.any<void>([
          Future<void>.delayed(setup.resumeEvery),
          import.ended,
        ]);
      }
    } on Object {
      // Stays for the next start or the next return to the front.
    }
  }

  /// Whether [import], the writable import of the shown session and binding, was not yet asked
  /// the platform for a held share (and notes that it now is). Null (no binding) is never "first":
  /// nothing is consumed until a session has one.
  bool _firstPollFor(ImportSession? import) {
    if (import == null || identical(import, _polledImport)) return false;
    _polledImport = import;
    return true;
  }

  ShareAccount _shareAccountOf(ImportSession import) {
    final record = import.session.record;
    final name = accountLabelValue(record.name);
    final stamp = import.currentStamp;
    return ShareAccount(
      identity: ShareIdentity(scope: stamp.scope, household: stamp.household),
      label: name.isEmpty ? 'Account' : name,
      serverName: import.session.server.info.name,
      householdName: null,
    );
  }

  // The notice that tells a held share to wait for an account; it goes when one opens.
  _SignInNotice? _signInNotice;

  ShareWords _shareWords() => mounted
      ? ShareWords.inLanguage(StubeLanguageScope.of(context))
      : const EnglishShareWords();

  void _tellShare(String words) {
    if (!mounted) return;
    final messenger = ScaffoldMessenger.maybeOf(context);
    if (messenger == null) return;
    final says = _shareWords();
    if (words != says.signInFirst && words != says.openOrSignIn) {
      messenger.showSnackBar(SnackBar(content: Text(words)));
      return;
    }
    final notice = _SignInNotice(messenger);
    _signInNotice = notice;
    notice.controller = messenger.showSnackBar(
      SnackBar(content: Text(words), onVisible: notice.becameVisible),
    );
    unawaited(
      notice.controller!.closed.then((_) {
        notice.visible = false;
        if (identical(_signInNotice, notice)) _signInNotice = null;
      }),
    );
  }

  void _hideSignInNotice() {
    final notice = _signInNotice;
    _signInNotice = null;
    notice?.drop();
  }

  void _retireShareProgress() {
    final route = _shareProgressRoute;
    final navigator = _shareProgressNavigator;
    final source = _shareProgressSource;
    _shareProgressRoute = null;
    _shareProgressNavigator = null;
    _shareProgressSource = null;
    if (route == null) return;
    WidgetsBinding.instance.addPostFrameCallback((_) {
      if (navigator != null && navigator.mounted && route.isActive) {
        navigator.removeRoute(route);
      }
      unawaited(source?.close());
    });
  }

  /// Shows the progress of the share just added: the live queue of the import, with its engine.
  void _showShareProgress(ImportSession import) {
    final queue = import.queue;
    final composition = import.composition;
    final stamp = import.stampNow;
    if (!mounted || queue == null || composition == null || stamp == null) {
      return;
    }
    _retireShareProgress();
    final source = QueueImportSource(
      queue: queue,
      stamp: stamp,
      engine: composition.engine,
      current: () => import.currentStamp,
    );
    final navigator = Navigator.of(context);
    late final Route<void> route;
    route = MaterialPageRoute<void>(
      settings: const RouteSettings(name: 'photos.share-progress'),
      builder: (_) => ImportQueueScreen(source: source),
    );
    _shareProgressRoute = route;
    _shareProgressNavigator = navigator;
    _shareProgressSource = source;
    unawaited(
      navigator.push<void>(route).whenComplete(() {
        if (!identical(_shareProgressRoute, route)) return;
        _shareProgressRoute = null;
        _shareProgressNavigator = null;
        _shareProgressSource = null;
        unawaited(source.close());
        // The first confirmed share made the account's queue file: look for it again now that the
        // person is back, even if the lookup the screen started is still running.
        _refreshImports(import.session);
      }),
    );
  }

  /// The tray's tap: the progress screen of the running import, the one shown right after Add.
  void _openShareProgress() {
    final import = _shareImport;
    if (import != null && !import.isEnded) _showShareProgress(import);
  }

  /// Asks the Imports holder of [session] to look for the queue again (it never makes one).
  void _refreshImports(AccountSession session) {
    if (!mounted) return;
    final holder = _importsOf(session);
    if (holder != null) unawaited(holder.refresh());
  }

  /// The source of the Imports screen over the writable import of [session] while that import is
  /// live and bound as the holder is, so a running batch has its own Cancel and Resume through
  /// the engine that runs it; null when there is none, and the screen shows the read-only view.
  /// It never makes an import: only one a share already made is used.
  QueueImportSource? _liveImportSource(AccountSession session) {
    final import = _shareImport;
    if (import == null ||
        import.isEnded ||
        !identical(_shareImportSession, session) ||
        _shareImportBound != _importsBound) {
      return null;
    }
    final queue = import.queue;
    final composition = import.composition;
    final stamp = import.stampNow;
    if (queue == null || composition == null || stamp == null) return null;
    return QueueImportSource(
      queue: queue,
      stamp: stamp,
      engine: composition.engine,
      current: () => import.currentStamp,
    );
  }

  /// The Search scope of [session], replaced when another session shows or none does.
  _SearchScope? _searchScopeOf(AccountSession session) {
    final kept = _searchScope;
    if (kept != null && identical(kept.session, session)) return kept;
    _dropSearchScope();
    final view = discoveryView;
    if (view == null) return null;
    return _searchScope = _SearchScope(session, view);
  }

  /// Disposes the scope once the frame that may still listen to it is done.
  void _dropSearchScope() {
    final dropped = _searchScope;
    if (dropped == null) return;
    _searchScope = null;
    WidgetsBinding.instance.addPostFrameCallback((_) => dropped.dispose());
  }

  /// The origin of the server the person moved to; the next account bound there is the switch.
  Uri? _discoverySwitchedTo;

  /// Set only while the page of the first restore is shown, so only it can be the launch.
  var _launchBind = false;

  /// Whether the first restore is still to run: only it labels a bind as the launch, whatever
  /// it finds, so a sign-in or a retry after it never does.
  var _firstRestore = true;
  DiscoveryTrigger? _discoveryTrigger;

  /// The trigger of the latest bind, for tests of how each account opening is labelled.
  @visibleForTesting
  DiscoveryTrigger? get lastDiscoveryTrigger => _discoveryTrigger;

  /// What the pages say while nobody is signed in. Kept, because an answer can come after this
  /// screen is gone.
  PhotosTexts _says = const EnglishPhotosTexts();

  /// The language now, for the phone's card of a run, which outlives the screens.
  StubeLanguage _language = StubeLanguage.english;

  @override
  void didChangeDependencies() {
    super.didChangeDependencies();
    _says = PhotosTexts.signedOutOf(context);
    // A language chosen for an account is part of what the share sheet is told.
    _language = StubeLanguageScope.of(context);
    unawaited(tellNoticeLanguage(StubeLanguageScope.chosenOf(context)));
    _publishShareSnapshot();
  }

  @override
  void initState() {
    super.initState();
    _stuckPhone?.listen(() => unawaited(_takeStuckTap()));
    unawaited(_takeStuckTap());
    WidgetsBinding.instance.addObserver(this);
    _backupNews = BackupNews((accountKey) {
      _newPhotosFor.add(accountKey);
      _newPhotosPacer.added();
    });
    _shareComposition.addListener(_followShareRun);
    if (widget.shareImport != null) {
      _shareWorkChannel.setMethodCallHandler(_shareWorkAsks);
    }
    final setup = widget.shareImport;
    if (setup != null) {
      _shareFlow = ShareFlow(
        bridge: setup.bridge,
        holdEvery: setup.holdEvery,
        holdRetries: setup.holdRetries,
        prepareAfter: setup.prepareAfter,
        settleAfterSwap: setup.settleAfterSwap,
        host: ShareFlowHost(
          session: _currentShareImport,
          context: () => mounted ? context : null,
          accountOf: _shareAccountOf,
          tell: _tellShare,
          showProgress: _showShareProgress,
          signInWords: () {
            final page = _page;
            if (page is! _Connect && page is! _SignIn) return null;
            return page.openable.isEmpty
                ? _shareWords().signInFirst
                : _shareWords().openOrSignIn;
          },
          words: _shareWords,
        ),
      );
    }
    unawaited(_start());
  }

  @override
  void dispose() {
    _bindingRetry?.cancel();
    _lockPatience?.cancel();
    WidgetsBinding.instance.removeObserver(this);
    _backupNews?.dispose();
    _newPhotosPacer.dispose();
    // The coordinator has no dispose; unbinding abandons the round in flight, so no late reply is
    // applied and nothing is left to send.
    _services?.discovery.unbind(reason: DiscoveryUnbind.signOut);
    _savedLibrary?.$2.dispose();
    // Signing in again starts on the whole Library.
    _libraryFilter = null;
    _searchScope?.dispose();
    _searchScope = null;
    _shareFlow?.dispose();
    _shareFlow = null;
    _endShareImport();
    _stopWatchingLibrary();
    _shareHold?.dispose();
    _shareWork?.dispose();
    _stopShareNotices?.call();
    if (widget.shareImport != null) {
      _shareWorkChannel.setMethodCallHandler(null);
    }
    _shareComposition.dispose();
    final live = _importsLive;
    _retireImportsRoute();
    live?.dispose();
    unawaited(_imports?.dispose());
    _imports = null;
    _retireBackup();
    _stuckPhone?.listen(null);
    _openRunChanges.dispose();
    _importsOffer.dispose();
    _recoveryOffer.dispose();
    unawaited(_gateIdleWatch?.cancel());
    _searchGate.dispose();
    unawaited(_foregroundConfirmed.close());
    unawaited(_foregroundStarted.close());
    _flow.dispose();
    super.dispose();
  }

  @override
  void didChangeAppLifecycleState(AppLifecycleState state) {
    // Unless the phone holds the run (Android), going to the background ends it. Coming back
    // does not resume it: the person presses "Back up now", or automatic backup is on.
    if (state == AppLifecycleState.paused && !(_backup?.keptAlive ?? false)) {
      _backup?.stop();
    }
    // Nothing is asked of the server from the background; the return asks again.
    if (state == AppLifecycleState.paused ||
        state == AppLifecycleState.hidden ||
        state == AppLifecycleState.detached) {
      _inBackground = true;
      _bindingRetry?.cancel();
    }
    if (state == AppLifecycleState.paused ||
        state == AppLifecycleState.resumed) {
      if (_page case _SignedIn(:final session)) _lookForStuck(session);
    }
    if (state == AppLifecycleState.resumed) {
      _inBackground = false;
      _bindingAwaited = null;
      // The person is here again: the next try is a first one.
      _bindingFailures = 0;
      _reevaluateImports();
      _reevaluateShareImport(poll: true);
      _publishShareSnapshot();
      _lookAgainAtOwedImport();
      unawaited(_takeStuckTap());
      if (_page case _SignedIn(:final session)) _backUpOnOpen(session);
      unawaited(_foregroundReturn());
      unawaited(_retrySchedule());
    }
  }

  /// The app's search-availability gate: "cannot confirm", the time a hold ends and the trigger
  /// sequence, keyed by the bound identity. A screen does not own it.
  final _searchGate = PhotosSearchGate();

  /// The gate, for a test to read what the app did to it.
  @visibleForTesting
  PhotosSearchGate get searchGate => _searchGate;

  StreamSubscription<DiscoverySnapshot>? _gateIdleWatch;
  final _foregroundConfirmed = StreamController<void>.broadcast(sync: true);
  final _foregroundStarted = StreamController<void>.broadcast(sync: true);

  /// Asks discovery again on a return to the foreground, whether or not Search is open, and
  /// applies the result to the gate; a recovering result also tells an open screen to rerun.
  Future<void> _foregroundReturn() async {
    final services = _services;
    if (services == null) return;
    // An open screen drops what it shows now, whatever discovery does next: a round that is
    // reused from the coalescing window publishes no pending snapshot to clear it.
    _foregroundStarted.add(null);
    final trigger = _searchGate.begin();
    final result = await services.discovery.refresh(
      DiscoveryTrigger.foreground,
    );
    if (_applyToGate(trigger, result) == PhotosSearchGateOutcome.recovered) {
      _foregroundConfirmed.add(null);
    }
  }

  /// A manual Retry of the availability check, from the open search screen.
  Future<void> _retrySearchAvailability() async {
    final services = _services;
    if (services == null) return;
    final trigger = _searchGate.begin();
    final result = await services.discovery.refresh(
      DiscoveryTrigger.manualRetry,
    );
    _applyToGate(trigger, result);
  }

  PhotosSearchGateOutcome? _applyToGate(
    PhotosSearchTrigger trigger,
    DiscoveryResult result, {
    DiscoveryIdentity? identity,
  }) {
    final view = discoveryView;
    if (!mounted || view == null) return null;
    if (identity == null) {
      final page = _page;
      if (page is! _SignedIn) return null;
      final session = page.session;
      identity = DiscoveryIdentity(
        origin: session.server.origin,
        accountKey: session.record.accountKey,
      );
    }
    return _searchGate.apply(
      trigger,
      result,
      listed: photosSearchSupported(view.snapshot, identity),
    );
  }

  /// Binds the coordinator to the account that was just opened; the coordinator starts its own
  /// round and abandons any earlier one.
  void _bindDiscoveryTo(AccountSession session) {
    final services = _services;
    if (services == null || identical(_discoverySession, session)) return;
    _discoverySession = session;
    _searchGate.reset();
    final identity = DiscoveryIdentity(
      origin: session.server.origin,
      accountKey: session.record.accountKey,
    );
    final switched = identity.origin == _discoverySwitchedTo;
    if (switched) _discoverySwitchedTo = null;
    final trigger = _launchBind
        ? DiscoveryTrigger.launch
        : switched
        ? DiscoveryTrigger.confirmedSwitch
        : identity == _discoveryBound
        ? DiscoveryTrigger.sessionReplacement
        : DiscoveryTrigger.accountChange;
    _discoveryTrigger = trigger;
    _discoveryBound = identity;
    // The bind's own result decides the gate, a held bind's included; a later bind, unbind or
    // trigger makes it stale and it is ignored.
    final gateTrigger = _searchGate.begin();
    unawaited(
      services.discovery
          .bind(identity, trigger: trigger)
          .then(
            (result) => _applyToGate(gateTrigger, result, identity: identity),
          ),
    );
  }

  /// A signed-out account leaves nothing bound and nothing remembered: no later foreground reaches
  /// its server, and its last known capabilities are dropped.
  void _unbindDiscovery(AccountSession session) {
    final discovery = _services?.discovery;
    _discoverySession = null;
    _discoveryBound = null;
    // A sign-out that finishes after the app is gone has no gate left to start over.
    if (mounted) _searchGate.reset();
    discovery?.unbind(reason: DiscoveryUnbind.signOut);
    discovery?.forgetAccount(session.record.accountKey);
  }

  /// Holds or releases every competing action. Through the state when the page is open, so what
  /// is disabled follows; once it is closed only the flag changes.
  void _setSaving(bool saving) {
    if (mounted) {
      setState(() => _saving = saving);
    } else {
      _saving = saving;
    }
    if (!saving) scheduleMicrotask(_drainPendingAuthenticationFailure);
  }

  Future<void> _drainPendingAuthenticationFailure() async {
    if (!mounted || _saving || _checking || _libraryReauthenticationOpen) {
      return;
    }
    final session = _pendingAuthenticationFailure;
    if (session == null) return;
    _pendingAuthenticationFailure = null;
    if (_isActiveSession(session)) {
      await _signOut(session, authenticationFailure: true);
    }
  }

  String _albumScope(AccountSession session) =>
      '${canonicalOrigin(session.record.server)}\u0000${session.record.accountId}';

  DateTime? _ownerAlbumRetryDeadline(AccountSession session) {
    final key = _albumScope(session);
    final deadline = _ownerAlbumRetryDeadlines[key];
    if (deadline != null && !deadline.isAfter(_now)) {
      _ownerAlbumRetryDeadlines.remove(key);
      return null;
    }
    return deadline;
  }

  void _rememberOwnerAlbumRetryDeadline(
    AccountSession session,
    DateTime deadline,
  ) {
    final key = _albumScope(session);
    final previous = _ownerAlbumRetryDeadlines[key];
    if (previous == null || deadline.isAfter(previous)) {
      _ownerAlbumRetryDeadlines[key] = deadline;
    }
  }

  DateTime get _now => widget.now?.call() ?? DateTime.now();

  AccountSessions _newSessions(Directory base) {
    final factory = widget.createSessions;
    if (factory != null) {
      return factory(base);
    }
    final hooks = AccountSignOutHooks(
      clearWebviewCookies: (_) async {},
      cancelScheduledWork: (account) =>
          _cancelImportWork(AccountDirectories(base), account),
    );
    final withHooks = widget.createSessionsWithHooks;
    if (withHooks != null) {
      return withHooks(base, hooks);
    }
    final timeout = widget.lockTimeout;
    return timeout == null
        ? AccountSessions(
            base: base,
            secrets: widget.secrets,
            hooks: hooks,
            httpClient: widget.httpClient,
          )
        : AccountSessions(
            base: base,
            secrets: widget.secrets,
            hooks: hooks,
            httpClient: widget.httpClient,
            adoptLockTimeout: timeout,
            restoreLockTimeout: timeout,
            storageLockTimeout: timeout,
          );
  }

  BackgroundTasks? get _tasks =>
      widget.backgroundTasks ?? platformBackgroundTasks();

  // The account the system's schedule was last kept for: set again when another session shows.
  AccountSession? _scheduledFor;

  /// Keeps the system's requests as the signed-in account's choice says, once per session; a screen
  /// with nobody signed in takes them back, but only after an account was signed in here, so a start
  /// that has not read the accounts yet never cancels what is asked for. A run of the headless
  /// engine does the same for a phone that never shows the app.
  void _keepSchedule(_Page page) {
    final tasks = _tasks;
    if (tasks == null) return;
    if (page is _SignedIn) {
      final session = page.session;
      final base = _services?.directories.base;
      if (identical(_scheduledFor, session) || base == null) return;
      _scheduledFor = session;
      _scheduleRefused = false;
      unawaited(_scheduleFor(session, base, tasks));
    } else if ((page is _SignIn || page is _Connect) && _scheduledFor != null) {
      _scheduledFor = null;
      unawaited(tasks.cancel().then<void>((_) {}, onError: (Object _) {}));
    }
  }

  StuckNoticePlatform? get _stuckPhone =>
      widget.stuckNotice ??
      switch (defaultTargetPlatform) {
        TargetPlatform.iOS ||
        TargetPlatform.android => const MethodChannelStuckNotice(),
        _ => null,
      };

  StuckNotice? _stuckNoticeOf(
    AccountDirectories directories,
    AccountRecord account,
  ) {
    final phone = _stuckPhone;
    return phone == null
        ? null
        : StuckNotice(
            directories.durableFor(account.server, account.accountId),
            backupScopeFor(account.server, account.accountId),
            phone,
          );
  }

  StuckNoticeWords get _stuckWords =>
      stuckNoticeWords(PhotosTexts.inLanguage(_language).backupWords.rules);

  // One look at a time: they write the same file.
  Future<void> _stuckWork = Future.value();

  void _onStuckNotice(Future<void> Function() work) {
    _stuckWork = _stuckWork.then((_) => work()).catchError((Object _) {
      // The next look tries again; nothing on screen depends on it.
    });
  }

  /// Brings the notice for a stuck backup in line with what the phone knows now.
  void _lookForStuck(AccountSession session) => _onStuckNotice(() async {
    final services = _services;
    if (services == null || !_backupAllowed || !_isActiveSession(session)) {
      return;
    }
    final notice = _stuckNoticeOf(services.directories, session.record);
    if (notice == null || !await notice.isOn()) return;
    if (!_isActiveSession(session)) return;
    final reading = await _backupFor(
      session,
      services.directories,
    ).stuckReading();
    if (!_isActiveSession(session)) return;
    await notice.look(
      reading,
      _stuckWords,
      now: (widget.now ?? DateTime.now)(),
    );
  });

  // A tap on the notice that no page has answered yet.
  var _stuckTapped = false;

  Future<void> _takeStuckTap() async {
    final phone = _stuckPhone;
    if (phone == null || !await phone.takeTap() || !mounted) return;
    _stuckTapped = true;
    _openTappedBackup();
  }

  /// Opens the Backup page the tap asked for. A sign-in or setup page that comes first wins.
  void _openTappedBackup() {
    if (!_stuckTapped || !mounted) return;
    switch (_page) {
      case _Connect() || _SignIn():
        _stuckTapped = false;
      case _SignedIn(:final session):
        final step = _backupStep;
        if (step != null && step.account == session.record.accountKey) {
          // Not yet known whether setup is offered: the next build says.
          if (step.offered) _stuckTapped = false;
          return;
        }
        _stuckTapped = false;
        final route = _backupRoute;
        if (route == null) {
          _openBackup(session);
        } else {
          _backupNavigator?.popUntil((shown) => identical(shown, route));
        }
      case _Opening() || _NotPrivate() || _TryAgain():
        // No account to show yet: the next page decides.
        break;
    }
  }

  AccountSession? _stuckFor;

  /// The notice belongs to the account shown: another one's is taken back.
  void _keepStuckNotice(_Page page) {
    final services = _services;
    if (services == null || page is! _SignedIn) return;
    final session = page.session;
    final old = _stuckFor;
    if (identical(old, session)) return;
    _stuckFor = session;
    if (old != null && old.record.accountKey != session.record.accountKey) {
      final notice = _stuckNoticeOf(services.directories, old.record);
      if (notice != null) {
        _onStuckNotice(() => notice.pause(now: (widget.now ?? DateTime.now)()));
      }
    }
    _lookForStuck(session);
  }

  // Whether the system did not take what was last asked of it for the account shown.
  var _scheduleRefused = false;

  Future<void> _scheduleFor(
    AccountSession session,
    Directory base,
    BackgroundTasks tasks,
  ) async {
    // Another session may show before the reads end; then this one says nothing.
    bool isCurrent() => mounted && identical(_scheduledFor, session);
    final taken = await keepScheduledFor(
      session,
      base,
      tasks,
      isCurrent: isCurrent,
    );
    if (isCurrent()) _scheduleRefused = !taken;
  }

  /// Asks the system once more after it refused: the person may have allowed it since, such as
  /// with "Background App Refresh" in the iPhone's settings. A request it took is left alone, as
  /// asking again would put its earliest start off.
  Future<void> _retrySchedule() async {
    final session = _scheduledFor;
    final tasks = _tasks;
    final base = _services?.directories.base;
    if (session == null || tasks == null || base == null) return;
    final control = identical(_backupSession, session)
        ? _backup?.automatic
        : null;
    if (!_scheduleRefused && control?.scheduleFailure.value == null) return;
    if (control == null) return _scheduleFor(session, base, tasks);
    await control.reschedule();
    if (identical(_scheduledFor, session)) {
      _scheduleRefused = control.scheduleFailure.value != null;
    }
  }

  // The account whose opening was already backed up for.
  AccountSession? _openedFor;

  /// Opening backs up once the first screen is drawn; a return to the front does at once.
  void _backUpAfterFirstFrame(_Page page) {
    if (page is! _SignedIn || identical(_openedFor, page.session)) return;
    final session = _openedFor = page.session;
    WidgetsBinding.instance.addPostFrameCallback((_) => _backUpOnOpen(session));
  }

  /// On an iPhone the system decides when an automatic backup runs, so opening the app makes the
  /// same run ([PhotosBackup.backUpOnOpen]). An Android phone runs it when a photo is added.
  void _backUpOnOpen(AccountSession session) {
    if (defaultTargetPlatform != TargetPlatform.iOS) return;
    final directories = _services?.directories;
    if (!mounted || directories == null || !_isActiveSession(session)) return;
    // The system also starts the app out of sight; nobody opened it then.
    final state = WidgetsBinding.instance.lifecycleState;
    if (state != null &&
        state != AppLifecycleState.resumed &&
        state != AppLifecycleState.inactive) {
      return;
    }
    unawaited(_backupFor(session, directories).backUpOnOpen());
  }

  NativeUploads? get _uploads =>
      widget.nativeUploads ??
      (defaultTargetPlatform == TargetPlatform.iOS
          ? MethodChannelNativeUploads()
          : null);

  NativeAccountCleanup? get _nativeCleanup {
    final uploads = _uploads;
    return uploads == null ? null : NativeAccountCleanup(uploads);
  }

  var _nativeRetained = false;

  /// Once per start, from the first account list that was really read: the system's sessions of
  /// accounts it does not name end (a sign-out may have been cut short by the app being killed). A
  /// list that could not be read (a busy or unreadable file, an entry that could not be understood)
  /// says nothing about who is gone, and a locked phone's unavailable accounts are still named.
  void _retainNativeUploads(RestoreResult result) {
    final kept = NativeAccountCleanup.keptBy(result);
    final cleanup = _nativeCleanup;
    // Notices of accounts that are gone end too.
    if (kept != null && _tellsShares) {
      unawaited(
        _shareNotices.retain({
          for (final s in result.sessions) s.record.accountKey,
          for (final u in result.unavailable) u.record.accountKey,
        }),
      );
    }
    if (_nativeRetained || kept == null || cleanup == null) return;
    _nativeRetained = true;
    unawaited(cleanup.retain(kept));
    // A choice saved as off whose stop did not go through is applied now, for each account that
    // is still signed in.
    final uploads = _uploads;
    final base = _services?.directories.base;
    if (uploads != null && base != null) {
      for (final session in result.sessions) {
        unawaited(reapplyOff(session, base, uploads));
      }
    }
  }

  /// The sign-out's cancelation of the account's scheduled work: its running import is stopped and
  /// its screens retired, then the account's queue file is fenced and what it staged deleted
  /// ([ImportSignOut]), whether or not this run ever opened the queue. It runs inside the
  /// account lock, after the secret is gone, so a sign-in that follows finds either a clean queue
  /// or a fence that says what is owed. One failing step does not stop the next.
  Future<void> _cancelImportWork(
    AccountDirectories directories,
    AccountRecord account,
  ) async {
    // Whatever the system still holds of this account's photos goes first: no copy may stay or go up.
    await _nativeCleanup?.signedOut(account);
    if (_tellsShares) await _shareNotices.forget(account.accountKey);
    // Bound to the very record the SDK hands the hook (the session being signed out), never to
    // the account key: a newer session or attempt of the same account is not this one.
    Future<void> stopImport() async {
      final live = _shareImport;
      if (live != null && identical(live.session.record, account)) {
        try {
          await _endShareImportNow();
        } on Object {
          // The fence below does not depend on the run having stopped cleanly.
        }
      }
      if (identical(_importsSession?.record, account)) _dropImports();
    }

    final hook = _signOutImportHook;
    if (hook == null) return stopImport();
    return hook.cleanup(
      account: account,
      durable: directories.durableFor(account.server, account.accountId),
      scope: backupScopeFor(account.server, account.accountId),
      stopImport: stopImport,
    );
  }

  SignOutImportHook? get _signOutImportHook {
    final services = _services;
    return services == null
        ? null
        : SignOutImportHook(
            runs: _signOutRuns,
            selection: services.selection,
            inbox: widget.shareImport?.inbox,
          );
  }

  late final SignOutRuns _signOutRuns = widget.signOutRuns ?? SignOutRuns();

  // The session whose owed sign-out cleanup was looked at, so it is looked at once.
  AccountSession? _owedLookedAt;
  AccountSession? _owedPassFor;
  Future<void> _owedPass = Future<void>.value();

  /// Finishes a sign-out of this account that was left owed (its fence still stands), once per
  /// session shown and outside a build. A queue that is not fenced is not written.
  void _finishOwedImport(AccountSession session) {
    if (_services == null || identical(_owedLookedAt, session)) return;
    _owedLookedAt = session;
    WidgetsBinding.instance.addPostFrameCallback((_) {
      unawaited(_owedPassOf(session));
    });
  }

  /// A look at the account's import that found it held by another engine, or not settled (it left
  /// no pass standing), is made again when the app returns to the front, one at a time: what was
  /// refused then may be free now, and so may the offer to recover.
  void _lookAgainAtOwedImport() {
    final page = _page;
    if (!mounted || page is! _SignedIn) return;
    if (identical(_owedLookedAt, page.session)) {
      unawaited(_owedPassOf(page.session));
    }
  }

  // The one pass of [session], started by whichever of the screen and the resume asks first.
  Future<void> _owedPassOf(AccountSession session) {
    final services = _services;
    if (services == null) return Future<void>.value();
    if (identical(_owedPassFor, session)) return _owedPass;
    final record = session.record;
    final durable = services.directories.durableFor(
      record.server,
      record.accountId,
    );
    // An account with nothing of an import on disk owes nothing to clean and is not looked at: the
    // gate that stands in front of every new import reads the ledger itself when work arrives. What
    // a removal left behind is something on disk too: the gate sweeps it.
    final inbox = widget.shareImport?.inbox;
    final nothingOnDisk =
        !importFolderHasData(durable) && !discardedImportsExist(durable);
    if (nothingOnDisk && inbox == null) return Future<void>.value();
    _owedPassFor = session;
    return _owedPass = _settleOwed(
      session,
      services,
      durable,
      inbox: inbox,
      nothingOnDisk: nothingOnDisk,
    );
  }

  Future<void> _settleOwed(
    AccountSession session,
    _Services services,
    Directory durable, {
    required ShareInboxOf? inbox,
    required bool nothingOnDisk,
  }) async {
    final record = session.record;
    final scope = backupScopeFor(record.server, record.accountId);
    try {
      // What the iPhone extension left for the account is something on disk too.
      if (nothingOnDisk && !await _inboxHolds(inbox, scope)) {
        if (identical(_owedPassFor, session)) _owedPassFor = null;
        return;
      }
      final gate = await settleImportGate(
        durable: durable,
        scope: scope,
        accountKey: record.accountKey,
        ledger: services.selection,
        inbox: inbox,
      );
      // A gate that is not clean (the ledger could not be read, a sign-in is awaited) is asked
      // again the next time, never remembered as settled; so is one whose sweep left a folder
      // a removal made (it does not close the account, it only has to be swept).
      if ((gate != ImportGate.clean || discardedImportsExist(durable)) &&
          identical(_owedPassFor, session)) {
        _owedPassFor = null;
      }
      await _offerRecovery(session, gate);
    } on Object {
      if (identical(_owedPassFor, session)) _owedPassFor = null;
    }
  }

  // Whether the iPhone extension holds anything confirmed for [scope]'s account.
  Future<bool> _inboxHolds(ShareInboxOf? find, AccountScope scope) async {
    if (find == null) return false;
    try {
      final inbox = await find();
      return inbox != null && inbox.accountDirectory(scope).existsSync();
    } on Object {
      return false;
    }
  }

  // An account whose gate is ambiguous stays closed for good: the person is offered the one way out
  // (removing the unfinished copies), with the entries the offer is made for.
  Future<void> _offerRecovery(AccountSession session, ImportGate gate) async {
    final services = _services;
    if (!mounted || services == null) return;
    final offer = gate == ImportGate.ambiguous
        ? await importRecoveryOffer(
            durable: _durableOf(services, session),
            accountKey: session.record.accountKey,
            ledger: services.selection,
          )
        : null;
    if (!mounted || !_isActiveSession(session)) return;
    _recoveryShown = offer?.attemptIds ?? const {};
    _recoveryOffer.value = offer == null ? null : session;
  }

  Directory _durableOf(_Services services, AccountSession session) => services
      .directories
      .durableFor(session.record.server, session.record.accountId);

  /// Asks, then removes, the unfinished import copies of [session]: only what the person
  /// confirms, only this account, and only while the entries the offer was made for stand.
  Future<void> _recoverImports(AccountSession session) async {
    final services = _services;
    if (!mounted ||
        services == null ||
        _recovering ||
        !_isActiveSession(session) ||
        !identical(_recoveryOffer.value, session)) {
      return;
    }
    final shown = _recoveryShown;
    final says = ImportWords.inLanguage(StubeLanguageScope.of(context));
    final confirmed = await showDialog<bool>(
      context: context,
      builder: (dialog) => AlertDialog(
        scrollable: true,
        title: Text(says.removeUnfinishedTitle),
        content: Text(says.removeUnfinishedNote(deviceWord())),
        actions: [
          TextButton(
            onPressed: () => Navigator.of(dialog).pop(false),
            child: Text(says.cancel),
          ),
          FilledButton(
            onPressed: () => Navigator.of(dialog).pop(true),
            child: Text(says.remove),
          ),
        ],
      ),
    );
    if (confirmed != true || !mounted || _recovering) return;
    _recovering = true;
    try {
      final record = session.record;
      final outcome = await removeUnfinishedImport(
        durable: _durableOf(services, session),
        scope: backupScopeFor(record.server, record.accountId),
        accountKey: record.accountKey,
        ledger: services.selection,
        shown: shown,
        stillCurrent: () =>
            mounted &&
            _isActiveSession(session) &&
            identical(_recoveryOffer.value, session),
      );
      _tellShare(says.removal(outcome));
      if (identical(_owedPassFor, session)) _owedPassFor = null;
      if (mounted && _isActiveSession(session)) {
        await _offerRecovery(
          session,
          outcome == ImportRecoveryOutcome.cleared
              ? ImportGate.clean
              : ImportGate.ambiguous,
        );
      }
    } finally {
      _recovering = false;
    }
  }

  /// The servers and sessions over a granted folder.
  Future<_Services> _build(AppStorage storage, Directory base) async {
    final registry = (widget.debugServers ?? kDebugMode)
        ? ServerRegistry.debug(
            httpClient: widget.httpClient,
            storage: FileServerStorage(storage.serversFile),
          )
        : ServerRegistry.release(
            httpClient: widget.httpClient,
            storage: FileServerStorage(storage.serversFile),
          );
    await registry.load();
    final gone = widget.storedServerGone;
    final discovery = DiscoveryAvailability(
      registry: registry,
      clock: widget.now,
      storedLookup: gone == null
          ? null
          : (key) => gone(key)
                ? null
                : registry.servers
                      .where(
                        (s) => ServerRegistry.normalizedOrigin(s.origin) == key,
                      )
                      .firstOrNull,
    );
    // The coordinator unbinds itself with no app call (a stored server that is missing or
    // changed): the gate starts over on that idle event, never from a discarded result.
    unawaited(_gateIdleWatch?.cancel());
    _gateIdleWatch = discovery.snapshots.listen((snapshot) {
      if (snapshot.status == DiscoveryStatus.idle) _searchGate.reset();
    });
    return _Services(
      registry,
      _newSessions(base),
      AccountSelection(
        File('${base.path}/selection.json'),
        log: widget.selectionLog,
        writeFile: widget.selectionWrite,
        readFile: widget.selectionRead,
        afterWrite: widget.selectionAfterWrite,
      ),
      discovery,
      AccountDirectories(base),
    );
  }

  /// Opens the folder when it is not open, then restores and routes. Safe to call again.
  ///
  /// Every attempt checks the backup exclusion exactly once: a launch does it inside
  /// [AppRoot.openStorage], and a person's "Try again" on the refusal does it through
  /// [AppStorage.retry] ([retryGrant]). A refusal is never retried by the app on its own, and a
  /// second call while one is running does nothing. Nothing account-related exists before the
  /// folder is granted.
  Future<void> _start({
    bool retryGrant = false,
    Server? refresh,
    String? signOutNotice,
  }) async {
    if (_checking || _saving) {
      return;
    }
    _choice++;
    _checking = true;
    try {
      await _run(
        retryGrant: retryGrant,
        refresh: refresh,
        signOutNotice: signOutNotice,
      );
    } finally {
      _checking = false;
    }
  }

  /// Whether nothing was chosen since the start whose [turn] this is.
  bool _isCurrent(int turn) => mounted && turn == _choice;

  /// Shows [page] unless the person made a choice after the start whose [turn] this is.
  /// The screens speak the language the person of [page] chose, or the phone's without one.
  void _followLanguage(_Page page) {
    if (page is _Opening) return;
    StubeLanguageHost.maybeOf(context)?.follow(
      page is _SignedIn
          ? AccountLanguage(
              page.session,
              directories: _services!.directories,
              httpClient: widget.httpClient,
            )
          : null,
      // [_awaitBinding] decides when the sign-in is renewed.
      renew: false,
    );
  }

  void _show(int turn, _Page page) {
    if (mounted && turn == _choice) {
      _followLanguage(page);
      setState(() => _page = page);
      // The accounts are known again once a restore ended in one of these.
      if (page is _SignedIn || page is _Connect || page is _SignIn) {
        _publishShareSnapshot();
      }
      if (page is _SignedIn) _hideSignInNotice();
      // The sign-in or server screen: a share that is held is told to the person.
      if (page is _Connect || page is _SignIn) {
        WidgetsBinding.instance.addPostFrameCallback((_) => _shareFlow?.poll());
      }
    }
  }

  Future<void> _run({
    required bool retryGrant,
    Server? refresh,
    String? signOutNotice,
  }) async {
    final turn = _choice;
    setState(() => _page = const _Opening());
    final _Services services;
    try {
      final opened = _storage;
      var storage = opened ?? await widget.openStorage();
      if (opened != null &&
          retryGrant &&
          opened.accounts is AccountFolderRefused) {
        storage = await opened.retry();
      }
      _storage = storage;
      final folder = storage.accounts;
      if (folder is! AccountFolderGranted) {
        _show(turn, const _NotPrivate());
        return;
      }
      services = _services ??= await _build(storage, folder.base);
      if (refresh != null) {
        final answer = await _refresh(services.registry, refresh, turn);
        if (answer != null) {
          _show(turn, answer);
          return;
        }
      }
    } on Object {
      _show(turn, _TryAgain(_says.noStorage));
      return;
    }
    final launch = _firstRestore;
    _firstRestore = false;
    // Another task can hold the account's lock as the app starts, so it is waited for.
    var patient = launch;
    final patience = launch
        ? (_lockPatience = Timer(_lockWait, () => patient = false))
        : null;
    late _Page page;
    while (true) {
      final RestoreResult result;
      try {
        result = await services.sessions.restore(services.registry.servers);
      } on Object {
        patience?.cancel();
        _show(turn, _TryAgain(_says.signInUnreadable));
        return;
      }
      // A round that answers after something newer began writes nothing.
      if (!_isCurrent(turn)) {
        patience?.cancel();
        return;
      }
      _retainNativeUploads(result);
      await _markKnownAccounts(services, result);
      final Selection selection;
      if (result.storage == RestoreStorage.ok) {
        try {
          selection = await _usableSelection(services, result);
        } on SelectionUnavailable {
          patience?.cancel();
          _show(turn, _TryAgain(_says.choiceUnreadable));
          return;
        }
      } else {
        selection = Selection.none;
        _suppressedAccounts = const {};
      }
      if (!_isCurrent(turn)) {
        patience?.cancel();
        return;
      }
      final usable = _withoutSuppressed(result, _suppressedAccounts);
      _restoredSessions = usable.storage == RestoreStorage.ok
          ? usable.sessions
          : const [];
      _unavailableAccounts = usable.storage == RestoreStorage.ok
          ? usable.unavailable
          : const [];
      _signedOutAccounts = usable.storage == RestoreStorage.ok
          ? usable.signedOut
          : const [];
      page = _route(
        usable,
        services.registry,
        selection,
        signOutNotice: signOutNotice,
      );
      final held = page;
      // With another account to open, waiting would only hide it.
      if (!patient ||
          held is! _TryAgain ||
          held.message != _says.accountInUse ||
          held.openable.isNotEmpty) {
        break;
      }
      await Future<void>.delayed(_lockRetry);
      if (!_isCurrent(turn)) {
        patience?.cancel();
        return;
      }
    }
    patience?.cancel();
    _launchBind = launch;
    _show(turn, page);
    _launchBind = false;
  }

  /// How long a locked account is waited for at app start, and how often it is asked for.
  static const _lockWait = Duration(seconds: 30);
  static const _lockRetry = Duration(seconds: 2);
  Timer? _lockPatience;

  /// Whether the file holds a server the person chose to follow, usable or not.
  bool _followsStored = false;

  /// The stored selection, without what cannot be used in this run. A pending server that the
  /// saved servers do not name is ignored, not removed: an unreadable or empty server list looks
  /// the same as a server that was never saved, so nothing is dropped from the file and nothing
  /// is asked of that address. A selected account that restore did not return is ignored the
  /// same way. Each says so once in the log, as a code. Nothing here writes.
  Future<Selection> _usableSelection(
    _Services services,
    RestoreResult result,
  ) async {
    final store = services.selection;
    final stored = await store.load();
    if (!store.hasLoaded) {
      throw const SelectionUnavailable();
    }
    final suppressed = _applySuppression(stored);
    var account = stored.account;
    var pending = stored.pendingServer;
    _followsStored = pending != null;
    if (pending != null && _serverNamed(pending, services.registry) == null) {
      store.noteUnusable('selection_pending_unknown');
      pending = null;
    }
    if (account != null && !_knows(result, account)) {
      store.noteUnusable('selection_account_unknown');
      account = null;
    }
    return Selection(
      account: account,
      pendingServer: pending,
      signOutRecovery: stored.signOutRecovery,
      suppressedAccounts: suppressed,
      signOutFences: stored.signOutFences,
    );
  }

  Set<String> _applySuppression(Selection selection) {
    final suppressed = {...selection.suppressedAccounts};
    final recovery = selection.signOutRecovery;
    if (recovery != null && needsReauthentication(recovery.status)) {
      suppressed.add(recovery.accountKey);
    }
    suppressed.removeAll(_authenticatedThisRun);
    _suppressedAccounts = suppressed;
    return suppressed;
  }

  static RestoreResult _withoutSuppressed(
    RestoreResult result,
    Set<String> suppressed,
  ) => RestoreResult(
    sessions: [
      for (final session in result.sessions)
        if (!suppressed.contains(session.record.accountKey)) session,
    ],
    unavailable: [
      for (final account in result.unavailable)
        if (!suppressed.contains(account.record.accountKey)) account,
    ],
    signedOut: [
      for (final account in result.signedOut)
        if (!suppressed.contains(account.accountKey)) account,
    ],
    storage: result.storage,
    unreadableEntries: result.unreadableEntries,
  );

  static bool _knows(RestoreResult result, String key) =>
      result.sessions.any((s) => s.record.accountKey == key) ||
      result.signedOut.any((r) => r.accountKey == key) ||
      result.unavailable.any((u) => u.record.accountKey == key);

  static Server? _serverNamed(String origin, ServerRegistry registry) {
    for (final server in registry.servers) {
      if (canonicalOrigin(server.origin).toString() == origin) {
        return server;
      }
    }
    return null;
  }

  /// Asks a saved server for its sign-in setup again, once. Null means it answered and the
  /// restore can go on; anything else is the page that says what the answer was. Every result of
  /// the registry is mapped here, and nothing is retried on its own.
  Future<_Page?> _refresh(
    ServerRegistry registry,
    Server server,
    int turn,
  ) async {
    final name = canonicalOrigin(server.origin);
    final AddServerResult result;
    try {
      result = await registry.add(server.origin.toString());
    } on Object {
      return _unreachable(server);
    }
    switch (result) {
      case ServerAdded():
        return null;
      case final ServerSwitchRequired proposal:
        return _switchTo(registry, server, proposal, turn);
      case AddServerRejected(:final problem):
        switch (problem) {
          case AddServerProblem.unreachable:
            return _unreachable(server);
          case AddServerProblem.notAStubeServer:
            // A proxy's 404 or a captive portal's page looks the same as a server that is gone,
            // so this is not said as if it were permanent.
            return _TryAgain(_says.notStube(name), refresh: server);
          case AddServerProblem.signInConfigurationInvalid:
            return _TryAgain(_says.setupWrong(name), refresh: server);
          case AddServerProblem.httpsRequired:
            return _TryAgain(
              _says.insecure(name),
              refresh: server,
              canRetry: false,
            );
          case AddServerProblem.storageFailed:
            return _notSaved(name, server);
        }
    }
  }

  /// The saved server says it lives at another address. Nothing is sent there until the person
  /// chooses "Use the new address"; then the new server is saved and the person signs in to it. The account
  /// on the old address is not moved: its record, folder and secret stay exactly as they are and
  /// the new address gets a sign-in of its own. "Keep the old one" changes and contacts nothing and
  /// leaves a page with a way out; nothing is asked again on its own.
  Future<_Page> _switchTo(
    ServerRegistry registry,
    Server server,
    ServerSwitchRequired proposal,
    int turn,
  ) async {
    final old = canonicalOrigin(server.origin);
    final moved = canonicalOrigin(proposal.publicUrl);
    if (!registry.allowsOrigin(proposal.publicUrl)) {
      // Plain http beyond loopback is refused before anything is shown or sent.
      return _insecureClaim(server);
    }
    if (!_isCurrent(turn)) {
      // The person chose something else while this was being asked: no prompt, no change.
      return _unchecked(server);
    }
    final confirmed = await showDialog<bool>(
      context: context,
      barrierDismissible: false,
      builder: (context) => ServerSwitchDialog(
        proposal: proposal,
        enteredLabel: _says.savedHere,
        advertisedLabel: _says.claimsNow,
        keepLabel: _says.keep(old),
        claim: _says.moved(old, moved),
        note: _says.accountStays(old, moved),
      ),
    );
    if (confirmed != true) {
      // Keeping the old address or going back is a choice, not a failure.
      return _TryAgain(_says.kept(old), refresh: server);
    }
    if (!_isCurrent(turn)) {
      return _unchecked(server);
    }
    // Nothing stays bound to the old server while the new one is saved and signed in to.
    _discoverySession = null;
    _discoveryBound = null;
    _discoverySwitchedTo = null;
    _searchGate.reset();
    _services!.discovery.unbind(reason: DiscoveryUnbind.confirmedSwitch);
    final AddServerResult switched;
    try {
      switched = await registry.confirmSwitch(proposal);
    } on Object {
      return _TryAgain(_says.switchFailed(old, moved), refresh: server);
    }
    switch (switched) {
      case ServerAdded(server: final followed):
        _discoverySwitchedTo = ServerRegistry.normalizedOrigin(followed.origin);
        final origin = canonicalOrigin(followed.origin);
        final store = _services!.selection;
        try {
          await store.followPending(origin.toString());
        } on Object {
          store.noteUnusable('selection_write_failed');
          return _notSaved(origin, server);
        }
        return _SignIn(
          followed,
          _says.followed(old, moved),
          const [],
          origin.toString(),
        );
      case ServerSwitchRequired():
        return _TryAgain(_says.switchFailed(old, moved), refresh: server);
      case AddServerRejected(:final problem):
        switch (problem) {
          case AddServerProblem.unreachable:
            return _TryAgain(_says.unreachable(moved), refresh: server);
          case AddServerProblem.notAStubeServer:
            return _TryAgain(_says.movedNotStube(moved), refresh: server);
          case AddServerProblem.signInConfigurationInvalid:
            return _TryAgain(
              _says.movedSetupWrong(moved),
              refresh: server,
              canRetry: false,
            );
          case AddServerProblem.httpsRequired:
            return _insecureClaim(server);
          case AddServerProblem.storageFailed:
            return _notSaved(moved, server);
        }
    }
  }

  /// The server answered but this phone could not keep it: asking again can fix it, and so can
  /// another address.
  _TryAgain _notSaved(Uri name, Server server) =>
      _TryAgain(_says.notSaved(name), refresh: server);

  _TryAgain _insecureClaim(Server server) => _TryAgain(
    _says.insecureClaim(canonicalOrigin(server.origin)),
    refresh: server,
    canRetry: false,
  );

  _TryAgain _unchecked(Server server) => _TryAgain(
    _says.unchecked(canonicalOrigin(server.origin)),
    refresh: server,
  );

  _TryAgain _unreachable(Server server) => _TryAgain(
    _says.unreachable(canonicalOrigin(server.origin)),
    refresh: server,
  );

  /// What the person sees after a restore, in this order:
  ///
  /// 1. The selected account, when it is signed in: an explicit choice that still works wins,
  ///    even over a server the person chose to follow.
  /// 2. A server the person chose to follow and has not signed in to (it is saved on this phone):
  ///    its sign-in step. This beats a selected account that is signed out or unavailable, because
  ///    the person chose the move after that account.
  /// 3. The selected account's own page, when it is signed out or unavailable.
  /// 4. [_tiers].
  ///
  /// Storage that is busy or unreadable keeps its retry page before any of these, and the
  /// selection is not read at all.
  _Page _route(
    RestoreResult result,
    ServerRegistry registry,
    Selection selection, {
    String? signOutNotice,
  }) {
    if (result.storage != RestoreStorage.ok) {
      return _tiers(result, registry);
    }
    final recovery = selection.signOutRecovery;
    if (recovery != null) {
      final sessions = [
        for (final session in result.sessions)
          if (recovery.status != SignOutRecoveryStatus.revokedSecret ||
              session.record.accountKey != recovery.accountKey)
            session,
      ];
      final open = _opens(sessions, _says.open);
      final target = _serverNamed(recovery.server, registry);
      final notice = signOutNotice ?? _says.signOut(recovery.status);
      return target == null
          ? _Connect(notice, open, null, null, recovery.server)
          : _SignIn(target, notice, open);
    }
    final key = selection.account;
    if (key != null && selection.suppressedAccounts.contains(key)) {
      return _Connect(
        _says.accountNeedsSignIn,
        _opens(result.sessions, _says.open),
      );
    }
    if (key != null) {
      for (final session in result.sessions) {
        if (session.record.accountKey == key) {
          return _signedIn(session);
        }
      }
    }
    final pending = selection.pendingServer;
    final target = pending == null ? null : _serverNamed(pending, registry);
    if (target != null) {
      final name = canonicalOrigin(target.origin);
      return _SignIn(
        target,
        _says.followsServer,
        _opens([
          for (final session in result.sessions)
            if (canonicalOrigin(session.record.server) == name) session,
        ], _says.openSignedIn),
        pending,
      );
    }
    if (key != null) {
      final open = _opens(result.sessions, _says.open);
      for (final record in result.signedOut) {
        if (record.accountKey == key) {
          return (_signInTo(_serverOf(record, registry), _says.signedOut) ??
                  _Connect(_says.serverUnknown))
              .withOpenable(open);
        }
      }
      for (final entry in result.unavailable) {
        if (entry.record.accountKey == key) {
          return (_actionable(entry, registry) ?? _other(entry, registry))
              .withOpenable(open);
        }
      }
    }
    return _tiers(result, registry);
  }

  /// What the person sees when nothing was chosen, by a fixed priority. Within a tier the first
  /// entry in restore order wins, and restore order is the order of the accounts file, oldest
  /// first, so the same files always give the same screen.
  ///
  /// 1. A live session.
  /// 2. Storage busy or unreadable: retry.
  /// 3. A sign-in that one tap fixes: a signed-out account whose server is saved, then an
  ///    unavailable one whose server is saved and whose cause is a sign-in that did not finish or
  ///    a changed sign-in setup, or whose account another task holds (retry).
  /// 4. Any other unavailable account, then signed-out accounts whose server is not saved.
  /// 5. Saved account data that could not be read at all: the address screen, with a note.
  /// 6. The address screen.
  _Page _tiers(RestoreResult result, ServerRegistry registry) {
    if (result.sessions.isNotEmpty) {
      return _signedIn(result.sessions.first);
    }
    switch (result.storage) {
      case RestoreStorage.busy:
        return _TryAgain(_says.accountsBusy);
      case RestoreStorage.unreadable:
        return _TryAgain(_says.accountsUnreadable);
      case RestoreStorage.ok:
        break;
    }
    return _firstOf(<_Page?>[
          for (final record in result.signedOut)
            _signInTo(_serverOf(record, registry), _says.signedOut),
          for (final entry in result.unavailable) _actionable(entry, registry),
        ]) ??
        _firstOf(<_Page?>[
          for (final entry in result.unavailable) _other(entry, registry),
          for (final _ in result.signedOut) _Connect(_says.serverUnknown),
        ]) ??
        (result.unreadableEntries > 0
            ? _Connect(_says.someAccountsUnreadable)
            : registry.servers.isEmpty && !_followsStored
            ? const _Connect.firstLaunch()
            : const _Connect());
  }

  static _Page? _firstOf(Iterable<_Page?> pages) {
    for (final page in pages) {
      if (page != null) {
        return page;
      }
    }
    return null;
  }

  static _Page? _signInTo(Server? server, String notice) =>
      server == null ? null : _SignIn(server, notice);

  /// The entries a tap fixes: sign in again, or try again.
  _Page? _actionable(UnavailableAccount entry, ServerRegistry registry) {
    final server = _serverOf(entry.record, registry);
    switch (entry.reason) {
      case UnavailableReason.pendingAdopt:
        return _signInTo(server, _says.signInUnfinished);
      case UnavailableReason.issuerMismatch:
      case UnavailableReason.endpointMismatch:
        return _signInTo(server, _says.setupChanged);
      case UnavailableReason.accountLocked:
        return _TryAgain(_says.accountInUse);
      case UnavailableReason.serverNotConfigured:
      case UnavailableReason.recordInvalid:
      case UnavailableReason.lockUnavailable:
      case UnavailableReason.keystoreUnavailable:
      case UnavailableReason.storageUnavailable:
        return null;
    }
  }

  /// Every reason, said plainly. A saved server that restore could not use is not "not saved":
  /// its sign-in setup could not be confirmed, and asking again may fix it.
  _Page _other(UnavailableAccount entry, ServerRegistry registry) {
    final server = _serverOf(entry.record, registry);
    switch (entry.reason) {
      case UnavailableReason.serverNotConfigured:
        return server == null
            ? _Connect(_says.serverUnknown)
            : _unchecked(server);
      case UnavailableReason.recordInvalid:
        return _Connect(_says.accountUnusable);
      case UnavailableReason.issuerMismatch:
      case UnavailableReason.endpointMismatch:
        return _Connect(_says.setupChanged);
      case UnavailableReason.pendingAdopt:
        return _Connect(_says.signInUnfinishedServerUnknown);
      case UnavailableReason.accountLocked:
        return _TryAgain(_says.accountInUse);
      case UnavailableReason.lockUnavailable:
      case UnavailableReason.keystoreUnavailable:
        return _TryAgain(_says.signInUnreadable);
      case UnavailableReason.storageUnavailable:
        return _TryAgain(_says.accountsUnreadable);
    }
  }

  /// Every session as an explicit choice, in the order given. [say] combines a sanitized local
  /// name and canonical server origin, adding email only when the shared label policy needs it.
  /// Choices whose labels still collide stay disabled instead of being distinguished by order.
  List<_Open> _opens(
    List<AccountSession> sessions,
    String Function(String who, String origin, String? email) say,
  ) {
    final labels = buildAccountLabels(
      [
        for (final session in sessions)
          (
            name: session.record.name,
            email: session.record.email,
            origin: canonicalOrigin(session.record.server).toString(),
          ),
      ],
      unnamed: _says.unnamedAccount,
      compose: say,
    );
    return [
      for (var i = 0; i < sessions.length; i++)
        _Open(
          sessions[i],
          labels[i].label,
          labels[i].ambiguous ? _says.accountLooksAlike : null,
        ),
    ];
  }

  static Server? _serverOf(AccountRecord record, ServerRegistry registry) {
    final origin = canonicalOrigin(record.server);
    for (final server in registry.servers) {
      if (canonicalOrigin(server.origin) == origin) {
        return server;
      }
    }
    return null;
  }

  _SignedIn _signedIn(
    AccountSession session, {
    String Function(PhotosTexts texts)? notice,
  }) {
    final sessions = _restoredSessions;
    final unavailable = _unavailableAccounts;
    final signedOut = _signedOutAccounts;
    final suppressed = _suppressedAccounts;
    return _SignedIn(
      session,
      notice,
      (texts) => _switchChoices(
        session,
        sessions,
        unavailable,
        signedOut,
        suppressed,
        texts,
      ),
    );
  }

  List<SignedInAccountChoice> _switchChoices(
    AccountSession current,
    List<AccountSession> sessions,
    List<UnavailableAccount> unavailable,
    List<AccountRecord> signedOut,
    Set<String> suppressed,
    PhotosTexts texts,
  ) {
    final currentKey = current.record.accountKey;
    AccountRecord? restoredCurrent;
    for (final session in sessions) {
      if (session.record.accountKey == currentKey) {
        restoredCurrent = session.record;
        break;
      }
    }
    if (restoredCurrent == null) {
      for (final account in unavailable) {
        if (account.record.accountKey == currentKey) {
          restoredCurrent = account.record;
          break;
        }
      }
    }
    if (restoredCurrent == null) {
      for (final account in signedOut) {
        if (account.accountKey == currentKey) {
          restoredCurrent = account;
          break;
        }
      }
    }
    final seen = <String>{current.record.accountKey};
    final records = <(AccountRecord, AccountSession?)>[
      (restoredCurrent ?? current.record, current),
      for (final session in sessions)
        if (!suppressed.contains(session.record.accountKey) &&
            seen.add(session.record.accountKey))
          (session.record, session),
      for (final account in unavailable)
        if (!suppressed.contains(account.record.accountKey) &&
            seen.add(account.record.accountKey))
          (account.record, null),
    ];
    final entries = [
      for (final (record, session) in records)
        (
          record: record,
          session: session,
          origin: canonicalOrigin(record.server).toString(),
        ),
    ];
    final labels = buildAccountLabels(
      [
        for (final entry in entries)
          (
            name: entry.record.name,
            email: entry.record.email,
            origin: entry.origin,
          ),
      ],
      unnamed: texts.unnamedAccount,
      compose: texts.accountOn,
    );

    return [
      for (var i = 1; i < entries.length; i++)
        (
          accountKey: entries[i].record.accountKey,
          label: labels[i].label,
          name: labels[i].name,
          email: labels[i].email,
          address: entries[i].origin,
          explanation: entries[i].session == null
              ? texts.accountUnavailable
              : labels[i].ambiguous
              ? texts.accountLooksAlike
              : null,
          onSelected: entries[i].session == null || labels[i].ambiguous
              ? null
              : () => unawaited(
                  _switchAccount(
                    entries[i].session!,
                    accountLabelKey(labels[i].label),
                    texts,
                  ),
                ),
        ),
    ];
  }

  static const _saveWait = Duration(seconds: 5);

  /// Opens an account the person chose from a page, straight away. The choice is saved after
  /// that, best effort: a failed save never stops the person or sends them anywhere, says so
  /// quietly on the screen, and says so in the log with its own code. Nothing else starts while
  /// the save runs.
  ///
  /// After a new sign-in of an account that is not on screen the order is the other way round:
  /// it is saved as the chosen one before it is shown, so closing the app once it shows does not
  /// lose the choice. A save that takes longer than [_saveWait] goes on behind the account.
  Future<void> _openAccount(
    AccountSession session, {
    int? turn,
    bool reauthenticated = false,
  }) async {
    if (!mounted) return;
    final key = session.record.accountKey;
    if (!reauthenticated && _suppressedAccounts.contains(key)) {
      return;
    }
    if (_saving && turn == null) {
      return;
    }
    // Signing in again for the account on screen changes nothing about which one opens next.
    final onScreen = switch (_page) {
      _SignedIn(session: final shown) => shown.record.accountKey == key,
      _ => false,
    };
    final saveFirst = reauthenticated && !onScreen;
    if (reauthenticated) {
      _authenticatedThisRun.add(key);
      _suppressedAccounts = {..._suppressedAccounts}..remove(key);
    }
    turn ??= ++_choice;
    _restoredSessions = [
      for (final existing in _restoredSessions)
        if (existing.record.accountKey != session.record.accountKey) existing,
      session,
    ];
    _signedOutAccounts = [
      for (final account in _signedOutAccounts)
        if (account.accountKey != session.record.accountKey) account,
    ];
    if (saveFirst) {
      // The sign-in step stays on screen while the choice is saved, with its button held.
      _setSaving(true);
    } else {
      _saving = true;
      final page = _signedIn(session);
      _followLanguage(page);
      setState(() => _page = page);
      _publishShareSnapshot();
      _hideSignInNotice();
    }
    final store = _services!.selection;
    final save = () async {
      try {
        if (reauthenticated) {
          await store.selectAfterSignIn(key);
        } else {
          await store.select(key);
        }
        return true;
      } on Object {
        store.noteUnusable('selection_write_failed');
        return false;
      }
    }();
    var shown = !saveFirst;
    if (saveFirst) {
      final inTime = await save
          .then((_) => true)
          .timeout(_saveWait, onTimeout: () => false);
      if (!inTime) {
        _show(turn, _signedIn(session));
        shown = true;
      }
    }
    final saved = await save;
    _setSaving(false);
    if (!shown || !saved) {
      _show(
        turn,
        _signedIn(
          session,
          notice: saved ? null : (texts) => texts.nextChoiceNotSaved,
        ),
      );
    }
    if (saved && reauthenticated) {
      // A genuine new sign-in may have released an authentication failure that kept this
      // account's import work waiting: the gate is asked again, and the work resumes only if it
      // is clean and every ordinary condition of a resume holds.
      _owedPassFor = null;
      _resumeConfirmedImport(_currentShareImport());
    }
  }

  Future<void> _switchAccount(
    AccountSession selected,
    String selectedLabelKey,
    PhotosTexts texts,
  ) async {
    if (_saving || _checking || _page is! _SignedIn) {
      return;
    }
    final current = _page as _SignedIn;
    final turn = ++_choice;
    final selectionStore = _services!.selection;
    _setSaving(true);
    try {
      if (!await selectionStore.ensureReadable()) {
        _show(
          turn,
          _signedIn(current.session, notice: (texts) => texts.choiceNotRead),
        );
        return;
      }
      _applySuppression(selectionStore.current);
      if (_suppressedAccounts.contains(selected.record.accountKey)) {
        _show(
          turn,
          _signedIn(
            current.session,
            notice: (texts) => texts.switchNeedsSignIn,
          ),
        );
        return;
      }
      if (!_isCurrent(turn)) return;
      final servers = _services!.registry.servers;
      final result = await _services!.sessions.restore(servers);
      _retainNativeUploads(result);
      if (!_isCurrent(turn)) return;
      if (result.storage != RestoreStorage.ok) {
        _show(
          turn,
          _signedIn(current.session, notice: (texts) => texts.switchNotChecked),
        );
        return;
      }
      if (_suppressedAccounts.contains(selected.record.accountKey)) {
        _show(
          turn,
          _signedIn(
            current.session,
            notice: (texts) => texts.switchNeedsSignIn,
          ),
        );
        return;
      }
      final latest = await _services!.sessions.restoreAccount(
        selected.record.accountKey,
        servers,
      );
      if (!_isCurrent(turn)) return;
      if (latest.storage != RestoreStorage.ok) {
        _show(
          turn,
          _signedIn(current.session, notice: (texts) => texts.switchNotChecked),
        );
        return;
      }
      final latestSelection = await selectionStore.load();
      if (!_isCurrent(turn)) return;
      if (!selectionStore.hasLoaded) {
        _show(
          turn,
          _signedIn(current.session, notice: (texts) => texts.switchNotChecked),
        );
        return;
      }
      _applySuppression(latestSelection);
      final available = _withoutSuppressed(result, _suppressedAccounts);
      if (_suppressedAccounts.contains(selected.record.accountKey)) {
        _restoredSessions = available.sessions;
        _unavailableAccounts = available.unavailable;
        _signedOutAccounts = available.signedOut;
        _show(
          turn,
          _signedIn(
            current.session,
            notice: (texts) => texts.switchNeedsSignIn,
          ),
        );
        return;
      }
      final sessions = [
        for (final session in available.sessions)
          if (session.record.accountKey != selected.record.accountKey) session,
        ...latest.sessions,
      ];
      final unavailable = [
        for (final account in available.unavailable)
          if (account.record.accountKey != selected.record.accountKey) account,
        ...latest.unavailable,
      ];
      final signedOut = [
        for (final account in available.signedOut)
          if (account.accountKey != selected.record.accountKey) account,
        ...latest.signedOut,
      ];
      _restoredSessions = sessions;
      _unavailableAccounts = unavailable;
      _signedOutAccounts = signedOut;
      final fresh = latest.sessions.isEmpty ? null : latest.sessions.single;
      SignedInAccountChoice? freshChoice;
      for (final choice in _switchChoices(
        current.session,
        sessions,
        unavailable,
        signedOut,
        _suppressedAccounts,
        texts,
      )) {
        if (choice.accountKey == selected.record.accountKey) {
          freshChoice = choice;
          break;
        }
      }
      if (fresh == null ||
          freshChoice == null ||
          freshChoice.onSelected == null) {
        _show(
          turn,
          _signedIn(
            current.session,
            notice: (texts) => texts.switchNotPossible,
          ),
        );
        return;
      }
      if (accountLabelKey(freshChoice.label) != selectedLabelKey) {
        _show(
          turn,
          _signedIn(current.session, notice: (texts) => texts.switchChanged),
        );
        return;
      }
      await _openAccount(fresh, turn: turn);
    } on Object {
      _show(
        turn,
        _signedIn(current.session, notice: (texts) => texts.switchNotChecked),
      );
    } finally {
      _setSaving(false);
    }
  }

  bool _isActiveSession(AccountSession session) =>
      mounted &&
      _page is _SignedIn &&
      isCurrentSignOutSession(session, (_page as _SignedIn).session);

  /// Clients for reads whose 401 asks to sign in again instead of ending the account.
  PhotosLibraryPreviewClientFactory _previewClientFor(
    AccountSession activeSession,
  ) =>
      ({required session, required isCurrent}) => OwnerAlbumContentsClient(
        session: session,
        httpClient: widget.httpClient,
        isCurrent: () =>
            identical(session, activeSession) &&
            _isActiveSession(activeSession) &&
            isCurrent(),
        onAuthenticationFailure: (_) async {},
        endSessionOnAuthenticationFailure: false,
      );

  int _libraryRefreshRequestFor(AccountSession session) =>
      identical(_libraryRefreshSession, session) ? _libraryRefreshRequest : 0;

  int _libraryRequestGenerationFor(AccountSession session) =>
      identical(_libraryRefreshSession, session)
      ? _libraryRequestGeneration
      : 0;

  void _beginLibraryRefresh(AccountSession session) {
    if (!_isActiveSession(session) ||
        !identical(_libraryRefreshSession, session)) {
      return;
    }
    _libraryRequestGeneration++;
  }

  void _libraryDestinationVisibilityChanged(
    AccountSession session,
    bool visible,
  ) {
    if (!_isActiveSession(session) ||
        !identical(_libraryRefreshSession, session)) {
      return;
    }
    // Hide is invalidated synchronously by the navigation callback before the
    // inherited visibility update reaches the retained screen. The return
    // callback advances freshness together with its one refresh request.
    if (!visible) _libraryRequestGeneration++;
  }

  void _lookAgainIfCutOff(AccountSession session) {
    final saved = _savedLibrary;
    if (saved == null || !identical(saved.$1, session) || !saved.$2.needsLook) {
      return;
    }
    _onLibraryReturned(session);
  }

  void _onLibraryReturned(AccountSession session) {
    if (!_isActiveSession(session)) return;
    setState(() {
      if (!identical(_libraryRefreshSession, session)) {
        _libraryRefreshSession = session;
        _libraryRefreshRequest = 0;
      }
      _libraryRequestGeneration++;
      _libraryRefreshRequest++;
    });
  }

  bool _isLibraryReplacement(
    AccountSession expected,
    AccountSession replacement,
  ) =>
      expected.record.accountKey == replacement.record.accountKey &&
      canonicalOrigin(expected.record.server) ==
          canonicalOrigin(replacement.record.server);

  /// Signs [expected]'s account in again, over whatever shows; true once it is open on the new
  /// sign-in. [title] heads the dialog, the library's own when null, and [mismatch] answers another account.
  Future<bool> _reauthenticateLibrary(
    AccountSession expected, {
    String? title,
    String? mismatch,
  }) async {
    final services = _services;
    if (!_isActiveSession(expected) ||
        services == null ||
        _libraryReauthenticationOpen) {
      return false;
    }
    _libraryReauthenticationOpen = true;
    _libraryReauthenticationFor = expected;
    final capturedChoice = _choice;
    var wrongAccount = false;
    var routeDismissed = false;
    final commitAccepted = Completer<void>();
    final committedSession = Completer<AccountSession>();
    try {
      final replacement = await showDialog<AccountSession>(
        context: context,
        builder: (dialogContext) {
          final route = ModalRoute.of(dialogContext);
          bool routeIsCurrent() =>
              mounted &&
              _isActiveSession(expected) &&
              _choice == capturedChoice &&
              !routeDismissed &&
              dialogContext.mounted &&
              route?.isActive == true &&
              route?.isCurrent == true;
          bool canAdopt(Server server, SignInSucceeded result) {
            if (!routeIsCurrent()) return false;
            final issuer = server.metadata?.issuer;
            final matches =
                canonicalOrigin(server.origin) == expected.record.server &&
                issuer != null &&
                canonicalOrigin(issuer) == expected.record.server &&
                accountKeyFor(server.origin, result.account.subject) ==
                    expected.record.accountKey;
            if (!matches) wrongAccount = true;
            return matches;
          }

          return StubeTranslated(
            child: PopScope<Object?>(
              canPop: true,
              onPopInvokedWithResult: (didPop, _) {
                if (didPop) routeDismissed = true;
              },
              child: Scaffold(
                appBar: AppBar(
                  title: Text(
                    title ??
                        PhotosTexts.of(dialogContext).signInAgainForLibrary,
                  ),
                  leading: IconButton(
                    tooltip: PhotosTexts.of(dialogContext).cancelSignIn,
                    onPressed: routeIsCurrent()
                        ? () {
                            routeDismissed = true;
                            Navigator.of(dialogContext).pop();
                          }
                        : null,
                    icon: const Icon(Icons.close),
                  ),
                ),
                body: SafeArea(
                  child: Center(
                    child: ConstrainedBox(
                      constraints: const BoxConstraints(maxWidth: 480),
                      child: SignInPanel(
                        key: const ValueKey<String>('photos-library-reauth'),
                        app: photosOAuthApp,
                        server: expected.server,
                        title: StubeTexts.of(dialogContext)
                            .signInTo(shownAddress(expected.server.origin)),
                        sessions: services.sessions,
                        browser: widget.browser,
                        httpClient: widget.httpClient,
                        flow: _flow,
                        busy: _saving,
                        canAdopt: canAdopt,
                        mismatch: mismatch,
                        isAttemptCurrent: routeIsCurrent,
                        onCommitAccepted: () {
                          if (!commitAccepted.isCompleted) {
                            commitAccepted.complete();
                          }
                        },
                        onSignedIn: (session) {
                          if (!committedSession.isCompleted) {
                            committedSession.complete(session);
                          }
                          if (!_isLibraryReplacement(expected, session)) {
                            wrongAccount = true;
                            if (routeIsCurrent()) {
                              Navigator.of(dialogContext).pop();
                            }
                            return;
                          }
                          if (routeIsCurrent()) {
                            Navigator.of(dialogContext).pop(session);
                          }
                        },
                      ),
                    ),
                  ),
                ),
              ),
            ),
          );
        },
        barrierDismissible: true,
        useRootNavigator: true,
        routeSettings: const RouteSettings(name: 'photos.library-reauth'),
      );
      final adopted =
          replacement ??
          (commitAccepted.isCompleted ? await committedSession.future : null);
      if (adopted != null &&
          _choice == capturedChoice &&
          _isActiveSession(expected) &&
          _isLibraryReplacement(expected, adopted)) {
        if (_pendingAuthenticationFailure case final pending?
            when isCurrentSignOutSession(expected, pending)) {
          _pendingAuthenticationFailure = null;
        }
        await _openAccount(adopted, reauthenticated: true);
        final page = _page;
        // Not on screen if something else was being saved just then: the old session stays.
        return mounted && page is _SignedIn && identical(page.session, adopted);
      } else if (wrongAccount && _isActiveSession(expected)) {
        _show(
          capturedChoice,
          _signedIn(expected, notice: (texts) => texts.otherAccountSignedIn),
        );
      }
      return false;
    } finally {
      _libraryReauthenticationOpen = false;
      _libraryReauthenticationFor = null;
      scheduleMicrotask(_drainPendingAuthenticationFailure);
    }
  }

  Route<void>? _searchRoute;
  AccountSession? _searchRouteSession;
  NavigatorState? _searchNavigator;
  ValueNotifier<({AccountSession session, bool rebound})>? _searchSession;

  static bool _sameIdentity(AccountSession a, AccountSession b) =>
      a.server.origin == b.server.origin &&
      a.record.accountKey == b.record.accountKey;

  /// Ends or rebinds the search route once the session it was opened for is no longer the active
  /// one.
  ///
  /// A session replacement for the same identity (the scoped reauthentication of a 401: same
  /// origin and account) keeps Search open on the new session: the screen starts over, with no
  /// results, images, pages, in-flight work or query, and nothing is replayed across sessions.
  /// Anything else, a sign-out, another account, a server switch or a loss of access, removes the
  /// route, so nothing of it reaches the next identity and a new one always starts empty.
  void _closeSearchRouteIfSessionEnded() {
    final session = _searchRouteSession;
    if (_searchRoute == null ||
        (session != null && _isActiveSession(session))) {
      return;
    }
    final page = _page;
    if (session != null &&
        page is _SignedIn &&
        mounted &&
        _sameIdentity(session, page.session)) {
      final next = page.session;
      _searchRouteSession = next;
      WidgetsBinding.instance.addPostFrameCallback((_) {
        if (!identical(_searchRouteSession, next)) return;
        _searchSession?.value = (session: next, rebound: true);
      });
      return;
    }
    final route = _searchRoute!;
    final navigator = _searchNavigator;
    _searchRoute = null;
    _searchRouteSession = null;
    _searchNavigator = null;
    WidgetsBinding.instance.addPostFrameCallback((_) {
      if (navigator != null && navigator.mounted && route.isActive) {
        navigator.removeRoute(route);
      }
    });
  }

  /// Pushes the search screen for the active [session]; it reads no more than the Library does.
  void _openSearch(AccountSession session, {required bool focusQuery}) {
    final view = discoveryView;
    final services = _services;
    if (view == null || services == null || !_isActiveSession(session)) return;
    if (_searchRoute != null) return;
    final navigator = Navigator.of(context);
    final sessions = ValueNotifier((session: session, rebound: false));
    _searchSession = sessions;
    late final Route<void> route;
    route = MaterialPageRoute<void>(
      settings: const RouteSettings(name: 'photos.search'),
      builder: (_) => ValueListenableBuilder(
        valueListenable: sessions,
        builder: (_, current, _) {
          final session = current.session;
          return StubeTranslated(
            child: PhotosSearchScreen(
              key: ObjectKey(session),
              accountKey: session.record.accountId,
              session: session,
              createVideoClient: _previewClientFor(session),
              identity: DiscoveryIdentity(
                origin: session.server.origin,
                accountKey: session.record.accountKey,
              ),
              snapshot: () => view.snapshot,
              snapshots: view.snapshots,
              now: widget.now,
              gate: _searchGate,
              albums: PhotosSearchAlbumsHost(
                session: session,
                httpClient: widget.httpClient,
                isSessionActive: _isActiveSession,
                onAuthenticationFailure: _authenticationFailure,
                onSignInAgain: _signInAgain,
                retryDeadline: _ownerAlbumRetryDeadline,
                onRetryAfter: _rememberOwnerAlbumRetryDeadline,
                copies: _sendCopy,
                filledByBackup: (album) => _filledByBackup(session, album),
                now: widget.now,
              ),
              focusLoadingOnOpen: current.rebound,
              focusQueryOnOpen: focusQuery && !current.rebound,
              foregroundStarted: _foregroundStarted.stream,
              foregroundConfirmed: _foregroundConfirmed.stream,
              createClient: (generation) => PhotosSearchClient(
                session: session,
                httpClient: widget.httpClient,
                isCurrent: () => _isActiveSession(session),
                searchGeneration: generation,
                snapshot: () => view.snapshot,
              ),
              onRetryAvailability: _retrySearchAvailability,
              onReauthenticate: () =>
                  unawaited(_reauthenticateLibrary(session)),
            ),
          );
        },
      ),
    );
    _searchRoute = route;
    _searchRouteSession = session;
    _searchNavigator = navigator;
    unawaited(
      navigator.push<void>(route).whenComplete(() {
        if (!identical(_searchRoute, route)) return;
        _searchRoute = null;
        _searchRouteSession = null;
        _searchNavigator = null;
        _searchSession = null;
        sessions.dispose();
      }),
    );
  }

  /// The account that just signed in, while it is decided ([offered] false) whether it is offered
  /// backup setup, and while the step shows.
  ({String account, bool offered})? _backupStep;

  /// Accounts the last start found with an offered step that nobody answered: each is offered it
  /// again when it is on screen.
  final Set<String> _backupStepOwed = <String>{};

  bool get _offersBackupStep =>
      widget.backupOnboarding != null ||
      (widget.offerBackupAfterSignIn && _backupAllowed);

  /// Takes the accounts a start found on this phone: none of them is new to it, so a later
  /// sign-in of theirs is not their first. One whose step was not answered still owes it.
  Future<void> _markKnownAccounts(
    _Services services,
    RestoreResult result,
  ) async {
    if (!_offersBackupStep) return;
    for (final record in [
      for (final session in result.sessions) session.record,
      ...result.signedOut,
      for (final entry in result.unavailable) entry.record,
    ]) {
      // A sign-in that is still being decided is new, whoever restores it meanwhile.
      if (record.accountKey == _backupStep?.account) continue;
      final owes = await knownAccountOwesBackupStep(
        services.directories.durableFor(record.server, record.accountId),
      );
      if (owes) _backupStepOwed.add(record.accountKey);
    }
  }

  Future<void> _decideBackupStep(AccountSession session) async {
    final account = session.record.accountKey;
    bool waiting() =>
        mounted && _backupStep == (account: account, offered: false);
    final offer = await takeBackupStep(
      durable: _services!.directories.durableFor(
        session.record.server,
        session.record.accountId,
      ),
      scope: backupScopeFor(session.record.server, session.record.accountId),
      openLedger: widget.openBackupLedger ?? openExistingBackupLedger,
      stillWanted: waiting,
    );
    if (!waiting()) return;
    setState(
      () => _backupStep = offer ? (account: account, offered: true) : null,
    );
  }

  void _askBackupStep(AccountSession session) {
    _backupStepOwed.remove(session.record.accountKey);
    _backupStep = (account: session.record.accountKey, offered: false);
    unawaited(_decideBackupStep(session));
  }

  void _answerBackupStep(AccountSession session) {
    answerBackupStep(
      _services!.directories.durableFor(
        session.record.server,
        session.record.accountId,
      ),
    );
    setState(() => _backupStep = null);
  }

  Widget _backupStepPage(AccountSession session) => StubeTranslated(
    child: Builder(
      builder: (context) => Scaffold(
        key: const ValueKey<String>('photos-backup-step'),
        appBar: AppBar(
          title: Text(
            PhotosTexts.ofScreen(context).backupWords.page.setUpTitle,
          ),
        ),
        body: SafeArea(
          child: PhotosBackupOnboarding(
            key: ValueKey<String>(session.record.accountKey),
            scope: backupScopeFor(
              session.record.server,
              session.record.accountId,
            ),
            ports:
                widget.backupOnboarding ??
                _backupFor(session, _services!.directories).ports,
            now: widget.now ?? DateTime.now,
            onFinished: (_) => _answerBackupStep(session),
          ),
        ),
      ),
    ),
  );

  Route<void>? _backupRoute;
  AccountSession? _backupRouteSession;
  ValueNotifier<AccountSession>? _backupShown;
  NavigatorState? _backupNavigator;

  /// Rebinds or removes the Backup screen once the session it shows is no longer the active one.
  ///
  /// A session replaced for the same identity (a reauthentication) keeps the screen, bound to
  /// the new session; a sign-out, another account or a server switch removes it, and a new screen
  /// always starts from its own account's folder.
  void _closeBackupRouteIfSessionEnded() {
    final session = _backupRouteSession;
    final page = _page;
    if (_backupRoute == null) return;
    if (session != null &&
        page is _SignedIn &&
        mounted &&
        _sameIdentity(session, page.session)) {
      final next = page.session;
      if (identical(session, next)) return;
      _backupRouteSession = next;
      WidgetsBinding.instance.addPostFrameCallback((_) {
        if (!identical(_backupRouteSession, next)) return;
        _backupShown?.value = next;
      });
      return;
    }
    final route = _backupRoute!;
    final navigator = _backupNavigator;
    _backupRoute = null;
    _backupRouteSession = null;
    _backupNavigator = null;
    WidgetsBinding.instance.addPostFrameCallback((_) {
      if (navigator != null && navigator.mounted && route.isActive) {
        navigator.removeRoute(route);
      }
    });
  }

  PhotosBackup? _backup;
  AccountSession? _backupSession;

  /// Whether the Backup screen can set up and start a backup: on an iPhone and on Android,
  /// whose foreground backup is wired, or where a test injects its own. Elsewhere the screen
  /// stays read-only.
  bool get _backupAllowed =>
      widget.backupBuilder != null ||
      defaultTargetPlatform == TargetPlatform.iOS ||
      defaultTargetPlatform == TargetPlatform.android;

  /// The backup of [session]'s account on this phone: one per signed-in session, made when the
  /// Backup screen first asks and shared by every visit to it, so a run that goes while the screen
  /// is left is the same run the person finds again, and no second one can start beside it.
  PhotosBackup _backupFor(
    AccountSession session,
    AccountDirectories directories,
  ) {
    final held = _backup;
    if (held != null && identical(_backupSession, session)) return held;
    _retireBackup();
    bool isCurrent() => _isActiveSession(session);
    final made =
        widget.backupBuilder?.call(session, isCurrent) ??
        PhotosBackup(
          session: session,
          directories: directories,
          httpClient: widget.httpClient,
          isCurrent: isCurrent,
          onAuthenticationFailure: _authenticationFailure,
          openLedger: widget.openBackupLedger ?? openExistingBackupLedger,
          clock: widget.now,
          tasks: _tasks,
          offerAutomatic: widget.offerAutomaticBackup,
          words: () => PhotosTexts.inLanguage(_language).backupWords,
        );
    made.openRunning.addListener(_openRunChanged);
    made.runEnds.listen((_) => _lookForStuck(session));
    made.automatic?.on.addListener(() => _lookForStuck(session));
    made.onSaved = (waiting) => _onStuckNotice(() async {
      final notice = _stuckNoticeOf(directories, session.record);
      if (notice == null || !_isActiveSession(session)) return;
      await notice.saved(
        _stuckWords,
        now: (widget.now ?? DateTime.now)(),
        waiting: waiting,
      );
    });
    _backup = made;
    _backupSession = session;
    return made;
  }

  /// Ends the backup of the session that went (a sign-out, another account, a server switch, a
  /// reauthentication): its run stops, its ledger closes and it refuses anything after.
  void _retireBackupIfStale() {
    final session = _backupSession;
    if (_backup != null && (session == null || !_isActiveSession(session))) {
      _retireBackup();
    }
  }

  void _retireBackup() {
    final old = _backup;
    _backup = null;
    _backupSession = null;
    old?.openRunning.removeListener(_openRunChanged);
    if (old != null) unawaited(old.close());
  }

  /// The last step of a sign-out, once the account's run has really stopped (its ledger is closed, so
  /// it can hand nothing more to the system): whatever the system still holds for the account goes.
  /// The purge in the sign-out's own hook comes first and does not wait for any run; this one catches
  /// what a run between two items made after it.
  ///
  /// It is never awaited by the sign-out: a run's own call can be what ended the session (a refused
  /// token ends in a sign-out), and the run may wait for that call, so waiting for the run here
  /// could wait for ever. The notice and the next start do not depend on it; a purge that never
  /// comes is the next start's `retain`.
  ///
  /// It is skipped when the same account is open again by then: the new session's chunks are its
  /// own, and what the old run left is what the reconcile finds.
  void _endNativeUploadsOf(AccountSession session) {
    final cleanup = _nativeCleanup;
    final held = identical(_backupSession, session) ? _backup : null;
    if (held != null) {
      _backup = null;
      _backupSession = null;
    }
    unawaited(() async {
      if (held != null) {
        try {
          await held.close();
        } on Object {
          // Nothing more can be done for a run that did not close.
        }
      }
      if (_isOpenAgain(session)) return;
      await cleanup?.signedOut(session.record);
      if (_tellsShares) await _shareNotices.forget(session.record.accountKey);
    }());
  }

  /// Whether another session of [gone]'s account is signed in now (the person signed in again).
  bool _isOpenAgain(AccountSession gone) {
    final key = gone.record.accountKey;
    bool again(AccountSession s) =>
        !identical(s, gone) && s.record.accountKey == key;
    final page = _shown;
    return _restoredSessions.any(again) ||
        (page is _SignedIn && again(page.session));
  }

  Route<void>? _importsRoute;
  ImportQueueHolder? _importsRouteHolder;
  NavigatorState? _importsNavigator;
  VoidCallback? _importsRouteWatch;

  /// The engine-backed source of the open Imports screen, which follows the import's publication.
  ImportsLiveSource<QueueImportSource>? _importsLive;

  /// Removes the Imports screen, once the frame in progress is done.
  void _retireImportsRoute() {
    final route = _importsRoute;
    if (route == null) return;
    final navigator = _importsNavigator;
    // The screen is going: nothing it follows may change it now. The route's own end closes what
    // it holds.
    _importsLive?.stop();
    _importsLive = null;
    _importsRouteHolder?.offered.removeListener(_importsRouteWatch!);
    _importsRoute = null;
    _importsRouteHolder = null;
    _importsNavigator = null;
    _importsRouteWatch = null;
    WidgetsBinding.instance.addPostFrameCallback((_) {
      if (navigator != null && navigator.mounted && route.isActive) {
        navigator.removeRoute(route);
      }
    });
  }

  /// Retires the Imports screen once what it shows is not the shown session's current binding:
  /// another session, even of the same account, another household, a signed-out or revoked
  /// token, a holder that was replaced, or an offer that went away. Asked on every build and
  /// when the app resumes, and by the holder's own offer going away.
  void _retireImportsRouteIfStale() {
    if (_importsRoute == null) return;
    final page = _page;
    if (mounted && page is _SignedIn) {
      final holder = _importsOf(page.session);
      if (holder != null &&
          identical(holder, _importsRouteHolder) &&
          holder.offered.value) {
        return;
      }
    }
    _retireImportsRoute();
  }

  /// Looks at the import binding again, outside a build: a holder made under another binding is
  /// replaced and disposed (which takes its entry away), and a stale screen is retired.
  void _reevaluateImports() {
    final page = _page;
    if (mounted && page is _SignedIn) {
      _importsOf(page.session);
    } else {
      _dropImports();
    }
    _retireImportsRouteIfStale();
  }

  /// Pushes the Imports screen of the active [session] when it has imports to show now.
  void _openImports(AccountSession session) {
    if (!_isActiveSession(session) || _importsRoute != null) return;
    final holder = _importsOf(session);
    if (holder == null || !holder.offered.value) return;
    final navigator = Navigator.of(context);
    // The screen may open before the import has published its engine (a cold start still taking
    // up confirmed work): it shows the holder's read-only source until then, and switches to one
    // engine-backed source when the same import publishes, without being reopened.
    final import = _shareImport;
    final live = ImportsLiveSource<QueueImportSource>(
      published: import?.published,
      make: () =>
          identical(_shareImport, import) ? _liveImportSource(session) : null,
      close: (source) => source.close(),
    );
    late final Route<void> route;
    route = MaterialPageRoute<void>(
      settings: const RouteSettings(name: 'photos.imports'),
      builder: (_) => ValueListenableBuilder<ImportQueueSource?>(
        valueListenable: holder.source,
        builder: (_, source, _) => ValueListenableBuilder<QueueImportSource?>(
          valueListenable: live.source,
          builder: (_, engine, _) => ImportQueueScreen(
            source: source == null ? null : engine ?? source,
          ),
        ),
      ),
    );
    void watch() {
      if (!holder.offered.value) _retireImportsRoute();
    }

    _importsRoute = route;
    _importsRouteHolder = holder;
    _importsNavigator = navigator;
    _importsRouteWatch = watch;
    _importsLive = live;
    holder.offered.addListener(watch);
    unawaited(
      navigator.push<void>(route).whenComplete(() {
        live.dispose();
        if (identical(_importsLive, live)) _importsLive = null;
        if (!identical(_importsRoute, route)) return;
        holder.offered.removeListener(watch);
        _importsRoute = null;
        _importsRouteHolder = null;
        _importsNavigator = null;
        _importsRouteWatch = null;
      }),
    );
  }

  Future<bool> _filledByBackup(AccountSession session, String album) async {
    final services = _services;
    if (services == null || !_backupAllowed || !_isActiveSession(session)) {
      return false;
    }
    final record = session.record;
    final albums = await _backupFor(session, services.directories).filledAlbums(
      services.directories.durableFor(record.server, record.accountId),
    );
    return albums.contains(album);
  }

  /// Pushes the Backup screen of the active [session]'s account on this phone and says when the
  /// person left it.
  void _openBackup(AccountSession session, {VoidCallback? onLeft}) {
    final services = _services;
    if (services == null ||
        !_isActiveSession(session) ||
        _backupRoute != null) {
      return;
    }
    final navigator = Navigator.of(context);
    final record = session.record;
    final durable = services.directories.durableFor(
      record.server,
      record.accountId,
    );
    final scope = backupScopeFor(record.server, record.accountId);
    final shown = _backupShown = ValueNotifier(session);
    late final Route<void> route;
    route = MaterialPageRoute<void>(
      settings: const RouteSettings(name: 'photos.backup'),
      builder: (_) => ValueListenableBuilder<AccountSession>(
        valueListenable: shown,
        builder: (context, session, _) {
          final backup = _backupAllowed && _isActiveSession(session)
              ? _backupFor(session, services.directories)
              : null;
          return PhotosBackupPage(
            readReports: OwnerAlbumContentsClient(
              session: session,
              httpClient: widget.httpClient,
              isCurrent: () => _isActiveSession(session),
              onAuthenticationFailure: _authenticationFailure,
            ).listPhoneBackups,
            key: ValueKey<String>(record.accountKey),
            resolve: () => resolveBackupEnrollment(
              durable: durable,
              scope: scope,
              openLedger: widget.openBackupLedger ?? openExistingBackupLedger,
            ),
            now: widget.now ?? DateTime.now,
            backup: backup,
            onSignIn: () => _reauthenticateLibrary(
              session,
              title: PhotosTexts.of(context).signInAgainForBackup,
              mismatch: PhotosTexts.of(context)
                  .otherAccountForBackup('${record.name}'),
            ),
            stuckNotice: switch (_stuckNoticeOf(
              services.directories,
              session.record,
            )) {
              final notice? => StuckNoticeTile(
                key: ObjectKey((session, 'stuck')),
                notice: notice,
                onTurnedOn: () => _lookForStuck(session),
              ),
              null => null,
            },
            overdueNotice: OverdueBackupNotice(
              key: ObjectKey(session),
              read: () => _readOverdueBackup(session),
              changes: backup?.runEnds,
              choice: backup?.automatic?.on,
            ),
          );
        },
      ),
    );
    _backupRoute = route;
    _backupRouteSession = session;
    _backupNavigator = navigator;
    unawaited(
      navigator.push<void>(route).whenComplete(() {
        if (!identical(_backupRoute, route)) return;
        _backupRoute = null;
        _backupRouteSession = null;
        _backupNavigator = null;
        _lookForStuck(session);
        onLeft?.call();
      }),
    );
  }

  Future<OverdueBackup?> _readOverdueBackup(AccountSession session) async {
    final services = _services;
    if (services == null || !_isActiveSession(session)) return null;
    final record = session.record;
    return readOverdueBackup(
      durable: services.directories.durableFor(record.server, record.accountId),
      scope: backupScopeFor(record.server, record.accountId),
      openLedger: widget.openBackupLedger ?? openExistingBackupLedger,
      now: (widget.now ?? DateTime.now)(),
    );
  }

  bool _backupRunning(AccountSession session) =>
      identical(_backupSession, session) &&
      ((_backup?.launcher.running ?? false) ||
          (_backup?.openRunning.value ?? false));

  // Counts the starts and ends of the runs that opening makes, for the pill to read again.
  final _openRunChanges = ValueNotifier<int>(0);

  void _openRunChanged() => _openRunChanges.value++;

  Future<BackupSummary?> _readBackupSummary(AccountSession session) async {
    final services = _services;
    if (services == null || !_isActiveSession(session)) return null;
    final record = session.record;
    return readBackupSummary(
      durable: services.directories.durableFor(record.server, record.accountId),
      scope: backupScopeFor(record.server, record.accountId),
      openLedger:
          widget.openPillLedger ??
          widget.openBackupLedger ??
          openExistingBackupLedger,
      now: (widget.now ?? DateTime.now)(),
      running: _backupRunning(session),
      countUnrecorded: _unrecordedCounter(session, services.directories),
    );
  }

  Future<WaitingToBackUp?> _readWaitingToBackUp(AccountSession session) async {
    final services = _services;
    if (services == null || !_isActiveSession(session)) return null;
    final record = session.record;
    return readWaitingToBackUp(
      durable: services.directories.durableFor(record.server, record.accountId),
      scope: backupScopeFor(record.server, record.accountId),
      openLedger:
          widget.openPillLedger ??
          widget.openBackupLedger ??
          openExistingBackupLedger,
      now: (widget.now ?? DateTime.now)(),
      countUnrecorded: _unrecordedCounter(session, services.directories),
    );
  }

  CountUnrecorded _unrecordedCounter(
    AccountSession session,
    AccountDirectories directories,
  ) => (ledger, deviceId, {required record}) async {
    if (!_isActiveSession(session)) return null;
    return _backupFor(
      session,
      directories,
    ).unrecorded(ledger, deviceId, record: record);
  };

  Future<bool?> _readSharedStillAdding(AccountSession session) async {
    final services = _services;
    if (services == null || !_isActiveSession(session)) return null;
    final record = session.record;
    return readSharedStillAdding(
      file: importQueueFileFor(
        services.directories.durableFor(record.server, record.accountId),
      ),
      scope: backupScopeFor(record.server, record.accountId),
      open: widget.openImportQueue ?? openExistingImportQueue,
      inbox: widget.shareImport?.inbox,
    );
  }

  Future<RestoreAttention?> _readRestoreAttention(
    AccountSession session,
  ) async {
    final services = _services;
    if (services == null || !_isActiveSession(session)) return null;
    final record = session.record;
    return readRestoreAttention(
      durable: services.directories.durableFor(record.server, record.accountId),
      scope: backupScopeFor(record.server, record.accountId),
      openLedger: widget.openBackupLedger ?? openExistingBackupLedger,
    );
  }

  (AccountSession, SavedPhotosLibrary)? _savedLibrary;

  /// The chosen Library filter: it stays while the app runs, one account at a time.
  (AccountSession, ValueNotifier<PhotosLibraryFilter>)? _libraryFilter;

  Widget _buildLibraryContent(AccountSession session) {
    final activeSession = session;
    final libraryClient = PhotosLibraryClient(
      session: session,
      httpClient: widget.httpClient,
      isCurrent: () => _isActiveSession(session),
      refreshGeneration: () => _libraryRequestGenerationFor(session),
    );
    final record = session.record;
    var saved = _savedLibrary;
    if (saved == null || !identical(saved.$1, session)) {
      saved?.$2.dispose();
      saved = _savedLibrary = (
        session,
        SavedPhotosLibrary(
          client: libraryClient,
          session: session,
          isCurrent: () => _isActiveSession(session),
          directory: _services!.directories.sessionCacheFor(
            record.server,
            record.accountId,
          ),
        ),
      );
    }
    final library = saved.$2;
    var chosen = _libraryFilter;
    if (chosen == null || !identical(chosen.$1, session)) {
      chosen?.$2.dispose();
      chosen = _libraryFilter = (
        session,
        ValueNotifier(PhotosLibraryFilter.all),
      );
    }
    final filter = chosen.$2;
    return StubeTranslated(
      child: PhotosLibraryScreen(
        keepsContent: true,
        session: session,
        filter: filter,
        offline: library.offline,
        createLoader: (activeSession) {
          // A loader reads one filter for as long as it lives.
          final shown = filter.value;
          return PhotosLibraryMonthLoader(
            readBuckets: () => library.listTimelineBuckets(filter: shown),
            readMonth: (key) => library.getTimelineBucket(key, filter: shown),
            isSessionCurrent: () =>
                identical(activeSession, session) && _isActiveSession(session),
            refreshGeneration: () => _libraryRequestGenerationFor(session),
          );
        },
        isSessionActive: _isActiveSession,
        createThumbnailLoader: (activeSession, _) =>
            PhotosLibraryThumbnailLoader(
              accountKey: activeSession.record.accountId,
              fetch:
                  ({
                    required assetId,
                    required thumbV,
                    required transfer,
                    required canSendRequest,
                  }) => library.getAssetThumbnail(
                    assetId: assetId,
                    thumbV: thumbV,
                    transfer: transfer,
                    canSendRequest: canSendRequest,
                  ),
              now: widget.now,
            ),
        sendCopy: _sendCopy,
        createPreviewClient: _previewClientFor(activeSession),
        now: widget.now,
        readSucceeded: _searchScopeOf(session)?.libraryRead,
        refreshRequest: _libraryRefreshRequestFor(session),
        currentRefreshRequest: () => _libraryRefreshRequestFor(session),
        newPhotosRequest: _newPhotosRequest,
        onRefreshStarted: () => _beginLibraryRefresh(session),
        onDestinationVisibilityChanged: (visible) =>
            _libraryDestinationVisibilityChanged(session, visible),
        onReauthenticate: () => unawaited(_reauthenticateLibrary(session)),
        onOpenBackup: _backupAllowed
            ? () => _openBackup(
                session,
                onLeft: () => _onLibraryReturned(session),
              )
            : null,
      ),
    );
  }

  /// Signs [session]'s account out, if its sign-in has really ended. A server that refuses
  /// even a fresh token has not ended it: the screen says so and the person stays.
  Future<void> _authenticationFailure(AccountSession session) async {
    if (await _signInEnded(session)) {
      await _signOut(session, authenticationFailure: true);
    }
  }

  Future<bool> _signInEnded(AccountSession session) async =>
      session.tokens.serverConfirmedRevocation ||
      await session.tokens.presence() == TokenPresence.absent;

  /// The person asked to sign in again, or opened something that was refused.
  Future<void> _signInAgain(AccountSession session) async {
    if (await _signInEnded(session)) {
      await _signOut(session, authenticationFailure: true);
    } else {
      await _reauthenticateLibrary(session);
    }
  }

  // ---- The iPhone Share extension's snapshot (photos-share-import 5.2), armed only by
  // `widget.shareSnapshot`.

  /// Tells the snapshot who is signed in and who is in front, now. Asked at every point that moves
  /// that (a restore, a sign-in, a switch, the token that brings a household, the return to the
  /// front); the feed leaves an unchanged file alone and lists the albums at most every ten
  /// minutes. It never waits for the server and never fails the app.
  void _publishShareSnapshot() {
    final setup = widget.shareSnapshot;
    if (setup == null || !mounted || _services == null) return;
    final page = _page;
    final active = page is _SignedIn ? page.session : null;
    final sessions = [
      ..._restoredSessions,
      if (active != null &&
          !_restoredSessions.any(
            (s) => s.record.accountKey == active.record.accountKey,
          ))
        active,
    ];
    unawaited(
      setup.feed.refresh(
        accounts: [for (final session in sessions) _snapshotInputOf(session)],
        active: active == null ? null : _snapshotScopeOf(active),
        photosModuleOn: active?.server.info.hasModule('photos') ?? true,
        albums: active == null ? null : () => _snapshotAlbumsOf(active, setup),
      ),
    );
  }

  AccountScope _snapshotScopeOf(AccountSession session) =>
      backupScopeFor(session.record.server, session.record.accountId);

  /// The household of the live token, else the one the record last knew; none once the server
  /// ended the session. The sign-in id is the record's own, so a token refresh or a restart keeps
  /// it and only a new sign-in has another (never derived from a token).
  SnapshotAccountInput _snapshotInputOf(AccountSession session) {
    final record = session.record;
    final revoked = session.tokens.serverConfirmedRevocation;
    final language = AccountLanguage(
      session,
      directories: _services!.directories,
      httpClient: widget.httpClient,
    ).saved();
    return SnapshotAccountInput(
      scope: _snapshotScopeOf(session),
      origin: canonicalOrigin(record.server).toString(),
      household: revoked ? null : session.tokens.household ?? record.household,
      signInId: record.signInId,
      name: record.name,
      email: record.email,
      language: language,
      says: PhotosTexts.inLanguage(
        StubeLanguage.ofTag(language) ?? StubeLanguageScope.deviceOf(context),
      ),
    );
  }

  Future<List<AlbumListing>> _snapshotAlbumsOf(
    AccountSession session,
    ShareSnapshotSetup setup,
  ) {
    bool isCurrent() => _isActiveSession(session);
    final custom = setup.listAlbums;
    if (custom != null) return custom(session, isCurrent);
    return SdkAlbums.forSession(
      session,
      httpClient: widget.httpClient,
      isCurrent: isCurrent,
      // The Library's own reads end an account that lost its sign-in; a list made for the
      // snapshot only gives up.
      onAuthenticationFailure: (_) async {},
    ).list();
  }

  /// A sign-out takes the account out of the snapshot, with its albums, before anything else
  /// writes it. The account is also out of the list the next write is made from.
  void _forgetShareSnapshot(AccountSession session) {
    final setup = widget.shareSnapshot;
    if (setup == null) return;
    _restoredSessions = [
      for (final s in _restoredSessions)
        if (s.record.accountKey != session.record.accountKey) s,
    ];
    unawaited(setup.feed.forget(_snapshotScopeOf(session)));
  }

  /// Confirms the still-active session, persists its safe next route, then delegates all
  /// account cleanup to the SDK. No account data is touched when the chooser cannot be saved.
  Future<void> _signOut(
    AccountSession session, {
    bool authenticationFailure = false,
  }) async {
    final page = _page;
    if (page is! _SignedIn || !isCurrentSignOutSession(session, page.session)) {
      return;
    }
    final replacing = _libraryReauthenticationFor;
    if (_saving ||
        _checking ||
        (authenticationFailure &&
            replacing != null &&
            isCurrentSignOutSession(session, replacing))) {
      if (authenticationFailure) _pendingAuthenticationFailure = session;
      return;
    }
    if (identical(_pendingAuthenticationFailure, session)) {
      _pendingAuthenticationFailure = null;
    }
    final turn = ++_choice;
    final store = _services!.selection;
    _setSaving(true);
    late final SignOutRecoveryAttempt attempt;
    try {
      attempt = await store.beginSignOut(
        session.record.accountKey,
        canonicalOrigin(session.record.server).toString(),
        cause: authenticationFailure
            ? SignOutCause.authFailure
            : SignOutCause.explicit,
        // What the iPhone extension calls this sign-in: a share it confirmed under it is not
        // taken for the account once the person ended it.
        endedSignIn: switch (session.record.signInId) {
          final id? => shareSignInId(id),
          null => null,
        },
      );
    } on Object {
      _show(turn, _signedIn(session, notice: (texts) => texts.notSignedOut));
      _setSaving(false);
      return;
    }
    Future<bool> rollbackAttempt() async {
      try {
        return await store.rollbackSignOut(attempt);
      } on Object {
        // A failed rollback leaves the new durable marker in place.
        return false;
      }
    }

    if (!_isCurrent(turn) ||
        _page is! _SignedIn ||
        !isCurrentSignOutSession(session, (_page as _SignedIn).session)) {
      await rollbackAttempt();
      _setSaving(false);
      return;
    }

    final wasAuthenticatedThisRun = _authenticatedThisRun.remove(
      session.record.accountKey,
    );
    final serverConfirmedRevocation = session.tokens.serverConfirmedRevocation;
    SignOutRecoveryStatus? recoveryStatus;
    String? recoveryNotice;
    final run = SignOutRun(session, attempt);
    _signOutRuns.register(run);
    try {
      final saved = _savedLibrary?.$2;
      await saved?.suspend();
      final outcome = await _services!.sessions.signOut(session);
      if (outcome is AccountSignOutBlocked) {
        saved?.resume();
        if (serverConfirmedRevocation) {
          recoveryStatus = SignOutRecoveryStatus.revokedSecret;
          recoveryNotice = _says.signOutUnchecked;
        } else {
          final markerRestored = await rollbackAttempt();
          if (markerRestored && wasAuthenticatedThisRun) {
            _authenticatedThisRun.add(session.record.accountKey);
          }
          _show(
            turn,
            _signedIn(
              session,
              notice: switch (outcome.reason) {
                SignOutBlock.accountLocked => (
                  PhotosTexts texts,
                ) => texts.signOutBusy,
                SignOutBlock.lockUnavailable => (
                  PhotosTexts texts,
                ) => texts.signOutNotVerified,
              },
            ),
          );
        }
      } else if (outcome case AccountSignOutPartial(:final leftover)) {
        if (leftover == SignOutLeftover.secret) {
          if (serverConfirmedRevocation) {
            recoveryStatus = SignOutRecoveryStatus.revokedSecret;
            recoveryNotice = _says.signOut(recoveryStatus);
          } else {
            saved?.resume();
            final markerRestored = await rollbackAttempt();
            if (markerRestored && wasAuthenticatedThisRun) {
              _authenticatedThisRun.add(session.record.accountKey);
            }
            _show(
              turn,
              _signedIn(session, notice: (texts) => texts.signInNotRemoved),
            );
          }
        } else {
          recoveryStatus = switch (leftover) {
            SignOutLeftover.revokedSecret =>
              SignOutRecoveryStatus.revokedSecret,
            SignOutLeftover.record => SignOutRecoveryStatus.record,
            SignOutLeftover.cache => SignOutRecoveryStatus.cache,
            SignOutLeftover.secret => SignOutRecoveryStatus.secret,
          };
          recoveryNotice = _says.signOut(recoveryStatus);
        }
      } else if (outcome case AccountSignedOut(:final revoked)) {
        final revocationConfirmed = revoked || serverConfirmedRevocation;
        recoveryStatus = revocationConfirmed
            ? SignOutRecoveryStatus.completed
            : SignOutRecoveryStatus.revocationUnconfirmed;
        recoveryNotice = _says.signOut(recoveryStatus);
      }
      if (recoveryStatus != null) {
        var outcomeSaved = true;
        if (recoveryStatus == SignOutRecoveryStatus.revokedSecret) {
          try {
            if (await store.recordRevokedSignOut(attempt)) {
              _suppressedAccounts = {
                ..._suppressedAccounts,
                session.record.accountKey,
              };
            }
          } on Object {
            // The pending chooser remains and is itself a durable suppression on relaunch.
            outcomeSaved = false;
          }
        } else {
          try {
            await store.updateSignOutStatus(
              attempt,
              recoveryStatus,
              importCleaned: run.importCleaned,
              covered: run.covered,
            );
          } on Object {
            // The original durable pending marker still prevents automatic fallback.
            outcomeSaved = false;
          }
        }
        if (!outcomeSaved) {
          recoveryNotice = _says.signOut(SignOutRecoveryStatus.interrupted);
        }
      }
    } on Object {
      recoveryStatus = SignOutRecoveryStatus.interrupted;
      recoveryNotice = _says.signOut(SignOutRecoveryStatus.interrupted);
      try {
        await store.updateSignOutStatus(
          attempt,
          recoveryStatus,
          importCleaned: run.importCleaned,
          covered: run.covered,
        );
      } on Object {
        // The pre-cleanup marker is still durable.
      }
    } finally {
      _signOutRuns.finish(run);
      _setSaving(false);
    }
    if (recoveryStatus != null) {
      _unbindDiscovery(session);
      _forgetShareSnapshot(session);
      _endNativeUploadsOf(session);
      // Signing out takes the notice back, and the switch is off again.
      final notice = _stuckNoticeOf(_services!.directories, session.record);
      if (notice != null) _onStuckNotice(notice.turnOff);
    }
    if (recoveryNotice != null && mounted && _isCurrent(turn)) {
      await _start(signOutNotice: recoveryNotice);
    }
  }

  /// Leaves [from] for the address screen; the system's back comes back to it.
  void _useAnotherAddress(_Page from) {
    if (_saving) {
      return;
    }
    _choice++;
    setState(
      () => _page = _Connect(
        null,
        const [],
        from,
        from is _SignIn ? from.pending : null,
      ),
    );
  }

  void _backFromConnect(_Page back) {
    if (_saving) {
      return;
    }
    _choice++;
    setState(() => _page = back);
  }

  /// Stops following the server of a pending step: the pending server is forgotten, the selected
  /// account is left as it is, and the page is worked out again. A failed save keeps the step and
  /// says so.
  Future<void> _dontFollow(_SignIn page) async {
    if (_saving || _checking) {
      return;
    }
    setState(() => _saving = true);
    final turn = ++_choice;
    final store = _services!.selection;
    try {
      await store.dropPending();
    } on Object {
      store.noteUnusable('selection_write_failed');
      _show(
        turn,
        _SignIn(page.server, _says.choiceNotSaved, page.openable, page.pending),
      );
      return;
    } finally {
      _setSaving(false);
    }
    if (mounted && turn == _choice) {
      unawaited(_start());
    }
  }

  /// A server was saved from the address screen reached from a pending step: the pending server
  /// is forgotten unless it is the one that was saved.
  ///
  /// When that cannot be saved, the server is still added and its sign-in step says so quietly;
  /// nothing else changes, so the next start shows the pending step again with its exits.
  Future<String?> _added(Server added, String pending) async {
    final origin = canonicalOrigin(added.origin);
    if (origin.toString() == pending) {
      return null;
    }
    final store = _services!.selection;
    try {
      await store.dropPending();
    } on Object {
      store.noteUnusable('selection_write_failed');
      return _says.addedStillMoving(origin, pending);
    }
    return null;
  }

  /// The sign-in step for [server]. Once the sign-in is kept the account opens like one chosen
  /// from a list: shown at once, then saved as the one to open next time.
  Widget _panel(
    _Services services,
    Server server,
    String title,
    String? notice,
    VoidCallback useAnotherAddress, {
    String? declineLabel,
    VoidCallback? onDecline,
  }) => SignInPanel(
    key: ValueKey(canonicalOrigin(server.origin)),
    app: photosOAuthApp,
    server: server,
    title: title,
    notice: notice,
    sessions: services.sessions,
    browser: widget.browser,
    httpClient: widget.httpClient,
    flow: _flow,
    busy: _saving,
    declineLabel: declineLabel,
    onDecline: onDecline,
    onSignedIn: (session) {
      if (!mounted) return;
      if (_offersBackupStep) _askBackupStep(session);
      unawaited(_openAccount(session, reauthenticated: true));
    },
    onUseAnotherAddress: useAnotherAddress,
  );

  @override
  Widget build(BuildContext context) => _page is _SignedIn
      // The pages of a signed-in person are in English until they are translated.
      ? _screen(context)
      : StubeTranslated(child: _screen(context));

  Widget _screen(BuildContext context) {
    final open = _page.openable;
    final body = _body(context);
    if (open.isEmpty) {
      return body;
    }
    final tokens = Theme.of(context).extension<StubeTokens>()!;
    Widget recoveryChoice(_Open item) {
      final VoidCallback? onOpen = _saving || item.explanation != null
          ? null
          : () => _openAccount(item.session);
      return Column(
        mainAxisSize: MainAxisSize.min,
        children: [
          Semantics(
            button: true,
            enabled: onOpen != null,
            label: item.label,
            hint: item.explanation,
            onTap: onOpen,
            child: ExcludeSemantics(
              child: TextButton(
                onPressed: onOpen,
                style: touchTarget(),
                child: AddressText(item.label, textAlign: TextAlign.center),
              ),
            ),
          ),
          if (item.explanation case final explanation?)
            Padding(
              padding: EdgeInsets.symmetric(horizontal: tokens.space4),
              child: Text(explanation, textAlign: TextAlign.center),
            ),
        ],
      );
    }

    return Material(
      child: Column(
        children: <Widget>[
          Expanded(
            child: MediaQuery.removePadding(
              context: context,
              removeBottom: true,
              child: body,
            ),
          ),
          SafeArea(
            top: false,
            child: ConstrainedBox(
              constraints: BoxConstraints(
                maxHeight: MediaQuery.sizeOf(context).height * 0.4,
              ),
              child: SingleChildScrollView(
                primary: false,
                padding: EdgeInsets.only(
                  left: tokens.space6,
                  right: tokens.space6,
                  bottom: tokens.space4,
                ),
                child: Column(
                  mainAxisSize: MainAxisSize.min,
                  children: <Widget>[
                    for (final item in open) recoveryChoice(item),
                  ],
                ),
              ),
            ),
          ),
        ],
      ),
    );
  }

  Widget _body(BuildContext context) {
    final services = _services;
    final page = _page;
    if (page is! _SignedIn) {
      _dropSearchScope();
      _dropImports();
      _endShareImport();
      _polledImport = null;
    } else {
      if (widget.shareImport != null) {
        final import = _shareImportOf(page.session);
        if (_firstPollFor(import)) {
          WidgetsBinding.instance.addPostFrameCallback((_) {
            _resumeConfirmedImport(import);
            _shareFlow?.poll();
          });
        }
      }
      // Looks for the account's queue file once its screen shows, so the entry is there, or
      // not, by the time the menu opens.
      _importsOf(page.session);
      _finishOwedImport(page.session);
    }
    _retireImportsRouteIfStale();
    _closeSearchRouteIfSessionEnded();
    _closeBackupRouteIfSessionEnded();
    _retireBackupIfStale();
    if (page is _SignedIn) {
      final account = page.session.record.accountKey;
      // Another account on screen: the other's step waits, unanswered, until it is shown again.
      if (_backupStep case final step? when step.account != account) {
        if (step.offered) _backupStepOwed.add(step.account);
        _backupStep = null;
      }
      if (_backupStepOwed.contains(account)) _askBackupStep(page.session);
    }
    _keepSchedule(page);
    _keepStuckNotice(page);
    if (_stuckTapped) {
      WidgetsBinding.instance.addPostFrameCallback((_) => _openTappedBackup());
    }
    _backUpAfterFirstFrame(page);
    return switch (page) {
      _Opening() => Scaffold(body: StubeLoading(label: _says.opening)),
      _NotPrivate() => _Message(
        message: _says.notPrivate,
        onRetry: () => _start(retryGrant: true),
      ),
      _TryAgain(:final message, :final refresh, :final canRetry) => _Message(
        message: message,
        onRetry: canRetry ? () => _start(refresh: refresh) : null,
        onUseAnotherAddress: refresh == null
            ? null
            : () => _useAnotherAddress(page),
      ),
      _Connect(:final notice, :final back, :final pending) =>
        ServerConnectScreen(
          registry: services!.registry,
          welcome: page.firstLaunch
              ? (title: 'Stube Photos', line: _says.welcome)
              : null,
          openLink: widget.openInBrowser,
          signIn: (server, title, notice, useAnotherAddress) =>
              _panel(services, server, title, notice, useAnotherAddress),
          notice: notice,
          onAdded: pending == null ? null : (added) => _added(added, pending),
          onBack: back == null ? null : () => _backFromConnect(back),
          holdBack: _saving,
          initialAddress: page.initialAddress ?? _draft,
          onAddressChanged: (value) => _draft = value,
        ),
      final _SignIn page => PopScope(
        canPop: !_saving,
        child: Scaffold(
          body: _panel(
            services!,
            page.server,
            StubeTexts.of(context).signInTo(shownAddress(page.server.origin)),
            page.notice,
            () => _useAnotherAddress(page),
            declineLabel: page.pending == null
                ? null
                : _says.dontFollow(canonicalOrigin(page.server.origin)),
            onDecline: page.pending == null ? null : () => _dontFollow(page),
          ),
        ),
      ),
      _SignedIn(:final session)
          when _backupStep?.account == session.record.accountKey =>
        _backupStep!.offered
            ? _backupStepPage(session)
            : Scaffold(body: StubeLoading(label: _says.opening)),
      _SignedIn(:final session, :final notice, :final accountChoices) =>
        SignedInScreen(
          session: session,
          httpClient: widget.httpClient,
          isSessionActive: _isActiveSession,
          onAuthenticationFailure: _authenticationFailure,
          onReauthenticate: (session) => unawaited(_signInAgain(session)),
          retryDeadline: _ownerAlbumRetryDeadline,
          onRetryAfter: _rememberOwnerAlbumRetryDeadline,
          copies: _sendCopy,
          filledByBackup: _filledByBackup,
          now: widget.now ?? DateTime.now,
          onSignOut: _signOut,
          notice: notice?.call(PhotosTexts.of(context)),
          accountChoices: accountChoices(PhotosTexts.of(context)),
          busy: _saving,
          libraryContentBuilder:
              widget.libraryContentBuilder ?? _buildLibraryContent,
          countNewAlbums: widget.countNewAlbums,
          onLibraryReturned: _onLibraryReturned,
          onLibraryWillHide: _beginLibraryRefresh,
          searchOffered: (session) => _searchScopeOf(session)?.offer,
          onSearch: _openSearch,
          onBackup: _openBackup,
          backupPill: !_backupAllowed
              ? null
              : (session) => BackupPill(
                  key: ObjectKey(session),
                  read: () => _readBackupSummary(session),
                  running: () => _backupRunning(session),
                  changes: _openRunChanges,
                  onOpen: () => _openBackup(session),
                  now: widget.now ?? DateTime.now,
                ),
          backupSummary: !_backupAllowed ? null : _readBackupSummary,
          backupRunning: _backupRunning,
          backupChanges: _openRunChanges,
          waitingToBackUp: !_backupAllowed ? null : _readWaitingToBackUp,
          sharedStillAdding: _readSharedStillAdding,
          importsOffered: (session) {
            _importsOf(session);
            return _importsOffer;
          },
          onImports: _openImports,
          aboveNavigation: Column(
            mainAxisSize: MainAxisSize.min,
            children: <Widget>[
              OverdueBackupNotice(
                key: ObjectKey(session),
                // A wait for the phone itself is said on the Backup screen only.
                read: () async {
                  final overdue = await _readOverdueBackup(session);
                  return overdue != null && overdue.waitsForPhone
                      ? null
                      : overdue;
                },
                restore: () => _readRestoreAttention(session),
                onOpen: () => _openBackup(session),
              ),
              if (widget.shareImport != null)
                ImportTray(
                  composition: _shareComposition,
                  onOpen: _openShareProgress,
                ),
            ],
          ),
          recoveryOffered: _recoveryOffer,
          onRecoverImports: _recoverImports,
        ),
    };
  }
}

/// A screen with one scrolling column, as wide as a phone at most.
class _Centered extends StatelessWidget {
  const _Centered({required this.child});

  final Widget child;

  @override
  Widget build(BuildContext context) {
    final tokens = Theme.of(context).extension<StubeTokens>()!;
    return Scaffold(
      body: SafeArea(
        child: Center(
          child: SingleChildScrollView(
            padding: EdgeInsets.all(tokens.space6),
            child: ConstrainedBox(
              constraints: BoxConstraints(maxWidth: tokens.breakpointCompact),
              child: child,
            ),
          ),
        ),
      ),
    );
  }
}

/// Something the app could not do right now, and the button that does it again.
class _Message extends StatelessWidget {
  const _Message({
    required this.message,
    this.onRetry,
    this.onUseAnotherAddress,
  });

  final String message;

  /// Null when asking again would not change anything.
  final VoidCallback? onRetry;

  /// Leaves for the address screen, when that is a way out of this message.
  final VoidCallback? onUseAnotherAddress;

  @override
  Widget build(BuildContext context) {
    final tokens = Theme.of(context).extension<StubeTokens>()!;
    return _Centered(
      child: Column(
        mainAxisSize: MainAxisSize.min,
        crossAxisAlignment: CrossAxisAlignment.start,
        children: <Widget>[
          Focus(
            autofocus: true,
            child: Semantics(
              header: true,
              liveRegion: true,
              child: AddressText(
                message,
                style: Theme.of(context).textTheme.titleLarge,
              ),
            ),
          ),
          SizedBox(height: tokens.space6),
          if (onRetry != null)
            FilledButton(
              onPressed: onRetry,
              style: touchTarget(),
              child: Text(
                PhotosTexts.of(context).tryAgain,
                textAlign: TextAlign.center,
              ),
            ),
          if (onUseAnotherAddress != null) ...<Widget>[
            if (onRetry != null) SizedBox(height: tokens.space2),
            if (onRetry == null)
              FilledButton(
                onPressed: onUseAnotherAddress,
                style: touchTarget(),
                child: Text(
                  PhotosTexts.of(context).useDifferentAddress,
                  textAlign: TextAlign.center,
                ),
              )
            else
              TextButton(
                onPressed: onUseAnotherAddress,
                style: touchTarget(),
                child: Text(
                  PhotosTexts.of(context).useDifferentAddress,
                  textAlign: TextAlign.center,
                ),
              ),
          ],
        ],
      ),
    );
  }
}
