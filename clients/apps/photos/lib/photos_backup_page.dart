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
import 'backup/icloud_download.dart';
import 'backup/item_picture.dart';
import 'backup/pending_continue.dart';
import 'backup/restore_check.dart';
import 'backup/screen_awake.dart';
import 'device_word.dart';
import 'phone_reports.dart';
import 'photos_backup_automatic_tile.dart';
import 'photos_backup_composition.dart';
import 'photos_backup_mobile_data.dart';
import 'photos_backup_onboarding.dart';
import 'photos_backup_rules.dart';
import 'photos_backup_settings_page.dart';
import 'photos_backup_status.dart';
import 'photos_backup_status_controller.dart';
import 'photos_backup_status_screen.dart';
import 'texts/backup_page_words.dart';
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
    this.stuckNotice,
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

  /// The switch of the notice for a stuck backup, under the automatic switch while that is on.
  final Widget? stuckNotice;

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

  /// The mobile data backup may use, as saved; null while that is not known.
  CellularUse? _cellular;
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
      // A refusal from before this page was open is said on it too.
      unawaited(automatic.reschedule());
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
        _notice = _Notice((words) => words.anotherRunning(deviceWord()));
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
        _notice = const _Notice(_byError);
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

  /// "On Wi-Fi" or "On mobile data"; null while that is not known.
  String? get _destination => switch (_conditions?.network.link) {
    NetworkLink.wifi => _words.page.onWifi,
    NetworkLink.cellular => _words.page.onMobileData,
    _ => null,
  };

  /// Asks before photos go over mobile data, and saves that one rule. A run that is waiting
  /// reads it and goes on; with none going one is started.
  Future<void> _useMobileData(int items, int? photos) async {
    final settings = _settings;
    if (settings == null) return;
    final words = _words;
    final allowed = await askForMobileData(
      context,
      words: words,
      items: items,
      photos: photos,
    );
    if (!allowed || !mounted || settings != _settings) return;
    try {
      final saved = await settings.read();
      await settings.saveRules(
        cellular: CellularUse.photos,
        onlyWhileCharging: saved.onlyWhileCharging,
        includeVideos: saved.includeVideos,
      );
    } on Object {
      if (mounted) {
        ScaffoldMessenger.of(context)
            .showSnackBar(SnackBar(content: Text(words.rules.notSaved)));
      }
      return;
    }
    if (!mounted || settings != _settings) return;
    // The rules below read what is saved now.
    setState(() => _settingsVisits++);
    await _readSetup();
    if (mounted && !(widget.backup?.busy ?? true)) await _backUpNow();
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
    unawaited(_readCellular());
    // A run that ended may have checked.
    await _readRestore();
    unawaited(_count());
  }

  Future<void> _readCellular() async {
    final settings = _settings;
    CellularUse? cellular;
    try {
      cellular = (await settings?.read())?.cellular;
    } on Object {
      // Nothing is offered over what cannot be read.
    }
    if (mounted && settings == _settings) setState(() => _cellular = cellular);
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
    // What the check found lost is waiting again. The status says so before the restore stops
    // holding back "backed up", or one frame would claim it.
    if (checked) await _controller?.refresh();
    if (!mounted || generation != _generation) return;
    setState(() => _checkingRestore = false);
    await _readRestore();
    if (!checked || !mounted || generation != _generation) return;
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
    // It may also have settled what was deleted from the phone.
    await (count == null
        ? _controller?.refresh()
        : _controller?.libraryCounted());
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
    unawaited(_readCellular());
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

  // The choice is sent at once, like the failed items put back.
  Future<void> _useOriginal(String id) async {
    await _controller?.backUpOriginal(id);
    if (mounted) await _backUpNow();
  }

  Future<void> _goToSettings() async {
    final backup = widget.backup;
    if (backup == null) return;
    _Notice? notice;
    try {
      await backup.ports.showSettings();
    } on Object {
      notice = const _Notice(_notOpened, settings: true);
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
      title: (_) => _words.page.setUpTitle,
      translated: true,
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
    required String Function(BuildContext context) title,
    required Widget Function(VoidCallback leave) body,
    bool translated = false,
  }) async {
    final navigator = Navigator.of(context);
    if (_setupRoute != null) return;
    late final Route<void> route;
    route = MaterialPageRoute<void>(
      settings: RouteSettings(name: name),
      builder: (context) {
        final page = Builder(
          builder: (context) => Scaffold(
            appBar: AppBar(title: Text(title(context))),
            body: SafeArea(
              child: body(() {
                if (route.isActive) navigator.pop();
              }),
            ),
          ),
        );
        return translated ? StubeTranslated(child: page) : page;
      },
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
      title: (_) => _words.page.settingsTitle,
      translated: true,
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
            title: (_) => _words.page.phoneBackups,
            translated: true,
            body: (_) =>
                PhoneReports(read: read, now: widget.now, localId: _deviceId),
          ),
          child: Text(_words.page.phoneBackups),
        ),
    ];
    if (found is BackupEnrolled && controller != null) {
      return PhotosBackupStatusScreen(
        actions: actions,
        status: controller.status,
        onRetryFailed: backup == null ? controller.retryFailed : _retryFailed,
        onReload: controller.refresh,
        onUseMobileData:
            _cellular == CellularUse.never && _pending == null && !_off
            ? (items, photos) => unawaited(_useMobileData(items, photos))
            : null,
        onLeaveOut: controller.leaveOut,
        onTakeBack: (id) => unawaited(controller.leaveOut(id, back: true)),
        onUseOriginal: (id) => unawaited(_useOriginal(id)),
        // A run fetches what waits; its download shows on the row.
        onTryAgain: backup == null ? null : (_) => unawaited(_backUpNow()),
        downloading: iCloudDownload,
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
                overdueNotice: widget.overdueNotice,
                automaticOn: !_off && _automaticOn,
              ),
        // Off means nothing runs by itself and nothing can be started; both are back once
        // backup is on.
        footer: backup == null || _off
            ? null
            : _BackupNotes(
                endsWhenLeft: backup.endsWhenLeft.value,
                automaticOn: _automaticOn,
                automatic: backup.automatic == null
                    ? null
                    : AutomaticBackupSwitchTile(
                        control: backup.automatic!,
                        phone: deviceWord(),
                        showSettings: _goToSettings,
                      ),
                // Without automatic backup the notice never comes.
                stuckNotice: backup.automatic?.on.value == true
                    ? widget.stuckNotice
                    : null,
              ),
        now: widget.now,
      );
    }
    return Scaffold(
      appBar: AppBar(title: Text(_words.headline.title), actions: actions),
      body: SafeArea(
        child: switch (found) {
          null || BackupEnrolled() => StubeLoading(
            label: _words.page.lookingFor(deviceWord()),
          ),
          BackupNotEnrolled() when backup != null => StubeEmptyState(
            title: _words.page.notSetUp(deviceWord()),
            icon: 'photos',
            description:
                '${_words.page.nothingYet(deviceWord())} '
                '${_leavingNote(_words.page, defaultTargetPlatform, endsWhenLeft: backup.endsWhenLeft.value, automaticOn: _automaticOn)}',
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
                    _pending != null
                        ? _words.page.finishSetup
                        : _words.page.setUp,
                  ),
                ),
                _lookAgainButton(),
              ],
            ),
          ),
          BackupNotEnrolled() => StubeEmptyState(
            title: _words.page.notSetUp(deviceWord()),
            icon: 'photos',
            description: _words.page.nothingFrom(deviceWord()),
            action: _lookAgainButton(),
          ),
          BackupEnrollmentUnresolved(:final reason) => _Unresolved(
            message: _words.page.unresolved(
              _unresolvedAs(reason),
              deviceWord(),
            ),
            action: _lookAgainButton(),
          ),
        },
      ),
    );
  }

  Widget _lookAgainButton() => TextButton(
    key: const ValueKey('photos-backup-look-again'),
    onPressed: _lookAgain,
    child: Text(_words.page.checkAgain),
  );
}

BackupUnresolved _unresolvedAs(BackupEnrollmentProblem reason) =>
    switch (reason) {
      BackupEnrollmentProblem.severalDevices => BackupUnresolved.severalDevices,
      BackupEnrollmentProblem.otherAccount => BackupUnresolved.otherAccount,
      BackupEnrollmentProblem.unreadable => BackupUnresolved.unreadable,
      BackupEnrollmentProblem.unavailable => BackupUnresolved.unavailable,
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

/// The switch for automatic backup and what leaving the app does, at the end of the page.
class _BackupNotes extends StatelessWidget {
  const _BackupNotes({
    required this.endsWhenLeft,
    required this.automaticOn,
    this.automatic,
    this.stuckNotice,
  });

  final bool endsWhenLeft;
  final bool automaticOn;

  /// The switch, when it is offered.
  final Widget? automatic;
  final Widget? stuckNotice;

  @override
  Widget build(BuildContext context) {
    final tokens = Theme.of(context).extension<StubeTokens>()!;
    final words = PhotosTexts.of(context).backupWords.page;
    return Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      children: <Widget>[
        if (automatic case final automatic?) ...<Widget>[
          automatic,
          SizedBox(height: tokens.space3),
        ],
        if (stuckNotice case final stuckNotice?) ...<Widget>[
          stuckNotice,
          SizedBox(height: tokens.space3),
        ],
        Text(
          _leavingNote(
            words,
            defaultTargetPlatform,
            endsWhenLeft: endsWhenLeft,
            automaticOn: automaticOn,
          ),
          key: const ValueKey('photos-backup-foreground-note'),
          style: Theme.of(context).textTheme.bodyMedium
              ?.copyWith(color: Theme.of(context).colorScheme.onSurfaceVariant),
        ),
      ],
    );
  }
}

/// What leaving the app does to a backup on this phone. [endsWhenLeft] says the phone has not
/// agreed to keep one going: an Android phone that refused, or an iPhone until the system said yes;
/// with [automaticOn] the phone also backs up by itself.
String _leavingNote(
  BackupPageWords words,
  TargetPlatform platform, {
  required bool endsWhenLeft,
  required bool automaticOn,
}) => words.leaving(
  deviceWord(platform),
  android: platform == TargetPlatform.android,
  // Only a phone that keeps a backup going can say otherwise.
  endsWhenLeft:
      endsWhenLeft ||
      platform != TargetPlatform.android && platform != TargetPlatform.iOS,
  automaticOn:
      automaticOn &&
      (platform == TargetPlatform.android || platform == TargetPlatform.iOS),
);

/// Something the person should read about their last press, in words.
final class _Notice {
  const _Notice(this.message, {this.settings = false});

  /// Worded when it is shown, so that it follows the language.
  final String Function(BackupPageWords words) message;

  /// The phone's settings are the way out.
  final bool settings;
}

// Only leaving the app cancels a run whose account is still signed in.
bool _endedByLeaving(FirstRunState? state) => switch (state?.result) {
  RunEnded(stopReason: 'cancelled') => true,
  _ => false,
};

String _byError(BackupPageWords words) => words.stoppedByError;

String _notOpened(BackupPageWords words) => words.settingsNotOpened;

String _left(BackupPageWords words) => words.stoppedByLeaving(automatic: false);

String _leftAutomatic(BackupPageWords words) =>
    words.stoppedByLeaving(automatic: true);

String _chose(BackupPageWords words) => words.stoppedByChoice(automatic: false);

String _choseAutomatic(BackupPageWords words) =>
    words.stoppedByChoice(automatic: true);

const _leftNotice = _Notice(_left);

/// [_leftNotice] while the phone also backs up by itself.
const _leftNoticeAutomatic = _Notice(_leftAutomatic);

bool _endedByNewChoice(FirstRunState? state) => switch (state?.result) {
  RunEnded(stopReason: 'choice-changed') => true,
  _ => false,
};

const _choiceNotice = _Notice(_chose);

/// [_choiceNotice] while the phone also backs up by itself.
const _choiceNoticeAutomatic = _Notice(_choseAutomatic);

bool _isUnreachable(Object? error) =>
    error is BackupRunRefused &&
    error.refusal == BackupRunRefusal.serverUnreachable;

_Notice _launchNotice(Object error) {
  final why = switch (error) {
    PhotosBackupAccessOff() => BackupNotStarted.accessOff,
    BackupRunRefused(:final refusal) => switch (refusal) {
      BackupRunRefusal.setupMissing ||
      BackupRunRefusal.enrollmentMissing ||
      BackupRunRefusal.setupUnfinished => BackupNotStarted.setupIncomplete,
      BackupRunRefusal.householdUnknown ||
      BackupRunRefusal.householdChanged => BackupNotStarted.household,
      BackupRunRefusal.turnedOff => BackupNotStarted.off,
      BackupRunRefusal.sessionEnded => BackupNotStarted.signInChanged,
      _ => BackupNotStarted.device,
    },
    FirstRunRefused(:final reason) => switch (reason) {
      FirstRunRefusal.sessionEnded ||
      FirstRunRefusal.closed => BackupNotStarted.signInChanged,
      FirstRunRefusal.cancelled => BackupNotStarted.leftApp,
      _ => BackupNotStarted.other,
    },
    _ => BackupNotStarted.unknown,
  };
  return _Notice(
    (words) => words.notStarted(why, deviceWord()),
    settings: why == BackupNotStarted.accessOff,
  );
}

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
    required this.overdueNotice,
    required this.automaticOn,
  });

  /// What says which button comes first.
  final ValueListenable<PhotosBackupStatus?> status;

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
  final Widget? overdueNotice;
  final bool automaticOn;

  Widget _backUp(BuildContext context, PhotosBackupMainAction main) {
    final words = PhotosTexts.of(context).backupWords.page;
    const key = ValueKey('photos-backup-back-up-now');
    final onPressed = busy ? null : onBackUpNow;
    final label = Text(busy ? words.backingUp : words.backUpNow);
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
            child: Text(words.signIn),
          )
        else
          FilledButton(
            key: const ValueKey('photos-backup-allow'),
            onPressed: onOpenSettings,
            child: Text(words.settingsButton),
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
    final words = PhotosTexts.of(context).backupWords.page;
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
                  if (screenStaysOn) ...<Widget>[
                    SizedBox(height: tokens.space2),
                    Text(
                      words.screenStaysOn,
                      key: const ValueKey('photos-backup-screen-stays-on'),
                      style: Theme.of(context).textTheme.bodyMedium
                          ?.copyWith(color: scheme.onSurfaceVariant),
                    ),
                  ],
                  if (note != null) ...<Widget>[
                    SizedBox(height: tokens.space3),
                    StubeMessageBlock.error(message: note.message(words)),
                    if (note.settings)
                      FilledButton(
                        key: const ValueKey('photos-backup-open-settings'),
                        onPressed: onOpenSettings,
                        child: Text(words.settingsButton),
                      ),
                  ],
                  SizedBox(height: tokens.space3),
                  if (off)
                    StubeMessageBlock.info(message: words.off(deviceWord()))
                  else if (pending)
                    FilledButton(
                      key: const ValueKey('photos-backup-finish-setup'),
                      onPressed: onFinishSetup,
                      child: Text(words.finishSetup),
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
                      child: Text(words.settingsTitle),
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
