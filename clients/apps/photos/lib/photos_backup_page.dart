import 'dart:async';

import 'package:flutter/foundation.dart'
    show TargetPlatform, defaultTargetPlatform, ValueListenable;
import 'package:material_ui/material_ui.dart';
import 'package:stube_core/stube_core.dart' show PhotosPhoneBackup;
import 'package:stube_ui/stube_ui.dart';

import 'backup/backup_enrollment.dart';
import 'backup/backup_ledger.dart';
import 'backup/backup_policy.dart';
import 'backup/backup_registration.dart';
import 'backup/backup_run_start.dart';
import 'backup/backup_start.dart';
import 'backup/first_run_launcher.dart';
import 'backup/foreground_run.dart';
import 'backup/item_picture.dart';
import 'backup/pending_continue.dart';
import 'backup/restore_check.dart';
import 'backup/screen_awake.dart';
import 'device_word.dart';
import 'phone_reports.dart';
import 'photos_backup_automatic_tile.dart';
import 'photos_backup_composition.dart';
import 'photos_backup_onboarding.dart';
import 'photos_backup_rules.dart';
import 'photos_backup_settings_page.dart';
import 'photos_backup_status.dart';
import 'photos_backup_status_controller.dart';
import 'photos_backup_status_screen.dart';
import 'texts/backup_words.dart';
import 'texts/photos_texts.dart';

/// The Backup screen of one account on this phone, with its lifecycle (mobile-apps 18.1c).
///
/// It asks [resolve] which device this installation has enrolled, and shows the Backup status of
/// that device from its ledger, or says plainly that backup is not set up (no enrollment) or that
/// it cannot tell. It never enrols or scans, and a missing or unclear enrollment is never shown
/// as success.
///
/// With a [backup] it is also where backup starts, only because the person asks: an opt-in
/// "Set up backup" (the permission and consent flow of `PhotosBackupOnboarding`, or "Finish
/// setup" for a setup that was saved and not finished) and, once set up, "Back up now". It says
/// before either what leaving the app does to a run on this phone; leaving this page never ends
/// one. One run goes at a time, whichever page
/// asked.
///
/// It owns what [resolve] hands it: leaving the page closes the ledger, and an answer that
/// arrives after the page left (or after it was replaced) is closed unread. A different account
/// is a different page: give it a different key, and nothing of the old one reaches it.
class PhotosBackupPage extends StatefulWidget {
  /// Creates the page. [now] is the clock the waits and the last run are measured against.
  const PhotosBackupPage({
    required this.resolve,
    this.backup,
    this.readReports,
    this.now = DateTime.now,
    this.overdueNotice,
    this.onSignIn,
    super.key,
    this.screen = const MethodChannelScreenAwake(),
  });

  /// Finds this installation's enrollment for the account; see [resolveBackupEnrollment].
  final Future<BackupEnrollment> Function() resolve;

  /// The account's backup, which the page sets up and starts; none shows the state only. The
  /// caller owns it: the page never closes it.
  final PhotosBackup? backup;

  /// Account-bound reports are available even before this phone is enrolled.
  final Future<List<PhotosPhoneBackup>> Function()? readReports;

  /// Keeps the screen on for a run on Android.
  final ScreenAwake screen;

  /// The current time.
  final DateTime Function() now;

  /// Signs the same account in again. It completes false when that did not happen; on true the
  /// caller rebuilds the page with the new sign-in's [backup], which then backs up. Null offers
  /// no sign-in.
  final Future<bool> Function()? onSignIn;

  /// What says that automatic backup is overdue, shown above "Back up now"; null for nothing.
  final Widget? overdueNotice;

  @override
  State<PhotosBackupPage> createState() => _PhotosBackupPageState();
}

class _PhotosBackupPageState extends State<PhotosBackupPage>
    with WidgetsBindingObserver {
  BackupEnrollment? _found;
  BackupStart _start = const BackupStartUnknown();
  PhotosBackupSelection? _selection;
  int? _notRecorded;
  var _counting = false;
  var _countRead = 0;
  String? _deviceId;
  RestoreStatus? _restore;
  List<String?> _heldUp = const [];
  var _checkingRestore = false;
  // Completes when the check no longer reads the ledger.
  Future<void>? _restoreCheck;
  var _keptOn = false;
  // What a running backup goes over, read again as it goes on.
  DeviceConditions? _conditions;
  var _readingConditions = false;
  PhotosBackupRange? _range;
  String? _folder;
  PhotosBackupStatusController? _controller;

  /// The language of what the controller words.
  BackupWords _words = const EnglishBackupWords();

  @override
  void didChangeDependencies() {
    super.didChangeDependencies();
    final words = PhotosTexts.of(context).backupWords;
    if (words == _words) return;
    _words = words;
    unawaited(_controller?.refresh());
  }

  BackupLedger? _ledger;
  var _generation = 0;
  StreamSubscription<FirstRunState>? _runStates;
  // The saved setup of a Continue that no run has finished, if there is one.
  BackupSetup? _pending;
  var _setupRead = 0;
  var _starting = false;
  _Notice? _notice;
  PhotosBackupSettings? _settings;
  var _off = false;

  // How often the settings were left: what they changed is read again here.
  var _settingsVisits = 0;
  Route<void>? _setupRoute;
  NavigatorState? _setupNavigator;

  // Says why a run ended early, where the person did not press for it on this page.
  void _noteEnd(FirstRunState? state) {
    // The backup settings end a run with the same stop as leaving the app.
    if (widget.backup?.endedByTurnOff ?? false) return;
    final forChoice = widget.backup?.endedByChoice ?? false;
    if (_endedByNewChoice(state) || (forChoice && _endedByLeaving(state))) {
      _notice ??= _choiceNotice;
    } else if (_endedByLeaving(state)) {
      _notice ??= _leftNotice;
    }
  }

  // Whether the person is signing in again from here.
  var _signingIn = false;
  // Whether the next backup the page is given is the one to start after that sign-in.
  var _runWhenRebound = false;
  // Whether the run going was started by signing in, not by a press for a backup: that another
  // one goes already is then nothing to tell.
  var _runAfterSignIn = false;

  @override
  void initState() {
    super.initState();
    _listen(widget.backup);
    WidgetsBinding.instance.addObserver(this);
    unawaited(_look());
  }

  // A new sign-in of the same account brings a new backup; the page stays where it is.
  @override
  void didUpdateWidget(PhotosBackupPage old) {
    super.didUpdateWidget(old);
    if (identical(old.backup, widget.backup)) return;
    _unlisten(old.backup);
    _listen(widget.backup);
    // Nothing pressed from here on may reach the old one.
    _settings = null;
    _starting = false;
    _signingIn = false;
    _notice = null;
    final run = _runWhenRebound;
    _runWhenRebound = false;
    unawaited(
      _look().then((_) {
        if (run && mounted) unawaited(_backUpNow(afterSignIn: true));
      }),
    );
  }

  void _listen(PhotosBackup? backup) {
    _runStates = backup?.launcher.states.listen(_runChanged);
    backup?.startWait.addListener(_startWaitChanged);
    backup?.endsWhenLeft.addListener(_leavingChanged);
    backup?.openRunning.addListener(_openRunChanged);
    if (backup?.automatic case final automatic?) {
      automatic.on.addListener(_leavingChanged);
      automatic.scheduleFailure.addListener(_leavingChanged);
      unawaited(automatic.read());
    }
    _noteEnd(backup?.launcher.state);
  }

  void _unlisten(PhotosBackup? backup) {
    unawaited(_runStates?.cancel());
    backup?.startWait.removeListener(_startWaitChanged);
    backup?.endsWhenLeft.removeListener(_leavingChanged);
    backup?.openRunning.removeListener(_openRunChanged);
    if (backup?.automatic case final automatic?) {
      automatic.on.removeListener(_leavingChanged);
      automatic.scheduleFailure.removeListener(_leavingChanged);
    }
    backup?.attach(null);
  }

  Future<void> _signIn() async {
    final signIn = widget.onSignIn;
    if (signIn == null || _signingIn) return;
    setState(() => _signingIn = true);
    _runWhenRebound = true;
    final backup = widget.backup;
    var signedIn = false;
    try {
      signedIn = await signIn();
    } on Object catch (error, stack) {
      FlutterError.reportError(
        FlutterErrorDetails(exception: error, stack: stack),
      );
    } finally {
      // A new sign-in rebinds the page, which takes it from there.
      if (!signedIn && mounted && identical(backup, widget.backup)) {
        _runWhenRebound = false;
        setState(() => _signingIn = false);
      }
    }
  }

  // The person may have changed in the settings what the app may read.
  @override
  void didChangeAppLifecycleState(AppLifecycleState state) {
    if (state == AppLifecycleState.resumed) unawaited(_readSetup());
    // Away from the app, a run of its own may read the library: the count gives way.
    if (state == AppLifecycleState.paused) {
      _countRead++;
      _counting = false;
    }
  }

  void _runChanged(FirstRunState state) {
    if (!mounted) return;
    setState(() {
      if (state.result is RunNotStarted &&
          _notice == null &&
          !_runAfterSignIn) {
        _notice = _Notice(
          'Another backup is already running on this ${deviceWord()}. '
          'Press “Back up now” once it has finished.',
        );
      }
      // A run that goes again answers the notice about the one that ended.
      if (state.phase == FirstRunPhase.running &&
          (_notice == _choiceNotice || _notice == _leftNotice)) {
        _notice = null;
      }
      _noteEnd(state);
      if (state.phase == FirstRunPhase.failed &&
          !_isUnreachable(state.error) &&
          _notice == null) {
        _notice = const _Notice(
          'Backup stopped because of an error. Press “Back up now” to try again.',
        );
      }
    });
    // A run can complete a setup, a continued one only at its end, so read it again.
    unawaited(_readSetup());
  }

  bool get _automaticOn {
    final automatic = widget.backup?.automatic;
    return automatic != null &&
        automatic.on.value == true &&
        automatic.scheduleFailure.value == null;
  }

  _Notice? get _shownNotice => switch (_notice) {
    _leftNotice when _automaticOn => _leftNoticeAutomatic,
    _choiceNotice when _automaticOn => _choiceNoticeAutomatic,
    final notice => notice,
  };

  // A backup that goes again answers the notice about the one that ended.
  void _openRunChanged() {
    if (!mounted || !(widget.backup?.openRunning.value ?? false)) return;
    if (_notice == _choiceNotice || _notice == _leftNotice) {
      setState(() => _notice = null);
    }
  }

  void _leavingChanged() {
    if (mounted) setState(() {});
  }

  void _statusChanged() {
    final status = _controller?.status.value;
    if (status?.phase == PhotosBackupPhase.backingUp) {
      unawaited(_readConditions());
    }
  }

  Future<void> _readConditions() async {
    final backup = widget.backup;
    if (backup == null || _readingConditions) return;
    _readingConditions = true;
    DeviceConditions? read;
    try {
      read = await backup.conditions();
    } on Object {
      read = null;
    }
    _readingConditions = false;
    if (mounted) setState(() => _conditions = read);
  }

  /// "to Home · on Wi-Fi, charging"; only what is known.
  String? get _destination {
    final backup = widget.backup;
    if (backup == null) return null;
    final conditions = _conditions;
    final over = [
      switch (conditions?.network.link) {
        // The joiner keeps "Wi-Fi" on one line.
        NetworkLink.wifi => 'on Wi-\u2060Fi',
        NetworkLink.cellular => 'on mobile data',
        _ => null,
      },
      if (conditions?.charging ?? false) 'charging',
    ].nonNulls.join(', ');
    final words = [
      if (backup.serverName.isNotEmpty) 'to ${backup.serverName}',
      if (over.isNotEmpty) over,
    ].join(' · ');
    return words.isEmpty ? null : words;
  }

  void _startWaitChanged() {
    if (!mounted) return;
    final wait = widget.backup?.startWait.value;
    _controller?.showStart(wait);
    setState(() {});
    if (wait?.ended ?? false) unawaited(_readSetup());
  }

  /// Reads again what the saved setup says: whether it waits to be finished, and where the
  /// backup starts.
  Future<void> _readSetup() async {
    final read = ++_setupRead;
    final generation = _generation;
    final pending = await _pendingSetup();
    final start = await widget.backup?.startDay() ?? const BackupStartUnknown();
    final selection = await widget.backup?.selection();
    final off = await widget.backup?.turnedOff() ?? false;
    final range = await widget.backup?.range();
    if (!mounted || read != _setupRead || generation != _generation) return;
    setState(() {
      // With the new choice on screen, the count taken under the old one is not.
      _forgetCount();
      _range = range;
      _pending = pending;
      _start = start;
      _selection = selection;
      _off = off;
      // Turning it off stopped the run; the screen already says it is off.
      if (off) _notice = null;
    });
    // A run that ended may have checked.
    await _readRestore();
    unawaited(_count());
  }

  /// Reads where the check after a restore of the server stands.
  Future<void> _readRestore() async {
    final generation = _generation;
    final backup = widget.backup;
    final ledger = _ledger;
    final deviceId = _deviceId;
    if (backup == null || ledger == null || deviceId == null) return;
    final RestoreStatus status;
    final List<String?> heldUp;
    try {
      status = await backup.restoreCheck(ledger, deviceId).status();
      heldUp = status.heldUpBy.isEmpty
          ? const []
          : await backup.sharedAlbumNames(status.heldUpBy);
    } on Object {
      return;
    }
    if (!mounted || generation != _generation) return;
    setState(() {
      _restore = status;
      _heldUp = heldUp;
    });
  }

  /// Asks the server whether it was restored, and checks what it still has.
  Future<void> _checkRestore() async {
    final generation = _generation;
    final backup = widget.backup;
    final ledger = _ledger;
    final deviceId = _deviceId;
    if (backup == null || ledger == null || deviceId == null) return;
    // A Continue that is not finished sends into a folder that was not chosen yet.
    if (_pending != null) return;
    var checked = false;
    await backup.checkRestore(
      ledger,
      deviceId,
      noted: (status) {
        checked = true;
        if (!mounted || generation != _generation) return;
        setState(() {
          _restore = status;
          _checkingRestore = true;
        });
      },
    );
    if (!mounted || generation != _generation) return;
    setState(() => _checkingRestore = false);
    await _readRestore();
    if (!checked || !mounted || generation != _generation) return;
    // What the check found lost is waiting again.
    await _controller?.refresh();
    unawaited(_count());
  }

  Future<void> _dismissRestore() async {
    final backup = widget.backup;
    final ledger = _ledger;
    final deviceId = _deviceId;
    if (backup == null || ledger == null || deviceId == null) return;
    try {
      await backup.restoreCheck(ledger, deviceId).dismiss();
    } on Object {
      return;
    }
    await _readRestore();
  }

  // Once what was sent again has arrived, there is nothing more to say about it.
  Future<void> _noteResentDone() async {
    final restore = _restore;
    final backup = widget.backup;
    final ledger = _ledger;
    final deviceId = _deviceId;
    final status = _controller?.status.value;
    if (backup == null || ledger == null || deviceId == null) return;
    if (restore == null || !restore.report || restore.resent == 0) return;
    if (status == null || !status.isClean || _notRecorded != 0) return;
    try {
      await backup.restoreCheck(ledger, deviceId).resentDone();
    } on Object {
      return;
    }
    await _readRestore();
  }

  bool get _canCount =>
      _ledger != null && _deviceId != null && widget.backup != null;

  /// Drops the count, and any still being taken, to be taken again. Inside a `setState`.
  void _forgetCount() {
    _countRead++;
    _notRecorded = null;
    _counting = _canCount;
  }

  /// Counts what no run has looked at. Nothing is claimed while it does.
  Future<void> _count() async {
    setState(_forgetCount);
    final read = _countRead;
    final ledger = _ledger;
    final deviceId = _deviceId;
    final can = ledger != null && deviceId != null && widget.backup != null;
    if (!can) return;
    bool over() => !mounted || read != _countRead;
    final count = await widget.backup?.notRecorded(
      ledger,
      deviceId,
      cancelled: over,
    );
    if (over()) return;
    setState(() {
      _notRecorded = count;
      _counting = false;
    });
    await _noteResentDone();
  }

  Future<void> _look() async {
    final generation = ++_generation;
    BackupEnrollment found;
    try {
      found = await widget.resolve();
    } on Object {
      found = const BackupEnrollmentUnresolved(
        BackupEnrollmentProblem.unreadable,
      );
    }
    if (!mounted || generation != _generation) {
      await _close(found is BackupEnrolled ? found.ledger : null);
      return;
    }
    final pending = await _pendingSetup();
    if (!mounted || generation != _generation) {
      await _close(found is BackupEnrolled ? found.ledger : null);
      return;
    }
    final start = await widget.backup?.startDay() ?? const BackupStartUnknown();
    final selection = await widget.backup?.selection();
    final off = await widget.backup?.turnedOff() ?? false;
    final range = await widget.backup?.range();
    if (!mounted || generation != _generation) {
      await _close(found is BackupEnrolled ? found.ledger : null);
      return;
    }
    final old = _release();
    PhotosBackupStatusController? controller;
    if (found is BackupEnrolled) {
      final ledger = _ledger = found.ledger;
      final deviceId = _deviceId = found.deviceId;
      final backup = widget.backup;
      controller = _controller = PhotosBackupStatusController(
        ledger: ledger,
        deviceId: deviceId,
        now: widget.now,
        words: () => _words,
        includeVideos: backup?.includesVideos,
        sentConfirming: backup == null
            ? null
            : () => backup.sentConfirming(ledger, deviceId),
      );
      controller.status.addListener(_statusChanged);
      // After the listener: attaching hands over a run that is already going.
      widget.backup?.attach(controller.runObserver);
      _settings = widget.backup?.settings(found.ledger, found.deviceId);
      controller.showStart(widget.backup?.startWait.value);
      unawaited(controller.refresh());
    }
    _restore = null;
    _heldUp = const [];
    _checkingRestore = false;
    final folder = found is BackupEnrolled
        ? await _folderName(found.ledger, found.deviceId)
        : null;
    // Read before anything is shown, so that a pending check is never missed.
    await _readRestore();
    if (!mounted || generation != _generation) {
      await _close(old);
      return;
    }
    setState(() {
      _found = found;
      _range = range;
      _folder = folder;
      _pending = pending;
      _start = start;
      _selection = selection;
      _off = off;
      // Turning it off stopped the run; the screen already says it is off.
      if (off) _notice = null;
    });
    unawaited(_count());
    _restoreCheck = _checkRestore();
    await _close(old);
  }

  /// The Continue that was saved and not finished; what cannot be read is not offered as one.
  Future<BackupSetup?> _pendingSetup() async {
    final backup = widget.backup;
    if (backup == null) return null;
    try {
      return switch (await backup.pendingContinue()) {
        PendingContinueFound(:final setup) => setup,
        _ => null,
      };
    } on Object {
      return null;
    }
  }

  static Future<String?> _folderName(
    BackupLedger ledger,
    String deviceId,
  ) async {
    try {
      final devices = await ledger.devices();
      return devices.where((d) => d.id == deviceId).firstOrNull?.name;
    } on Object {
      return null;
    }
  }

  void _lookAgain() {
    setState(() => _found = null);
    unawaited(_look());
  }

  /// Ends the controller and hands back the ledger to close.
  BackupLedger? _release() {
    widget.backup?.attach(null);
    _controller?.dispose();
    _controller = null;
    _settings = null;
    final ledger = _ledger;
    _ledger = null;
    final checking = _restoreCheck;
    _restoreCheck = null;
    if (checking == null || ledger == null) return ledger;
    // The check reads it: it is closed after, and by the check's end rather than the caller.
    unawaited(
      checking.then((_) => _close(ledger), onError: (_) => _close(ledger)),
    );
    return null;
  }

  static Future<void> _close(BackupLedger? ledger) async {
    try {
      await ledger?.close();
    } on Object {
      // Closing is best effort; there is nothing left to show.
    }
  }

  Future<void> _backUpNow({bool afterSignIn = false}) async {
    final backup = widget.backup;
    if (backup == null || _starting) return;
    _runAfterSignIn = afterSignIn;
    // False once a new sign-in has taken the page over: how this press ends is then nobody's.
    bool current() => mounted && identical(backup, widget.backup);
    setState(() {
      _starting = true;
      _notice = null;
    });
    _Notice? notice;
    try {
      await backup.backUpNow();
    } on OnboardingAccessBroadened {
      // More can be read than the person confirmed: they are asked again.
      if (!current()) return;
      setState(() => _starting = false);
      return _openSetup();
    } on Object catch (error) {
      // The status itself says that the server could not be reached.
      if (!_isUnreachable(error)) notice = _launchNotice(error);
    }
    if (!current()) return;
    setState(() {
      _starting = false;
      _notice = notice ?? _notice;
    });
  }

  Future<void> _retryFailed() async {
    final backup = widget.backup;
    final pressed = backup?.stopCount;
    await _controller?.retryFailed();
    if (!mounted || !identical(backup, widget.backup)) return;
    if (backup != null && backup.stopCount != pressed) {
      // The app went to the background while the items were put back: the press is over.
      setState(() {
        _notice = _launchNotice(
          const FirstRunRefused(FirstRunRefusal.cancelled),
        );
      });
      return;
    }
    await _backUpNow();
  }

  Future<void> _goToSettings() async {
    final backup = widget.backup;
    if (backup == null) return;
    _Notice? notice;
    try {
      await backup.ports.showSettings();
    } on Object {
      notice = const _Notice(
        'Settings could not be opened. Open Settings and allow Stube Photos to '
        'access your photos, then tap “Back up now”.',
        settings: true,
      );
    }
    if (!mounted || notice == null) return;
    setState(() => _notice = notice);
  }

  /// Opens the setup (the permission and consent flow, or the saved setup to finish) over this
  /// page, and looks again at what is set up once it is left.
  Future<void> _openSetup() async {
    final backup = widget.backup;
    if (backup == null) return;
    await _openOver(
      name: 'photos.backup.setup',
      title: 'Set up backup',
      body: (leave) => PhotosBackupOnboarding(
        scope: backup.scope,
        ports: backup.ports,
        now: widget.now,
        onFinished: (_) => leave(),
      ),
    );
  }

  Future<void> _openOver({
    required String name,
    required String title,
    required Widget Function(VoidCallback leave) body,
  }) async {
    final navigator = Navigator.of(context);
    if (_setupRoute != null) return;
    late final Route<void> route;
    route = MaterialPageRoute<void>(
      settings: RouteSettings(name: name),
      builder: (context) => Scaffold(
        appBar: AppBar(title: Text(title)),
        body: SafeArea(
          child: body(() {
            if (route.isActive) navigator.pop();
          }),
        ),
      ),
    );
    _setupRoute = route;
    _setupNavigator = navigator;
    await navigator.push<void>(route);
    if (identical(_setupRoute, route)) {
      _setupRoute = null;
      _setupNavigator = null;
    }
    if (mounted) _lookAgain();
  }

  /// Opens the backup settings over this page, and looks again once they are left.
  Future<void> _showBackupSettings() async {
    final settings = _settings;
    if (settings == null) return;
    await _openOver(
      name: 'photos.backup.settings',
      title: 'Backup settings',
      body: (_) => PhotosBackupSettingsPage(settings: settings),
    );
    if (mounted) setState(() => _settingsVisits++);
  }

  @override
  void dispose() {
    _generation++;
    _keepScreenOn(false);
    WidgetsBinding.instance.removeObserver(this);
    unawaited(_runStates?.cancel());
    widget.backup?.startWait.removeListener(_startWaitChanged);
    widget.backup?.endsWhenLeft.removeListener(_leavingChanged);
    widget.backup?.openRunning.removeListener(_openRunChanged);
    widget.backup?.automatic?.on.removeListener(_leavingChanged);
    widget.backup?.automatic?.scheduleFailure.removeListener(_leavingChanged);
    final route = _setupRoute;
    final navigator = _setupNavigator;
    _setupRoute = null;
    _setupNavigator = null;
    if (route != null && navigator != null) {
      // The page is gone (its account ended): the setup it opened goes with it.
      WidgetsBinding.instance.addPostFrameCallback((_) {
        if (navigator.mounted && route.isActive) navigator.removeRoute(route);
      });
    }
    unawaited(_close(_release()));
    super.dispose();
  }

  /// Keeps the screen on while a run goes and this page is the one in front, on Android,
  /// where nothing else keeps a run alive once the screen is off.
  void _keepScreenOn(bool on) {
    if (on == _keptOn) return;
    _keptOn = on;
    unawaited(widget.screen.keepOn(on: on));
  }

  @override
  Widget build(BuildContext context) {
    final android = defaultTargetPlatform == TargetPlatform.android;
    final staysOn =
        android &&
        (widget.backup?.busy ?? false) &&
        (ModalRoute.of(context)?.isCurrent ?? true);
    _keepScreenOn(staysOn);
    final found = _found;
    final controller = _controller;
    final backup = widget.backup;
    final actions = <Widget>[
      if (widget.readReports case final read?)
        TextButton(
          onPressed: () => _openOver(
            name: 'photos.backup.reports',
            title: 'Phone backups',
            body: (_) =>
                PhoneReports(read: read, now: widget.now, localId: _deviceId),
          ),
          child: const Text('Phone backups'),
        ),
    ];
    if (found is BackupEnrolled && controller != null) {
      return PhotosBackupStatusScreen(
        actions: actions,
        status: controller.status,
        onRetryFailed: backup == null ? controller.retryFailed : _retryFailed,
        onReload: controller.refresh,
        destination: _destination,
        // Not before the setup is finished, and not while backup is off.
        pictures: const BackupItemPictures(),
        rules: _settings == null || _pending != null || _off
            ? null
            : PhotosBackupRules(
                key: ValueKey((_settings, _settingsVisits)),
                settings: _settings!,
                folder: _folder,
                onChanging: () => setState(_forgetCount),
                onChanged: () {
                  setState(_forgetCount);
                  unawaited(_readSetup());
                },
              ),
        // Without a backup to ask, the screen only shows what the record holds.
        range: backup == null ? const PhotosBackupRange() : _range,
        start: _start,
        selection: _selection,
        notRecorded: _notRecorded,
        counting: _counting,
        restore: switch (_restore) {
          final restore? => RestoreNotice(
            status: restore,
            checking: _checkingRestore,
            heldUp: _heldUp,
            off: _off,
            onDismiss: _dismissRestore,
          ),
          null => null,
        },
        automatic: _automaticOn && (_pending?.isConfirmed ?? true),
        bottom: backup == null
            ? null
            : _BackupBar(
                status: controller.status,
                // Enrolled and confirmed, a saved Continue needs only a run.
                pending: _pending != null && !_pending!.isConfirmed,
                busy: backup.busy || _starting,
                off: _off,
                notice: _shownNotice,
                onBackUpNow: _backUpNow,
                onSettings: _pending != null || _settings == null
                    ? null
                    : _showBackupSettings,
                onFinishSetup: _openSetup,
                onOpenSettings: _goToSettings,
                onSignIn: widget.onSignIn == null ? null : _signIn,
                signingIn: _signingIn,
                screenStaysOn: staysOn,
                endsWhenLeft: backup.endsWhenLeft.value,
                overdueNotice: widget.overdueNotice,
                // Off means nothing runs by itself; the switch is back once backup is on.
                automaticOn: !_off && _automaticOn,
                automatic: _off || backup.automatic == null
                    ? null
                    : AutomaticBackupSwitchTile(
                        control: backup.automatic!,
                        phone: deviceWord(),
                      ),
              ),
        now: widget.now,
      );
    }
    return Scaffold(
      appBar: AppBar(title: const Text('Backup'), actions: actions),
      body: SafeArea(
        child: switch (found) {
          null || BackupEnrolled() => StubeLoading(
            label: 'Looking for this ${deviceWord()}’s backup',
          ),
          BackupNotEnrolled() when backup != null => StubeEmptyState(
            title: 'Backup is not set up on this ${deviceWord()}',
            icon: 'photos',
            description:
                'Nothing is backed up from this ${deviceWord()} to this account '
                'yet. '
                '${_leavingNote(defaultTargetPlatform, endsWhenLeft: backup.endsWhenLeft.value, automaticOn: _automaticOn)}',
            action: Column(
              mainAxisSize: MainAxisSize.min,
              children: <Widget>[
                FilledButton(
                  key: ValueKey(
                    _pending != null
                        ? 'photos-backup-finish-setup'
                        : 'photos-backup-set-up',
                  ),
                  onPressed: _openSetup,
                  child: Text(
                    _pending != null ? 'Finish setup' : 'Set up backup',
                  ),
                ),
                _lookAgainButton(),
              ],
            ),
          ),
          BackupNotEnrolled() => StubeEmptyState(
            title: 'Backup is not set up on this ${deviceWord()}',
            icon: 'photos',
            description:
                'Nothing is being backed up from this ${deviceWord()} to this '
                'account.',
            action: _lookAgainButton(),
          ),
          BackupEnrollmentUnresolved(:final reason) => _Unresolved(
            message: _unresolvedMessage(reason),
            action: _lookAgainButton(),
          ),
        },
      ),
    );
  }

  Widget _lookAgainButton() => TextButton(
    key: const ValueKey('photos-backup-look-again'),
    onPressed: _lookAgain,
    child: const Text('Check again'),
  );
}

String _unresolvedMessage(BackupEnrollmentProblem reason) => switch (reason) {
  BackupEnrollmentProblem.severalDevices =>
    'Stube Photos couldn’t identify this ${deviceWord()}, so it shows nothing.',
  BackupEnrollmentProblem.otherAccount =>
    'The backup history on this ${deviceWord()} belongs to another account.',
  BackupEnrollmentProblem.unreadable =>
    'The backup history on this ${deviceWord()} could not be read.',
  BackupEnrollmentProblem.unavailable =>
    'This version of Stube Photos can’t open the backup history on this '
        '${deviceWord()}.',
};

class _Unresolved extends StatelessWidget {
  const _Unresolved({required this.message, required this.action});

  final String message;
  final Widget action;

  @override
  Widget build(BuildContext context) {
    final tokens = Theme.of(context).extension<StubeTokens>()!;
    return Center(
      child: ConstrainedBox(
        constraints: BoxConstraints(maxWidth: tokens.breakpointCompact),
        child: ListView(
          padding: EdgeInsets.all(tokens.space4),
          children: <Widget>[
            StubeMessageBlock.error(message: message),
            Align(alignment: AlignmentDirectional.centerStart, child: action),
          ],
        ),
      ),
    );
  }
}

/// What leaving the app does to a backup on this phone. [endsWhenLeft] says the phone has not
/// agreed to keep one going: an Android phone that refused, or an iPhone until the system said yes;
/// with [automaticOn] the phone also backs up by itself.
String _leavingNote(
  TargetPlatform platform, {
  required bool endsWhenLeft,
  required bool automaticOn,
}) {
  final device = deviceWord(platform);
  return switch (platform) {
    TargetPlatform.android when automaticOn && endsWhenLeft =>
      'New photos are backed up by themselves. “Back up now” sends them '
          'right away, but your $device stops it when you leave Stube Photos.',
    TargetPlatform.android when automaticOn =>
      'New photos are backed up by themselves. “Back up now” sends them '
          'right away and goes on when you leave Stube Photos. Closing it '
          'from Recents ends it.',
    TargetPlatform.android when endsWhenLeft =>
      'Your $device does not let a backup go on without Stube Photos. Keep '
          'the app open until it is done. If it stops, “Back up now” carries '
          'on, and nothing already sent is sent again.',
    TargetPlatform.android =>
      'A backup you start goes on when you leave Stube Photos, and shows a '
          'notification if you allow it. Closing the app from Recents ends it; '
          '“Back up now” carries on, and nothing already sent is sent again.',
    TargetPlatform.iOS when automaticOn && endsWhenLeft =>
      'New photos are backed up by themselves. “Back up now” sends them '
          'right away, until you leave Stube Photos or the screen locks.',
    TargetPlatform.iOS when automaticOn =>
      'New photos are backed up by themselves. “Back up now” sends them '
          'right away and goes on when you leave Stube Photos, and your '
          '$device shows how far it is. Closing the app from the app switcher '
          'ends it.',
    TargetPlatform.iOS =>
      endsWhenLeft
          ? _stopsWhenLeft
          : 'A backup you start goes on when you leave Stube Photos, and your '
                '$device shows how far it is. Closing the app from the app '
                'switcher ends it; “Back up now” carries on, and nothing '
                'already sent is sent again.',
    _ => _stopsWhenLeft,
  };
}

const _stopsWhenLeft =
    'A backup you start stops when you leave Stube Photos or the screen locks. '
    'Open Backup and press “Back up now” to carry on. Nothing already '
    'sent is sent again.';

/// Something the person should read about their last press, in words.
final class _Notice {
  const _Notice(this.message, {this.settings = false});

  final String message;

  /// The phone's settings are the way out.
  final bool settings;
}

// Only leaving the app cancels a run whose account is still signed in.
bool _endedByLeaving(FirstRunState? state) => switch (state?.result) {
  RunEnded(stopReason: 'cancelled') => true,
  _ => false,
};

const _leftNotice = _Notice(
  'The backup stopped when you left Stube Photos. Press “Back up now” to '
  'carry on.',
);

/// [_leftNotice] while the phone also backs up by itself.
const _leftNoticeAutomatic = _Notice(
  'The backup stopped when you left Stube Photos. The rest is backed up by '
  'itself; '
  '“Back up now” carries on right away.',
);

bool _endedByNewChoice(FirstRunState? state) => switch (state?.result) {
  RunEnded(stopReason: 'choice-changed') => true,
  _ => false,
};

const _choiceNotice = _Notice(
  'The backup stopped because what to back up changed. Press “Back up now” '
  'to carry on.',
);

/// [_choiceNotice] while the phone also backs up by itself.
const _choiceNoticeAutomatic = _Notice(
  'The backup stopped because what to back up changed. The rest is backed up '
  'by itself; “Back up now” carries on right away.',
);

bool _isUnreachable(Object? error) =>
    error is BackupRunRefused &&
    error.refusal == BackupRunRefusal.serverUnreachable;

_Notice _launchNotice(Object error) => switch (error) {
  PhotosBackupAccessOff() => const _Notice(
    'Stube Photos can’t read your photos right now, so nothing was backed up. '
    'Allow access in Settings, then press “Back up now” again.',
    settings: true,
  ),
  BackupRunRefused(:final refusal) => _Notice(switch (refusal) {
    BackupRunRefusal.setupMissing ||
    BackupRunRefusal.enrollmentMissing ||
    BackupRunRefusal.setupUnfinished =>
      'Backup was not set up completely on '
          'this ${deviceWord()}, so nothing was backed up. Set it up again from here.',
    BackupRunRefusal.householdUnknown || BackupRunRefusal.householdChanged =>
      'Your household changed or couldn’t be checked, so nothing was '
          'backed up. Try again later.',
    BackupRunRefusal.turnedOff =>
      'Backup is off, so nothing was backed up. Turn it on in Backup '
          'settings.',
    BackupRunRefusal.sessionEnded =>
      'Your sign-in changed, so nothing was backed up. Close this screen '
          'and open Backup again to carry on.',
    _ =>
      'Backup could not start for this ${deviceWord()}, so nothing was backed up. '
          'Try again later.',
  }),
  FirstRunRefused(:final reason) => _Notice(switch (reason) {
    FirstRunRefusal.sessionEnded || FirstRunRefusal.closed =>
      'Your sign-in changed, so nothing was backed up. Close this screen '
          'and open Backup again to carry on.',
    FirstRunRefusal.cancelled =>
      'Backup stopped when you left Stube Photos, so nothing was backed up. '
          'Press “Back up now” to carry on.',
    _ => 'Backup could not start, so nothing was backed up. Try again.',
  }),
  _ => const _Notice('Backup could not start. Try again.'),
};

/// What sits under the Backup status once set up: the words about leaving the app, what the last
/// press said, and "Back up now" (or "Finish setup" while a saved setup waits).
class _BackupBar extends StatelessWidget {
  const _BackupBar({
    required this.status,
    required this.pending,
    required this.busy,
    required this.off,
    required this.notice,
    required this.onBackUpNow,
    required this.onSettings,
    required this.onFinishSetup,
    required this.onOpenSettings,
    required this.onSignIn,
    required this.signingIn,
    required this.screenStaysOn,
    required this.endsWhenLeft,
    required this.overdueNotice,
    required this.automaticOn,
    this.automatic,
  });

  /// What says which button comes first.
  final ValueListenable<PhotosBackupStatus?> status;

  /// The switch for automatic backup, when it is offered.
  final Widget? automatic;

  final bool pending;
  final bool busy;
  final bool off;
  final _Notice? notice;
  final VoidCallback onBackUpNow;
  final VoidCallback? onSettings;
  final VoidCallback onFinishSetup;
  final VoidCallback onOpenSettings;
  final VoidCallback? onSignIn;
  final bool signingIn;
  final bool screenStaysOn;
  final bool endsWhenLeft;
  final Widget? overdueNotice;
  final bool automaticOn;

  Widget _backUp(BuildContext context, PhotosBackupMainAction main) {
    const key = ValueKey('photos-backup-back-up-now');
    final onPressed = busy ? null : onBackUpNow;
    final label = Text(busy ? 'Backing up…' : 'Back up now');
    // A run that is going keeps its disabled button.
    if (busy || main == PhotosBackupMainAction.backUp) {
      return FilledButton(key: key, onPressed: onPressed, child: label);
    }
    final quiet = TextButton(key: key, onPressed: onPressed, child: label);
    final signIn = onSignIn;
    if (main == PhotosBackupMainAction.none ||
        main == PhotosBackupMainAction.signIn && signIn == null) {
      return quiet;
    }
    return Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      children: <Widget>[
        if (main == PhotosBackupMainAction.signIn)
          FilledButton(
            key: const ValueKey('photos-backup-sign-in'),
            onPressed: signingIn ? null : signIn,
            child: const Text('Sign in'),
          )
        else
          FilledButton(
            key: const ValueKey('photos-backup-allow'),
            onPressed: onOpenSettings,
            child: const Text('Open Settings'),
          ),
        quiet,
      ],
    );
  }

  @override
  Widget build(BuildContext context) {
    final tokens = Theme.of(context).extension<StubeTokens>()!;
    final scheme = Theme.of(context).colorScheme;
    final note = notice;
    return Material(
      color: scheme.surface,
      child: SafeArea(
        // The bar is as tall as its content; a plain Center would take all the height it is given.
        child: Center(
          heightFactor: 1,
          child: ConstrainedBox(
            constraints: BoxConstraints(maxWidth: tokens.breakpointCompact),
            child: Padding(
              padding: EdgeInsets.all(tokens.space4),
              child: Column(
                mainAxisSize: MainAxisSize.min,
                crossAxisAlignment: CrossAxisAlignment.stretch,
                children: <Widget>[
                  ?overdueNotice,
                  if (automatic != null) ...<Widget>[
                    automatic!,
                    SizedBox(height: tokens.space3),
                  ],
                  if (!off)
                    Text(
                      _leavingNote(
                        defaultTargetPlatform,
                        endsWhenLeft: endsWhenLeft,
                        automaticOn: automaticOn,
                      ),
                      key: const ValueKey('photos-backup-foreground-note'),
                      style: Theme.of(context).textTheme.bodyMedium
                          ?.copyWith(color: scheme.onSurfaceVariant),
                    ),
                  if (screenStaysOn) ...<Widget>[
                    SizedBox(height: tokens.space2),
                    Text(
                      'The screen stays on while this page is open and the '
                      'backup runs.',
                      key: const ValueKey('photos-backup-screen-stays-on'),
                      style: Theme.of(context).textTheme.bodyMedium
                          ?.copyWith(color: scheme.onSurfaceVariant),
                    ),
                  ],
                  if (note != null) ...<Widget>[
                    SizedBox(height: tokens.space3),
                    StubeMessageBlock.error(message: note.message),
                    if (note.settings)
                      FilledButton(
                        key: const ValueKey('photos-backup-open-settings'),
                        onPressed: onOpenSettings,
                        child: const Text('Open Settings'),
                      ),
                  ],
                  SizedBox(height: tokens.space3),
                  if (off)
                    StubeMessageBlock.info(
                      message:
                          'Backup is off. Nothing new is backed up from this '
                          '${deviceWord()}.',
                    )
                  else if (pending)
                    FilledButton(
                      key: const ValueKey('photos-backup-finish-setup'),
                      onPressed: onFinishSetup,
                      child: const Text('Finish setup'),
                    )
                  else
                    ValueListenableBuilder<PhotosBackupStatus?>(
                      valueListenable: status,
                      builder: (context, value, _) => _backUp(
                        context,
                        // Settings already offered above comes first.
                        note?.settings ?? false
                            ? PhotosBackupMainAction.none
                            : value?.mainAction(automatic: automaticOn) ??
                                  PhotosBackupMainAction.backUp,
                      ),
                    ),
                  if (onSettings case final open?)
                    TextButton(
                      key: const ValueKey('photos-backup-settings'),
                      onPressed: open,
                      child: const Text('Backup settings'),
                    ),
                ],
              ),
            ),
          ),
        ),
      ),
    );
  }
}
