import 'dart:async';
import 'dart:io';

import 'package:flutter/foundation.dart'
    show
        TargetPlatform,
        ValueListenable,
        ValueNotifier,
        defaultTargetPlatform,
        setEquals;
import 'package:flutter/widgets.dart';
import 'package:http/http.dart' as http;
import 'package:stube_core/stube_core.dart';

import 'backup/automatic_backup.dart';
import 'backup/background_tasks.dart';
import 'backup/backup_access.dart';
import 'backup/backup_access_request.dart';
import 'backup/backup_choice.dart';
import 'backup/backup_enrollment.dart';
import 'backup/backup_ledger.dart';
import 'backup/backup_policy.dart';
import 'backup/backup_registration.dart';
import 'backup/backup_run.dart';
import 'backup/backup_run_start.dart';
import 'backup/backup_start.dart';
import 'backup/backup_status_reader.dart' show BackupLedgerStatus;
import 'backup/covered_library.dart';
import 'backup/current_household.dart';
import 'backup/device_conditions.dart';
import 'backup/first_run_launcher.dart';
import 'backup/foreground_backup.dart'
    show
        ForegroundBackup,
        backupLockFile,
        backupStagingDirectory,
        deviceLibrarySource;
import 'backup/foreground_run.dart';
import 'backup/ledger_file.dart';
import 'backup/library_scan.dart';
import 'backup/library_source.dart';
import 'backup/native_uploads.dart';
import 'backup/open_check.dart';
import 'backup/pending_continue.dart';
import 'backup/phone_albums.dart';
import 'backup/phone_albums_run.dart';
import 'backup/restore_check.dart';
import 'backup/restore_run.dart';
import 'backup/run_card.dart';
import 'backup/run_keeper.dart';
import 'backup/run_progress.dart';
import 'backup/staged_copies.dart';
import 'backup/staging_space.dart';
import 'backup/stuck_notice.dart';
import 'device_word.dart';
import 'photos_backup_onboarding.dart';
import 'photos_backup_onboarding_host.dart';
import 'photos_backup_onboarding_library.dart';
import 'photos_backup_settings_page.dart';
import 'photos_backup_setup_form.dart'
    show BackupSetupChoice, BackupSetupCountRequest;
import 'photos_backup_status.dart';
import 'texts/backup_words.dart';

/// The phone's side of a backup, which a build supplies and a test replaces. Every part defaults
/// to the real one (the phone's library through `photo_manager`, its settings and prompts, its
/// network and battery, its free space); nothing is read, asked or opened until it is used.
final class PhotosBackupDevice {
  /// The real device unless a part is given.
  const PhotosBackupDevice({
    this.source,
    this.requester,
    this.settings,
    this.location,
    this.conditions,
    this.stagingSpace,
    this.keeper,
    this.nativeUploads,
  });

  /// What keeps a run going after the app is left; the phone's by default.
  final RunKeeper? keeper;

  /// The library the run reads; the phone's own by default.
  final LibrarySource? source;

  /// The system's permission prompts; `photo_manager`'s by default.
  final BackupAccessRequester? requester;

  /// The app's page in the phone's settings; `photo_manager`'s by default.
  final AppSettingsOpener? settings;

  /// Whether the media-location permission is held (Android only; always true elsewhere).
  final MediaLocationReader? location;

  /// The network and battery the policy is judged against; the platform's by default.
  final Future<DeviceConditions> Function()? conditions;

  /// The free space of the volume the staging folder is on.
  final StagingSpaceBridge? stagingSpace;

  /// The system's background uploads; the platform's own on an iPhone and none elsewhere.
  final NativeUploads? nativeUploads;
}

/// The library cannot be read, so "Back up now" starts nothing: the person turned the access off
/// or never gave it.
final class PhotosBackupAccessOff implements Exception {
  /// Refused under [access], which is neither full nor limited.
  const PhotosBackupAccessOff(this.access);

  /// What the person allows now.
  final LibraryAccess access;

  @override
  String toString() => 'PhotosBackupAccessOff(${access.name})';
}

/// What [PhotosBackup.backUpNow] did.
enum PhotosBackUpNow {
  /// A run was started.
  started,

  /// A run was already going or being prepared: nothing was started beside it.
  alreadyRunning,
}

/// One signed-in account's backup on this phone, composed for production (mobile-apps 17.1 and
/// 17.2): the onboarding ports and the run's lifecycle over the real registrar, run start and
/// launcher, with the phone's adapters.
///
/// **Foreground only.** A run goes while the app is open: [stop] ends it (the app calls it when
/// it goes to the background), nothing resumes by itself, and the person starts it again with
/// [backUpNow]. The ledger decides what is left, so an item that was sent is not sent twice.
///
/// **Stopping covers what has not started yet.** [stop] also cancels a press that is still
/// waiting (for the previous run to end, for the library access) and keeps the setup flow's launch
/// from starting: a registration or Continue that finishes after [stop] leaves its setup saved and
/// its first run refused as [FirstRunRefusal.cancelled]; the flow's own retry, or [backUpNow], is
/// then the person's deliberate start. Nothing starts because the app came back.
///
/// **One run at a time.** [backUpNow] while a run is being prepared or goes does nothing; after
/// [stop] it waits for the stopped run to end before it starts another, so two runs never send
/// at once. The run lock of the account's folder backs this up across processes.
///
/// **A start waits for the server.** While the server gives no answer, [backUpNow] tries again for
/// as long as a run would wait, prepared anew each time and with nothing held in between, and
/// [startWait] says so. [stop] ends that wait like any other start.
///
/// **One account, one session.** It is for [session]'s account; [close] (or the session ceasing
/// to be current) stops the run, waits for its ledger to be closed and refuses everything after.
///
/// Building it calls nothing: no prompt, no read of the library, no network, nothing on disk.
base class PhotosBackup {
  /// A backup of [session]'s account. [isCurrent] says whether [session] is still the active
  /// one; [httpClient] carries the Files and upload calls.
  PhotosBackup({
    required this.session,
    required this.directories,
    required http.Client httpClient,
    required bool Function() isCurrent,
    required Future<void> Function(AccountSession session)
    onAuthenticationFailure,
    PhotosBackupDevice device = const PhotosBackupDevice(),
    OpenBackupLedger openLedger = openExistingBackupLedger,
    Future<String?> Function()? currentHousehold,
    DateTime Function()? clock,
    Future<void> Function(Duration)? sleep,
    this._tasks,
    this._offerAutomatic = false,
    this._words,
  }) : scope = backupScopeFor(session.record.server, session.record.accountId),
       _httpClient = httpClient,
       _onAuthenticationFailure = onAuthenticationFailure,
       _isCurrent = isCurrent,
       _openLedger = openLedger,
       _stagingSpace =
           device.stagingSpace ?? const MethodChannelStagingSpaceBridge(),
       _clock = clock ?? DateTime.now,
       _sleep = sleep ?? Future<void>.delayed,
       _conditions = device.conditions ?? deviceConditionsFrom(),
       _keeper = device.keeper ?? MethodChannelRunKeeper() {
    final native = _nativeUploads =
        device.nativeUploads ?? platformNativeUploads();
    final source = _source = device.source ?? deviceLibrarySource();
    _library = PhotosBackupOnboardingLibrary(
      access: BackupAccessFlow(
        source: source,
        location: device.location ?? const MediaStoreLocationReader(),
        requester:
            device.requester ?? const PhotoManagerBackupAccessRequester(),
      ),
      source: source,
      settings: device.settings ?? const PhotoManagerAppSettingsOpener(),
      currentScope: () => _closed || !isCurrent() ? null : scope,
    );
    Future<String?> Function() householdOver(http.Client transport) =>
        _namingSilence(
          currentHousehold ??
              currentHouseholdReader(
                session: session,
                httpClient: transport,
                isCurrent: () => !_closed && isCurrent(),
                onAuthenticationFailure: onAuthenticationFailure,
              ),
        );
    host = PhotosBackupOnboardingHost(
      session: session,
      directories: directories,
      library: _library,
      source: source,
      conditions: _conditions,
      isCurrent: () => !_closed && isCurrent(),
      sessionEnded: _ended.future,
      onAuthenticationFailure: onAuthenticationFailure,
      httpClient: httpClient,
      uploadClient: httpClient,
      currentHousehold: householdOver(httpClient),
      householdOver: householdOver,
      observer: _relay,
      offerContinue: true,
      admitFirstRun: _admitSetupLaunch,
      openLedger: openLedger,
      stagingSpace: _stagingSpace,
      nativeUploads: native,
      clock: clock,
      sleep: sleep,
    );
    _keeper.onLost = _lost;
    var last = launcher.state.phase;
    _runs = launcher.states.listen((state) {
      // Only a new run: one that is stopping still reports its progress.
      if (state.phase == FirstRunPhase.running && last != state.phase) {
        _endedByChoice = false;
        _endedByTurnOff = false;
      }
      last = state.phase;
      if (state.phase == FirstRunPhase.ended) _runEnded.add(null);
      _keep();
    });
    _startWait.addListener(_keep);
  }

  /// The signed-in account.
  final AccountSession session;

  /// The app's account folders.
  final AccountDirectories directories;

  /// The account and server this backup is for.
  final AccountScope scope;

  /// The onboarding and run, composed.
  late final PhotosBackupOnboardingHost host;

  late final PhotosBackupOnboardingLibrary _library;
  late final LibrarySource _source;
  late final NativeUploads? _nativeUploads;
  final BackgroundTasks? _tasks;
  final bool _offerAutomatic;

  // The choice is offered only where the system can be asked to run the backup: with no schedule
  // it would save a choice and change nothing.
  bool get _offered => _offerAutomatic && _tasks != null;
  AutomaticBackupControl? _automatic;
  final RunKeeper _keeper;
  StreamSubscription<FirstRunState>? _runs;
  final _runEnded = StreamController<void>.broadcast();
  final _openRunning = ValueNotifier<bool>(false);

  /// Whether the run that opening started goes. It reports to what [attach] was given.
  ValueListenable<bool> get openRunning => _openRunning;

  /// One event for each backup run that ended, whoever started it.
  Stream<void> get runEnds => _runEnded.stream;
  var _holding = false;
  var _kept = false;
  late final _card = RunCard(
    _keeper,
    words: _words ?? () => const EnglishBackupWords(),
  );

  /// The words of the language now, for the phone's card of a run; English unless given.
  final BackupWords Function()? _words;

  /// Whether the run that goes is held by the phone, so leaving the app need not end it.
  bool get keptAlive => _kept;

  /// Whether the phone refused the last hold or took it back, so that leaving the app ends a run.
  ValueListenable<bool> get endsWhenLeft => _endsWhenLeft;
  // An iPhone keeps a run going only once the system has agreed to (iOS 26 and later); until
  // then, and on an older iPhone, leaving the app ends it.
  final _endsWhenLeft = ValueNotifier<bool>(
    defaultTargetPlatform == TargetPlatform.iOS,
  );

  // A run is held, and a start from its first wait on. Between that wait and the run nothing is
  // let go: a phone gives no new hold to an app that was left.
  void _keep() {
    final waits = _startWait.value;
    if (launcher.running || waits != null && !waits.ended) {
      _hold();
      if (_kept && waits != null && !waits.ended) _card.waitFor(waits.hold);
    } else if (_starting == null) {
      _letGo();
    }
  }

  // Claimed at once, so that leaving the app in this moment does not end the run; taken back
  // when the phone says no.
  void _hold() {
    if (_holding) return;
    _holding = _kept = true;
    _card.clear();
    unawaited(
      _keeper.hold().then((held) {
        // The person may have left while the phone was asked.
        if (held) {
          _endsWhenLeft.value = false;
        } else if (_holding) {
          _lost();
        }
      }),
    );
  }

  void _letGo() {
    if (!_holding) return;
    _holding = _kept = false;
    _card.clear();
    unawaited(_keeper.release());
  }

  // Without the hold a run that is out of sight would be cut off unsaid, so it ends here.
  void _lost() {
    _kept = false;
    _card.clear();
    _endsWhenLeft.value = true;
    final AppLifecycleState? state;
    try {
      state = WidgetsBinding.instance.lifecycleState;
    } on Object {
      return; // No app runs around the run, so none was left.
    }
    if (state != null &&
        state != AppLifecycleState.resumed &&
        state != AppLifecycleState.inactive) {
      stop();
    }
  }

  final bool Function() _isCurrent;
  final OpenBackupLedger _openLedger;
  final StagingSpaceBridge _stagingSpace;
  final http.Client _httpClient;
  final Future<void> Function(AccountSession session) _onAuthenticationFailure;
  Future<void>? _looking;
  // Set while a check of this screen holds the run's lock.
  Future<void>? _checking;
  final DateTime Function() _clock;
  final Future<void> Function(Duration) _sleep;
  final Future<DeviceConditions> Function() _conditions;
  final _startWait = ValueNotifier<PhotosBackupStartWait?>(null);
  // Completes when the start that is being prepared is called off.
  var _calledOff = Completer<void>();
  final _ended = Completer<void>();
  var _closed = false;
  Future<PhotosBackUpNow>? _starting;
  var _stopping = false;
  // The run that opening started, while it goes, and when the last one did.
  Completer<void>? _openCancel;
  Future<void>? _openOver;
  DateTime? _openedAt;

  // Counts the stops. A launch that began before a stop is refused instead of started after it.
  var _epoch = 0;
  var _startEpoch = 0;
  // The epoch in which the setup flow last registered or bound a device.
  var _setupEpoch = 0;
  PhotosBackupOnboardingPorts? _ports;
  RunObserver? _attached;

  // The last report of the run going now, for a page that attaches after it was made.
  RunProgress? _going;

  /// Whether the last run was ended because the backup settings changed, not because the app
  /// was left.
  bool get endedByChoice => _endedByChoice;
  var _endedByChoice = false;

  /// Whether backup was turned off since the last run began. A run that was going ends either
  /// by the stop or by reading that it is off; neither is something to tell the person.
  bool get endedByTurnOff => _endedByTurnOff;
  var _endedByTurnOff = false;

  /// The choice to keep backing up automatically and what the system does about it, or null while
  /// the choice is not offered (it is off by default: nothing in the app turns it on until the
  /// iPhone's whole run has been tried). Saving it, or a changed policy, counts at once.
  ///
  /// The control keeps every chunk the system holds that the ledger might still want: it does not
  /// open the ledger, and the next scheduled run drops what is no longer wanted.
  AutomaticBackupControl? get automatic => _offered ? _control : null;

  // The one control of this account, for the switch and for the backup settings.
  AutomaticBackupControl get _control {
    return _automatic ??= AutomaticBackupControl(
      switchFile: AutomaticBackupSwitch(_durable, scope),
      uploads: _nativeUploads,
      accountKey: nativeAccountKey(scope),
      policy: () async =>
          await savedBackupPolicy(_durable, scope) ?? const BackupPolicy(),
      wanted: (_) async => true,
      tasks: _tasks,
    );
  }

  /// Whether the backup of this account sends videos, which decides how its items count.
  bool includesVideos() => backupIncludesVideos(_durable, scope);

  /// How many items the system has delivered whole and this app has not confirmed yet: the last
  /// chunk of the item was accepted (`2xx`) and is still in the system's journal, so neither the
  /// offset nor the Files link was looked at. Null where there is no system uploader. Never
  /// throws: a journal that cannot be read counts nothing.
  Future<int?> sentConfirming(BackupLedger ledger, String deviceId) async {
    final uploads = _nativeUploads;
    if (uploads == null) return null;
    try {
      final reach = <String, int>{};
      for (final chunk in await uploads.list(nativeAccountKey(scope))) {
        final result = chunk.result;
        if (chunk.running || result is! NativeAccepted) continue;
        final end = result.offset ?? chunk.offset + chunk.length;
        if (end > (reach[chunk.itemKey] ?? 0)) reach[chunk.itemKey] = end;
      }
      if (reach.isEmpty) return 0;
      final sizes = await ledger.sizesOf(deviceId, reach.keys);
      return await ledger.sentItems(deviceId, [
        for (final MapEntry(:key, value: end) in reach.entries)
          if (sizes[key] case final size? when end >= size) key,
      ], includeVideos: includesVideos());
    } on Object {
      return 0;
    }
  }

  Directory get _durable =>
      directories.durableFor(session.record.server, session.record.accountId);

  // The choice the person confirmed with the button that sets the backup up. The setup is saved
  // by now, so the control reads the policy it will schedule under. A failure leaves the backup
  // set up and the choice as it was: the switch on the Backup screen is where to try again.
  Future<void> _keepAutomatic(BackupSetupChoice choice) async {
    final control = automatic;
    final on = choice.automatic;
    if (control == null || on == null) return;
    try {
      await control.setAutomatic(on: on);
    } on Object {
      // See above.
    }
  }

  /// The ports of the setup flow (opt-in, from the Backup screen).
  PhotosBackupOnboardingPorts get ports => _ports ??= _guarded(host.ports);

  // Refuses a setup launch (the first run after a registration, a bound Continue) when the app
  // was stopped since that registration began, once, so the flow's own retry is let through.
  // The host asks it after its last look at the library, where a stop can still land.
  void _admitSetupLaunch() {
    if (_epoch == _setupEpoch) return;
    _setupEpoch = _epoch;
    throw const FirstRunRefused(FirstRunRefusal.cancelled);
  }

  // The host's ports, except that the launch that follows a registration (or a bound Continue)
  // is refused when the app was stopped since that registration began. The refusal reaches the
  // flow as "the first backup did not start", with its retry; the retry is the person's press and
  // is let through.
  PhotosBackupOnboardingPorts _guarded(PhotosBackupOnboardingPorts inner) {
    final continuing = inner.continuing;
    return PhotosBackupOnboardingPorts(
      readAccess: inner.readAccess,
      requestAccess: inner.requestAccess,
      showSettings: inner.showSettings,
      countItems: inner.countItems,
      albums: inner.albums,
      suggestedDeviceName: inner.suggestedDeviceName,
      automaticPhone: _offered ? deviceWord() : null,
      registerDevice: (submission) async {
        _setupEpoch = _epoch;
        await inner.registerDevice(submission);
        await _keepAutomatic(submission.choice);
      },
      startFirstRun: (submission) async {
        try {
          await inner.startFirstRun(submission);
        } on Object {
          _setupEpoch = _epoch;
          rethrow;
        }
      },
      continuing: continuing == null
          ? null
          : PhotosBackupContinuePorts(
              session: continuing.session,
              find: continuing.find,
              prepareContinue: (submission) async {
                _setupEpoch = _epoch;
                await continuing.prepareContinue(submission);
                await _keepAutomatic(submission.choice);
              },
              startContinue: continuing.startContinue == null
                  ? null
                  : (submission) async {
                      try {
                        _admitSetupLaunch();
                        await continuing.startContinue!(submission);
                      } on Object {
                        _setupEpoch = _epoch;
                        rethrow;
                      }
                    },
              pending: continuing.pending == null
                  ? null
                  : PhotosBackupPendingPorts(
                      read: continuing.pending!.read,
                      currentHousehold: continuing.pending!.currentHousehold,
                      isCurrent: continuing.pending!.isCurrent,
                      automaticChoice:
                          continuing.pending!.automaticChoice ??
                          automatic?.switchFile.saved,
                    ),
            ),
    );
  }

  /// The run's lifecycle: its state, progress and how it ended.
  FirstRunLauncher get launcher => host.launcher;

  /// How many times the app was stopped. A caller that waits on something before a start compares
  /// it before and after: a different count means a stop came in between, and the start is not
  /// the person's press any more.
  int get stopCount => _epoch;

  /// Whether a run is being prepared or goes.
  bool get busy => _starting != null || launcher.running;

  /// Where the run reports to, besides [launcher]'s own state (the status screen's controller).
  /// Replaces what was attached before; null detaches.
  void attach(RunObserver? observer) {
    _attached = observer;
    final going = _going;
    if (going != null) observer?.call(going);
  }

  /// Told when a run first saved something, and again when that leaves nothing waiting.
  void Function(bool waiting)? onSaved;
  bool? _told;

  void _relay(RunProgress progress) {
    if (progress.itemsDone > 0) {
      final waiting = stillWaits(progress);
      if (waiting != _told) onSaved?.call(waiting);
      _told = waiting;
    }
    if (progress.isFinal) _told = null;
    _going = progress.isFinal ? null : progress;
    _startWait.value = null;
    if (_kept) _card.show(progress);
    _attached?.call(progress);
  }

  /// The albums of Stube that backup on this phone puts new photos into.
  Future<Set<String>> filledAlbums(Directory durable) =>
      albumsFedByBackup(durable, scope, source: _source);

  /// The albums backup fills that are shared, with who sees each.
  Future<List<SharedPhoneAlbum>> _sharedPhoneAlbums(Directory durable) async =>
      _sharedAmong(await filledAlbums(durable));

  // The shared albums that filling [chosen] and [shared] adds to those filled now.
  Future<List<SharedPhoneAlbum>> _newlySharedAlbums(
    Directory durable,
    Set<String>? chosen,
    Set<String> shared,
  ) async {
    try {
      await PhoneAlbumRecord.of(durable).choice();
    } on PhoneAlbumsUnreadable {
      // Nothing is filled while it cannot be read.
      return const [];
    }
    final before = await filledAlbums(durable);
    final after = await albumsFilledWith(
      durable,
      source: _source,
      chosen: chosen,
      shared: shared,
    );
    return _sharedAmong(after.difference(before));
  }

  Future<List<SharedPhoneAlbum>> _sharedAmong(Set<String> fed) async {
    if (fed.isEmpty) return const [];
    final albums = PhotosAlbumsClient.forSession(
      session,
      httpClient: _httpClient,
      isCurrent: _isCurrent,
      onAuthenticationFailure: _onAuthenticationFailure,
    );
    final sharing = SharingClient.forSession(
      session,
      httpClient: _httpClient,
      isCurrent: _isCurrent,
      onAuthenticationFailure: _onAuthenticationFailure,
    );
    final shared = <SharedPhoneAlbum>[];
    String? cursor;
    do {
      final page = await albums.listPage(cursor: cursor);
      for (final album in page.items) {
        if (!album.shared || !fed.contains(album.id)) continue;
        final shares = await sharing.shares(album.id);
        if (shares.isEmpty) continue;
        shared.add((
          title: album.title,
          people: shares.length,
          household: shares.any(
            (share) => share.subject.startsWith('stube:core:household:'),
          ),
        ));
      }
      cursor = page.nextCursor;
    } while (cursor != null);
    return shared;
  }

  /// The settings of this phone's backup, or null where there are none to offer. [ledger] and
  /// [deviceId] are those of the enrolled device; the caller keeps the ledger.
  PhotosBackupSettings? settings(BackupLedger ledger, String deviceId) {
    final albums = ports.albums?.call(scope);
    if (albums == null) return null;
    final durable = directories.durableFor(
      session.record.server,
      session.record.accountId,
    );
    Future<bool> wanted(String itemKey) async =>
        ForegroundBackup.stillUploading(
          ledger,
          deviceId,
          itemKey,
          // As saved now: what was just unticked is not wanted.
          (await readBackupSetup(durable, scope))?.coveredShared,
        );
    void requireCurrent() {
      if (_closed || !_isCurrent()) throw const OnboardingSessionChanged();
    }

    Future<BackupSetup> setup() async =>
        await readBackupSetup(durable, scope) ??
        (throw const BackupSetupChanged());

    // Whether a run was going; it is over when this completes.
    Future<bool> endRun() async {
      await _endOpenRun();
      final running = busy;
      if (running) {
        _endedByChoice = true;
        stop();
        await launcher.settled;
      }
      return running;
    }

    // Ends a run, writes with [write], and lets schedule and run follow what was written.
    Future<bool> changed(Future<bool> Function() write) async {
      requireCurrent();
      launcher.stopLooking();
      final running = await endRun();
      final tidied = await write();
      final applied = await _control.apply(wanted: wanted);
      // The run that was going goes on, under the new choice.
      if (running) await _resume();
      return tidied && applied.uploadsSettled;
    }

    // False when something of what was taken out could not be tidied away.
    Future<bool> chooseAlbums(
      Set<String>? albums,
      Set<String> sharedAlbums,
    ) async {
      final before = await setup();
      var tidied = true;
      if (!setEquals(before.albums, albums) ||
          !setEquals(before.sharedAlbums ?? const {}, sharedAlbums)) {
        final copies = StagedCopies(
          backupStagingDirectory(durable, deviceId),
          deviceId: deviceId,
        );
        tidied = await saveAlbumChoice(
          durable: durable,
          scope: scope,
          albums: albums,
          sharedAlbums: sharedAlbums,
          ledger: ledger,
          assetsOfAlbums: (ids) => assetsOfAlbums(_source, ids),
          assetsOfSharedAlbums: (ids) => assetsOfSharedAlbums(_source, ids),
          discard: (row) async {
            final blake3 = row.blake3;
            if (blake3 == null) return;
            await copies.discard(
              AssetKey(
                deviceId: deviceId,
                localId: row.localId,
                resource: row.resource,
              ),
              blake3,
            );
          },
        );
      }
      return tidied;
    }

    return PhotosBackupSettings(
      scheduleFailure: () => _control.scheduleFailure.value,
      showSettings: _library.showSettings,
      sharedWith: () => _sharedPhoneAlbums(durable),
      newlyShared: (chosen, shared) =>
          _newlySharedAlbums(durable, chosen, shared),
      sharedWithPhoneAlbums: () async {
        final saved = await setup();
        return _sharedAmong(
          await albumsFilledWith(
            durable,
            source: _source,
            chosen: saved.albums,
            shared: saved.sharedAlbums ?? const {},
            on: true,
          ),
        );
      },
      albums: albums.withUnread(() => ledger.unreadSharedByAlbum(deviceId)),
      read: () async {
        final saved = await setup();
        bool? phoneAlbums;
        try {
          phoneAlbums = await PhoneAlbumRecord.of(durable).choice();
        } on PhoneAlbumsUnreadable {
          // Shown as off, which is what happens; saving a choice writes it anew.
          phoneAlbums = false;
        }
        return PhotosBackupChoices(
          phoneAlbums: phoneAlbums,
          albums: saved.albums,
          sharedAlbums: saved.sharedAlbums ?? const {},
          cellular: saved.policy.cellular,
          onlyWhileCharging: saved.policy.onlyWhileCharging,
          includeVideos: saved.policy.includeVideos,
          off: saved.off,
        );
      },
      save: (choices) => changed(() async {
        final tidied = await chooseAlbums(choices.albums, choices.sharedAlbums);
        await writeBackupRules(
          durable,
          scope,
          cellular: choices.cellular,
          onlyWhileCharging: choices.onlyWhileCharging,
          includeVideos: choices.includeVideos,
        );
        // Kept only where it is not what the album choice says by itself.
        final phoneAlbums = choices.phoneAlbums;
        if (phoneAlbums != null) {
          final record = PhoneAlbumRecord.of(durable);
          bool? chosen;
          try {
            chosen = await record.choice();
          } on PhoneAlbumsUnreadable {
            chosen = null;
          }
          if (chosen != null || phoneAlbums != (choices.albums != null)) {
            await record.setEnabled(on: phoneAlbums);
          }
        }
        return tidied;
      }),
      saveAlbums: (albums, sharedAlbums) =>
          changed(() => chooseAlbums(albums, sharedAlbums)),
      saveRules:
          ({
            required cellular,
            required onlyWhileCharging,
            required includeVideos,
          }) => changed(() async {
            await writeBackupRules(
              durable,
              scope,
              cellular: cellular,
              onlyWhileCharging: onlyWhileCharging,
              includeVideos: includeVideos,
            );
            return true;
          }),
      turnOff: () async {
        requireCurrent();
        launcher.stopLooking();
        // Before "off" is saved: the run may read it and end at once.
        _endedByTurnOff = true;
        final before = await setup();
        // Kept so that turning backup on again brings back what was on.
        final automaticWasOn = before.off
            ? before.resumeAutomatic
            : await AutomaticBackupSwitch(durable, scope).isOn();
        await writeBackupOff(
          durable,
          scope,
          off: true,
          resumeAutomatic: automaticWasOn,
        );
        await endRun();
        final applied = await _control.setAutomatic(on: false, wanted: wanted);
        return applied.uploadsSettled;
      },
      turnOn: () async {
        requireCurrent();
        final before = await setup();
        await writeBackupOff(durable, scope, off: false);
        if (before.resumeAutomatic) {
          await _control.setAutomatic(on: true, wanted: wanted);
        }
      },
    );
  }

  Future<void> _resume() async {
    try {
      await backUpNow();
    } on Object {
      // The settings are saved; "Back up now" says what keeps a run from starting.
    }
  }

  /// What the set-up backup takes of the library; null when the setup cannot be read.
  Future<PhotosBackupRange?> range() async {
    try {
      final setup = await readBackupSetup(
        directories.durableFor(session.record.server, session.record.accountId),
        scope,
      );
      if (setup == null) return null;
      return PhotosBackupRange(
        selectedAlbums: setup.albums != null,
        videosLeftOut: !setup.policy.includeVideos,
      );
    } on Object {
      return null;
    }
  }

  /// Whether the person turned backup off; false when the setup cannot be read.
  Future<bool> turnedOff() async {
    try {
      final setup = await readBackupSetup(
        directories.durableFor(session.record.server, session.record.accountId),
        scope,
      );
      return setup?.off ?? false;
    } on Object {
      return false;
    }
  }

  /// What a press on "Back up now" waits for before its run can start, or waited for in vain;
  /// null when it does not.
  ValueListenable<PhotosBackupStartWait?> get startWait => _startWait;

  static const _startPatience = Duration(minutes: 10);
  static const _startPoll = Duration(seconds: 3);

  // Asks for the household; while a start waits for the answer, a silence is named before the
  // question times out, and a start that is called off does not wait for it.
  Future<String?> Function() _namingSilence(Future<String?> Function() ask) =>
      () async {
        if (_starting == null) return ask();
        final calledOff = _calledOff;
        final silence = Timer(_startPoll, () => _showWait(calledOff));
        try {
          final answer = await Future.any([
            ask(),
            calledOff.future.then<String?>(
              (_) => throw TimeoutException('the start was called off'),
            ),
          ]);
          _startWait.value = null;
          return answer;
        } finally {
          silence.cancel();
        }
      };

  Future<void> _showWait(Completer<void> calledOff) async {
    var hold = PhotosBackupHold.serverUnreachable;
    try {
      final network = (await _conditions()).network;
      if (network.link == NetworkLink.none) hold = PhotosBackupHold.offline;
    } on Object {
      // The network cannot be told: the server is what did not answer.
    }
    if (_starting == null || calledOff.isCompleted || launcher.running) return;
    if (_startWait.value?.hold == hold) return;
    _startWait.value = PhotosBackupStartWait(hold);
  }

  /// What keeps the app from the whole library now: null when it may read all of it, else
  /// the selection, or that this cannot be told. It never prompts.
  Future<PhotosBackupSelection?> selection() async {
    final BackupAccess access;
    try {
      access = await _library.readAccess(scope);
    } on Object {
      return const PhotosBackupSelection.unknown();
    }
    return switch (access.media) {
      LibraryAccess.full => null,
      LibraryAccess.limited => PhotosBackupSelection(await _countSelected()),
      _ => const PhotosBackupSelection.unknown(),
    };
  }

  int? _selected;

  // The items of the selection that this backup covers. Counted only once a backup is set up,
  // and never beside a run, which reads the library itself.
  Future<int?> _countSelected() async {
    if (busy) return _selected;
    try {
      final setup = await readBackupSetup(
        directories.durableFor(session.record.server, session.record.accountId),
        scope,
      );
      if (setup == null || setup.off) return _selected = null;
      final count = await _library.countItems(
        BackupSetupCountRequest(
          scope: scope,
          since: setup.since,
          includeVideos: setup.policy.includeVideos,
          albums: setup.albums,
          sharedAlbums: setup.coveredShared,
        ),
      );
      return _selected = count > 0 ? count : null;
    } on Object {
      return _selected = null;
    }
  }

  /// What the notice for a stuck backup goes by now; null while a run goes.
  Future<StuckReading?> stuckReading() async {
    if (_closed || busy) return null;
    return readStuck(
      durable: directories.durableFor(
        session.record.server,
        session.record.accountId,
      ),
      scope: scope,
      openLedger: _openLedger,
      source: _source,
      cancelled: () => _closed || busy,
    );
  }

  /// How many items in this backup's range [ledger] does not hold as they are now, or null
  /// when that cannot be counted: no setup, no access, or a run that is reading the library
  /// itself. A run that starts, or [cancelled] answering true, ends the count. It never prompts.
  ///
  /// The count reads the whole library, so with full access it also settles what waits and was
  /// deleted from the phone, as a run does.
  Future<int?> notRecorded(
    BackupLedger ledger,
    String deviceId, {
    bool Function()? cancelled,
    void Function()? onSharedUnlisted,
  }) async {
    if (_closed || busy) return null;
    try {
      final setup = await readBackupSetup(
        directories.durableFor(session.record.server, session.record.accountId),
        scope,
      );
      if (setup == null || setup.off) return null;
      final access = await _source.access();
      if (access != LibraryAccess.full && access != LibraryAccess.limited) {
        return null;
      }
      final listed = <(String, String)>{};
      bool over() => _closed || busy || (cancelled?.call() ?? false);
      var sharedUnlisted = false;
      final count = await countNotRecorded(
        coveredLibrary(
          _source,
          since: setup.since,
          albums: setup.albums,
          sharedAlbums: setup.coveredShared,
          onSharedUnlisted: () {
            sharedUnlisted = true;
            onSharedUnlisted?.call();
          },
        ),
        ledger,
        deviceId,
        includeVideos: setup.policy.includeVideos,
        cancelled: over,
        onListed: (asset) {
          for (final resource in asset.resources) {
            listed.add((asset.localId, resource));
          }
        },
      );
      if (count != null &&
          access == LibraryAccess.full &&
          // Access taken away meanwhile lists nothing.
          await _source.access() == LibraryAccess.full &&
          // An unfinished Continue ends only when every item is settled by its run.
          (setup.continueFolder == null ||
              setup.state == BackupSetupState.complete) &&
          !over()) {
        await ledger.dropUnlisted(
          deviceId,
          gone: (row) =>
              listingWouldHave(
                row,
                includeVideos: setup.policy.includeVideos,
                since: setup.since,
                sharedUnlisted: sharedUnlisted,
              ) &&
              !listed.contains((row.localId, row.resource)),
        );
      }
      // Without its shared albums the library was not counted whole.
      return sharedUnlisted ? null : count;
    } on Object {
      return null;
    }
  }

  /// Where the check of [deviceId] after a restore of the server stands, from what is kept.
  RestoreCheck restoreCheck(BackupLedger ledger, String deviceId) =>
      RestoreCheck.of(_durable, ledger: ledger, deviceId: deviceId);

  /// Checks what a restored server still has, as a run of the backup does. The server is asked
  /// about restores first; only a pending check takes the run's lock, and while a run holds it
  /// nothing is checked here: the run checks by itself. A call while one goes waits for that
  /// one. It never throws and never prompts. [noted] is told when the files are about to be
  /// asked about.
  Future<void> checkRestore(
    BackupLedger ledger,
    String deviceId, {
    void Function(RestoreStatus status)? noted,
  }) => _looking ??= _checkRestore(
    ledger,
    deviceId,
    noted,
  ).whenComplete(() => _looking = null);

  Future<void> _checkRestore(
    BackupLedger ledger,
    String deviceId,
    void Function(RestoreStatus status)? noted,
  ) async {
    bool current() => !_closed && _isCurrent();
    if (!current() || busy) return;
    try {
      final setup = await readBackupSetup(_durable, scope);
      if (setup == null) return;
      final check = restoreCheck(ledger, deviceId);
      await noteRestores(
        check,
        serverRestores(
          session: session,
          httpClient: _httpClient,
          isCurrent: current,
          onAuthenticationFailure: _onAuthenticationFailure,
        ),
      );
      final status = await check.status();
      if (!status.pending || busy) return;
      final lock = await BackupRun.tryStart(backupLockFile(_durable));
      if (lock == null) return;
      final done = Completer<void>();
      _checking = done.future;
      try {
        noted?.call(status);
        await checkRestoreOf(
          session: session,
          httpClient: _httpClient,
          isCurrent: current,
          onAuthenticationFailure: _onAuthenticationFailure,
          files: FilesBackupClient.forSession(
            session,
            httpClient: _httpClient,
            isCurrent: current,
            onAuthenticationFailure: _onAuthenticationFailure,
          ),
          ledger: ledger,
          deviceId: deviceId,
          durable: _durable,
          phone: () => readPhoneContents(
            _source,
            includeVideos: setup.policy.includeVideos,
            since: setup.since,
            albums: setup.albums,
            sharedAlbums: setup.coveredShared,
          ),
        );
      } finally {
        await lock.finish();
        _checking = null;
        done.complete();
      }
    } on Object {
      // Stays pending; the next run or the next look checks again.
    }
  }

  /// The names of the shared albums [ids], null for one the phone no longer names.
  Future<List<String?>> sharedAlbumNames(Set<String> ids) async {
    var albums = const <LibraryAlbum>[];
    try {
      albums = await _library.listSharedAlbums(scope) ?? const [];
    } on Object {
      // Said without a name.
    }
    return [
      for (final id in ids) albums.where((a) => a.id == id).firstOrNull?.name,
    ];
  }

  ({Object key, DateTime at, int count})? _counted;

  /// [notRecorded] for a place that asks every few seconds: the library is read again only
  /// once it, the choice of what to back up or [record] changed, and after
  /// [OpenCheck.trustedFor]. Null also when a shared album could not be listed and nothing
  /// else waits, as that album may hold something.
  Future<int?> unrecorded(
    BackupLedger ledger,
    String deviceId, {
    required Object record,
  }) async {
    Object? key;
    try {
      final setup = await readBackupSetup(
        directories.durableFor(session.record.server, session.record.accountId),
        scope,
      );
      if (setup == null) return null;
      final stamp = await _libraryStamp(setup);
      if (stamp != null) key = (stamp, record);
    } on Object {
      return null;
    }
    final now = _clock();
    final counted = _counted;
    if (counted != null &&
        counted.key == key &&
        now.difference(counted.at) < OpenCheck.trustedFor) {
      return counted.count;
    }
    var partial = false;
    final count = await notRecorded(
      ledger,
      deviceId,
      onSharedUnlisted: () => partial = true,
    );
    if (count == null || (partial && count == 0)) return null;
    _counted = key == null ? null : (key: key, at: now, count: count);
    return count;
  }

  // The library as [setup] backs it up, or null where the phone cannot say cheaply.
  Future<String?> _libraryStamp(BackupSetup setup) async {
    final source = _source;
    if (source is! ChangeStampSource) return null;
    final library = await source.changeStamp({
      ...?setup.albums,
      ...?setup.coveredShared,
    });
    return library == null ? null : OpenCheck.stampOf(setup, library);
  }

  /// Where this phone's backup starts; unknown when its setup cannot be read.
  Future<BackupStart> startDay() async {
    try {
      final setup = await readBackupSetup(
        directories.durableFor(session.record.server, session.record.accountId),
        scope,
      );
      if (setup == null) return const BackupStartUnknown();
      return switch (setup.since) {
        final day? => BackupStartsOn(day),
        null => const BackupStartsAllTime(),
      };
    } on Object {
      return const BackupStartUnknown();
    }
  }

  /// The saved, pending Continue of this account, if any: what "Finish setup" resumes.
  Future<PendingContinueRead> pendingContinue() => readPendingContinue(
    directories.durableFor(session.record.server, session.record.accountId),
    scope,
  );

  /// Starts a run of the device this phone enrolled, with what the library allows now.
  ///
  /// Reads the access (never prompts) and refuses with [PhotosBackupAccessOff] when nothing can
  /// be read. Everything else is the launcher's: a setup that is missing, unfinished or
  /// unreadable, a household that changed, an ended session, a run already going. It returns
  /// once the run started, not when it ends.
  Future<PhotosBackUpNow> backUpNow() {
    if (_closed) {
      return Future.error(const FirstRunRefused(FirstRunRefusal.closed));
    }
    final going = _starting;
    if (going != null) {
      // A press that a stop has cancelled is on its way out: this one starts after it.
      // It is the person's press as of now: a stop that comes while it waits cancels it too.
      if (_startEpoch != _epoch) {
        final pressed = _epoch;
        return going.then<void>((_) {}, onError: (Object _) {}).then((_) {
          if (_epoch != pressed) {
            throw const FirstRunRefused(FirstRunRefusal.cancelled);
          }
          return backUpNow();
        });
      }
      return going.then((_) => PhotosBackUpNow.alreadyRunning);
    }
    // A run that was told to stop is on its way out: a new press waits for its end and starts
    // the next run then, instead of being told that one goes.
    if (launcher.running && !_stopping) {
      return Future.value(PhotosBackUpNow.alreadyRunning);
    }
    _startEpoch = _epoch;
    _calledOff = Completer<void>();
    _startWait.value = null;
    final start = _start();
    _starting = start;
    unawaited(start.then<void>((_) => _startOver(), onError: _startOver));
    return start;
  }

  void _startOver([Object? error]) {
    _starting = null;
    final waited = _startWait.value;
    if (_closed) return;
    _startWait.value = waited != null && _isUnreachable(error)
        ? PhotosBackupStartWait(waited.hold, ended: true)
        : null;
    _keep();
  }

  static bool _isUnreachable(Object? error) =>
      error is BackupRunRefused &&
      error.refusal == BackupRunRefusal.serverUnreachable;

  Future<PhotosBackUpNow> _start() async {
    final epoch = _epoch;
    final calledOff = _calledOff;
    void refuseIfStopped() {
      if (_epoch != epoch) {
        throw const FirstRunRefused(FirstRunRefusal.cancelled);
      }
    }

    DateTime? silentSince;
    while (true) {
      final asked = _clock();
      try {
        return await _prepareAndLaunch(refuseIfStopped);
      } on BackupRunRefused catch (refused) {
        if (!_isUnreachable(refused)) rethrow;
        refuseIfStopped();
        silentSince ??= asked;
        await _showWait(calledOff);
        if (_clock().difference(silentSince) >= _startPatience) rethrow;
      }
      await Future.any([_sleep(_startPoll), calledOff.future]);
      refuseIfStopped();
    }
  }

  Future<PhotosBackUpNow> _prepareAndLaunch(
    void Function() refuseIfStopped,
  ) async {
    await launcher.settled;
    // The person's press goes first.
    await _endOpenRun();
    if (_closed || !_isCurrent()) {
      throw const FirstRunRefused(FirstRunRefusal.sessionEnded);
    }
    // A check the Backup screen makes holds the run's lock until it is done.
    if (_checking case final checking?) {
      await Future.any([checking, _calledOff.future]);
    }
    final access = await _library.readAccess(scope);
    // A Continue that no run has finished yet runs as confirmed, from its saved record.
    final pending = await pendingContinue();
    if (access.media == LibraryAccess.full ||
        access.media == LibraryAccess.limited) {
      await _takeOver();
    }
    // Nothing awaits between here and the launch, so one check covers a stop during either wait.
    refuseIfStopped();
    if (access.media != LibraryAccess.full &&
        access.media != LibraryAccess.limited) {
      throw PhotosBackupAccessOff(access.media);
    }
    if (pending case PendingContinueFound(:final setup)) {
      if (setup.confirmedAccess case final confirmed?) {
        await host.resumeContinue(
          BackupContinueSubmission(
            scope: scope,
            folder: setup.continueFolder!,
            choice: BackupSetupChoice(
              deviceName: setup.deviceName,
              policy: setup.policy,
              since: setup.since,
              albums: setup.albums,
            ),
            access: confirmed,
          ),
          household: setup.household,
        );
        return PhotosBackUpNow.started;
      }
    }
    // The run reads its policy and start day from the saved setup; only the account and the
    // access are taken from here.
    await launcher.launch(
      BackupOnboardingSubmission(
        scope: scope,
        choice: BackupSetupChoice(
          deviceName: '',
          policy: const BackupPolicy(),
          since: null,
        ),
        access: access,
      ),
    );
    return PhotosBackUpNow.started;
  }

  // How long a press waits for an automatic run to reach its next file and let the lock go.
  static const _takeOverPoll = Duration(milliseconds: 200);
  static const _takeOverPolls = 150;

  /// Asks an automatic run that is going to stop, and waits until it has let the account's backup
  /// lock go, so that the press is not told another backup is running. A platform that cannot be
  /// asked changes nothing.
  Future<void> _takeOver() async {
    final tasks = _tasks;
    if (tasks == null) return;
    try {
      if (!await tasks.yieldRuns()) return;
    } on Object {
      return;
    }
    final lock = backupLockFile(
      directories.durableFor(session.record.server, session.record.accountId),
    );
    final calledOff = _calledOff;
    for (var i = 0; i < _takeOverPolls; i++) {
      if (_closed || calledOff.isCompleted) return;
      final free = await BackupRun.tryStart(lock);
      if (free != null) return free.finish();
      await Future.any([Future<void>.delayed(_takeOverPoll), calledOff.future]);
    }
  }

  /// The name the account's server gives itself.
  String get serverName => session.server.info.name.trim();

  /// What the phone's network and power are now.
  Future<DeviceConditions> conditions() => _conditions();

  /// What opening the app backs up: with automatic backup on, the run the schedule would make,
  /// under all its rules, sent by the open app so that leaving ends it and the schedule takes up
  /// the rest. Nothing starts beside a run that goes, nor within [_openEvery] of the last one.
  /// With nothing new and nothing waiting it does not read the library. Never fails: what keeps
  /// it from running is on the Backup screen.
  Future<void> backUpOnOpen() async {
    if (!_mayBackUpOnOpen) return;
    final cancel = Completer<void>();
    final over = Completer<void>();
    _openCancel = cancel;
    _openOver = over.future;
    void endIfTurnedOff() {
      if (_control.on.value == false) _complete(cancel);
    }

    _control.on.addListener(endIfTurnedOff);
    try {
      await _runOnOpen(cancel.future);
    } on Object {
      // See above.
    } finally {
      _control.on.removeListener(endIfTurnedOff);
      _openCancel = null;
      over.complete();
    }
  }

  static const _openEvery = Duration(minutes: 1);

  bool get _mayBackUpOnOpen {
    if (_closed || !_isCurrent() || !_offered || busy) return false;
    if (_openCancel != null) return false;
    final last = _openedAt;
    return last == null || _clock().difference(last) >= _openEvery;
  }

  Future<void> _runOnOpen(Future<void> cancel) async {
    if (!await AutomaticBackupSwitch(_durable, scope).isOn()) return;
    // Asks nothing: a run that opening started must not bring up the system's question.
    final access = (await _library.readAccess(scope)).media;
    if (access != LibraryAccess.full && access != LibraryAccess.limited) return;
    final setup = await readBackupSetup(_durable, scope);
    if (setup == null) return;
    final started = _openedAt = _clock();
    final stamp = await _libraryStamp(setup);
    final check = OpenCheck(_durable);
    if (stamp != null &&
        await check.covers(stamp, started) &&
        await _nothingWaits()) {
      return;
    }
    final run = BackupRunStart(
      session: session,
      directories: directories,
      source: _source,
      conditions: _conditions,
      isCurrent: () => !_closed && _isCurrent(),
      sessionEnded: _ended.future,
      onAuthenticationFailure: _onAuthenticationFailure,
      httpClient: _httpClient,
      uploadClient: _httpClient,
      currentHousehold: host.currentHousehold,
      householdOver: host.householdOver,
      openLedger: _openLedger,
      stagingSpace: _stagingSpace,
      nativeUploads: _nativeUploads,
      handOver: false,
      clock: _clock,
      sleep: _sleep,
    );
    final ForegroundRunResult result;
    _openRunning.value = true;
    try {
      result = await run.run(
        origin: RunOrigin.scheduled,
        observer: _relay,
        cancel: cancel,
      );
    } finally {
      _openRunning.value = false;
      _runEnded.add(null);
    }
    if (stamp != null &&
        result is RunEnded &&
        result.stopReason == null &&
        await _nothingWaits()) {
      await check.remember(stamp, started);
    }
  }

  // Whether the ledger holds nothing that a run still has to send or add to Files.
  Future<bool> _nothingWaits() async {
    final found = await resolveBackupEnrollment(
      durable: _durable,
      scope: scope,
      openLedger: _openLedger,
    );
    if (found is! BackupEnrolled) return false;
    try {
      final status = await found.ledger.readStatus(
        found.deviceId,
        listLimit: 0,
        includeVideos: includesVideos(),
      );
      return status.queued == 0;
    } finally {
      await found.ledger.close();
    }
  }

  // Ends the run that opening started, and waits until it has let the backup lock go.
  Future<void> _endOpenRun() async {
    final cancel = _openCancel;
    if (cancel == null) return;
    _complete(cancel);
    await _openOver;
  }

  static void _complete(Completer<void> completer) {
    if (!completer.isCompleted) completer.complete();
  }

  /// Ends a run that goes (or a launch that is being prepared). It resumes nothing by itself.
  void stop() {
    if (_openCancel case final open?) _complete(open);
    _epoch++;
    if (!_calledOff.isCompleted) _calledOff.complete();
    if (launcher.running) {
      _stopping = true;
      unawaited(launcher.settled.whenComplete(() => _stopping = false));
    }
    launcher.cancel();
  }

  /// Stops the run, waits for its ledger to be closed and refuses what comes after. Safe to call
  /// again.
  Future<void> close() {
    if (!_closed) {
      _closed = true;
      if (!_ended.isCompleted) _ended.complete();
      if (!_calledOff.isCompleted) _calledOff.complete();
      unawaited(_runs?.cancel());
      _letGo();
      _keeper.onLost = null;
    }
    if (_openCancel == null) return host.close();
    return _endOpenRun().then((_) => host.close());
  }
}
