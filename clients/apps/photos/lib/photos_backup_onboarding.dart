import 'dart:async';

import 'package:material_ui/material_ui.dart';
import 'package:stube_ui/stube_ui.dart';

import 'backup/account_scope.dart';
import 'backup/backup_access.dart';
import 'backup/library_source.dart' show LibraryAccess;
import 'photos_backup_setup_form.dart';

/// What the person confirmed, and the access it was confirmed under, for one account.
final class BackupOnboardingSubmission {
  /// A confirmed setup of a device of [scope].
  const BackupOnboardingSubmission({
    required this.scope,
    required this.choice,
    required this.access,
  });

  /// The account the device is set up for.
  final AccountScope scope;

  /// The folder name, policy and start day.
  final BackupSetupChoice choice;

  /// What the app may read of the library, as read when the person confirmed.
  final BackupAccess access;
}

/// How the person left the flow.
enum BackupOnboardingOutcome {
  /// The device was registered and its first backup started.
  setUp,

  /// The person chose not to set backup up now; nothing was registered, counted or scanned.
  skipped,

  /// The device was registered but its first backup did not start, and the person left.
  registeredNotStarted,
}

/// What the onboarding flow needs from the app, every part injected and scoped to the account
/// it is called for (mobile-apps 17.1). None of it exists in production yet, so the app shows
/// the flow only when it is given these.
final class PhotosBackupOnboardingPorts {
  /// The flow's ports.
  const PhotosBackupOnboardingPorts({
    required this.readAccess,
    required this.requestAccess,
    required this.showSettings,
    required this.countItems,
    required this.suggestedDeviceName,
    required this.registerDevice,
    required this.startFirstRun,
  });

  /// The library access as it is now. Never prompts and never scans.
  final Future<BackupAccess> Function(AccountScope scope) readAccess;

  /// Raises the system's prompts and reports what was granted. Called only after the person
  /// pressed "Allow access" under the flow's own explanation.
  final Future<BackupAccess> Function(AccountScope scope) requestAccess;

  /// Opens the phone's settings for this app.
  final Future<void> Function() showSettings;

  /// Counts the items of a range; only asked while access is full or limited. The request names
  /// the account.
  final BackupSetupCounter countItems;

  /// The platform's device name to confirm; empty when there is none.
  final String Function(AccountScope scope) suggestedDeviceName;

  /// Registers the device (and its Files folder) as confirmed. Called once per setup, even if
  /// starting the run is retried.
  final Future<void> Function(BackupOnboardingSubmission submission)
  registerDevice;

  /// Starts the first backup run of the registered device. It completes when a run has been
  /// accepted for start, not when it has finished: the flow waits for it to leave setup, so a
  /// launch failure is thrown for a retry (which registers nothing again), and a long upload must
  /// not hold the flow. Whoever starts the run owns it and its errors from then on.
  final Future<void> Function(BackupOnboardingSubmission submission)
  startFirstRun;
}

/// The permission and setup flow around [PhotosBackupSetupForm] (mobile-apps 17.1): read the
/// library access, explain and request it, then the form, then register and start the first run;
/// or skip at any step.
///
/// Everything it does goes through [ports]. It reads access when it opens (a read, never a
/// prompt), prompts only after the person pressed "Allow access", counts only while access is full
/// or limited, registers only when the form is submitted, and skipping calls nothing but
/// [onFinished]. Every answer belongs to the [scope] it was asked for: after a change of scope
/// the flow starts over and a late answer of the previous account is dropped.
///
/// It is a page body: put it under a `Scaffold`.
class PhotosBackupOnboarding extends StatefulWidget {
  /// Creates the flow for [scope].
  const PhotosBackupOnboarding({
    required this.scope,
    required this.ports,
    required this.onFinished,
    this.now = DateTime.now,
    super.key,
  });

  /// The account being set up.
  final AccountScope scope;

  /// What the flow calls.
  final PhotosBackupOnboardingPorts ports;

  /// The person finished or skipped.
  final void Function(BackupOnboardingOutcome outcome) onFinished;

  /// The current time, for the setup form.
  final DateTime Function() now;

  @override
  State<PhotosBackupOnboarding> createState() => _PhotosBackupOnboardingState();
}

sealed class _Step {
  const _Step();
}

final class _Reading extends _Step {
  const _Reading();
}

final class _ReadFailed extends _Step {
  const _ReadFailed();
}

/// The device is registered with [submission]; its first run is starting, or did not start.
final class _Registered extends _Step {
  const _Registered(this.submission, {required this.failed});
  final BackupOnboardingSubmission submission;

  /// The last start failed and none is under way.
  final bool failed;
}

final class _Access extends _Step {
  const _Access(this.access, {this.asking = false});
  final BackupAccess access;
  final bool asking;
}

class _PhotosBackupOnboardingState extends State<PhotosBackupOnboarding> {
  _Step _step = const _Reading();
  var _epoch = 0;
  var _finished = false;
  var _openingSettings = false;
  var _settingsFailed = false;

  @override
  void initState() {
    super.initState();
    _read();
  }

  @override
  void didUpdateWidget(PhotosBackupOnboarding old) {
    super.didUpdateWidget(old);
    if (old.scope != widget.scope) {
      _finished = false;
      _read();
    }
  }

  /// Reads the access of the current scope; an answer for an earlier read or scope is dropped.
  void _read() {
    final epoch = ++_epoch;
    _step = const _Reading();
    _openingSettings = false;
    _settingsFailed = false;
    _answer(epoch, () => widget.ports.readAccess(widget.scope));
  }

  /// "Check again" and "Try again": the old prompt goes at once, so nothing under it can be
  /// pressed while the new read is out.
  void _recheck() {
    if (_finished || _step is _Reading) return;
    setState(_read);
  }

  /// Opens the phone's settings. One open at a time; a failure is said on the screen, with the
  /// button still there to try again and "Check again" for a person who went by hand. An answer
  /// of an earlier read or account is dropped.
  Future<void> _showSettings() async {
    if (_finished || _openingSettings || _step is! _Access) return;
    final epoch = _epoch;
    setState(() {
      _openingSettings = true;
      _settingsFailed = false;
    });
    var opened = true;
    try {
      await widget.ports.showSettings();
    } on Object {
      opened = false;
    }
    if (!mounted || epoch != _epoch) return;
    setState(() {
      _openingSettings = false;
      _settingsFailed = !opened;
    });
  }

  Future<void> _ask() async {
    if (_finished) return;
    final current = _step;
    if (current is! _Access || current.asking) return;
    final epoch = ++_epoch;
    setState(() => _step = _Access(current.access, asking: true));
    await _answer(epoch, () => widget.ports.requestAccess(widget.scope));
  }

  Future<void> _answer(int epoch, Future<BackupAccess> Function() call) async {
    _Step result;
    try {
      result = _Access(await call());
    } on Object {
      result = const _ReadFailed();
    }
    if (!mounted || epoch != _epoch) return;
    setState(() => _step = result);
  }

  /// Leaves the flow, once: whatever is still out is dropped and a second press does nothing.
  void _finish(BackupOnboardingOutcome outcome) {
    if (_finished) return;
    _finished = true;
    _epoch++;
    widget.onFinished(outcome);
  }

  void _skip() {
    // Once registered, skipping would claim nothing was.
    if (_step is _Registered) return;
    _finish(BackupOnboardingOutcome.skipped);
  }

  /// Registers the device. A failure goes back to the form, which stays editable; once it is
  /// registered the form is gone and only the start of the run is left to do, with exactly what
  /// was confirmed.
  Future<void> _submit(BackupSetupChoice choice, BackupAccess access) async {
    if (_finished || _step is _Registered) return;
    final submission = BackupOnboardingSubmission(
      scope: widget.scope,
      choice: choice,
      access: access,
    );
    final epoch = _epoch;
    await widget.ports.registerDevice(submission);
    if (!mounted || epoch != _epoch) return;
    setState(() => _step = _Registered(submission, failed: false));
    unawaited(_start(submission, epoch));
  }

  void _startAgain() {
    final step = _step;
    if (_finished || step is! _Registered || !step.failed) return;
    setState(() => _step = _Registered(step.submission, failed: false));
    unawaited(_start(step.submission, _epoch));
  }

  Future<void> _start(BackupOnboardingSubmission submission, int epoch) async {
    var started = true;
    try {
      await widget.ports.startFirstRun(submission);
    } on Object {
      started = false;
    }
    if (!mounted || epoch != _epoch) return;
    if (started) {
      _finish(BackupOnboardingOutcome.setUp);
    } else {
      setState(() => _step = _Registered(submission, failed: true));
    }
  }

  void _leave() {
    final step = _step;
    if (step is _Registered && step.failed) {
      _finish(BackupOnboardingOutcome.registeredNotStarted);
    }
  }

  @override
  Widget build(BuildContext context) => switch (_step) {
    _Reading() => const StubeLoading(label: 'Checking access to your photos'),
    _ReadFailed() => _Choice(
      body: const StubeMessageBlock.error(
        message: 'Access to your photos could not be checked.',
      ),
      primary: ('photos-backup-onboarding-retry', 'Try again', _recheck),
      onSkip: _skip,
    ),
    _Registered(:final submission, :final failed) => _Choice(
      body: failed
          ? StubeMessageBlock.error(
              message:
                  '“${submission.choice.deviceName}” is set up with the settings '
                  'you confirmed, but its first backup did not start. Nothing is '
                  'being backed up yet.',
            )
          : const Text('Starting your first backup…'),
      primary: failed
          ? ('photos-backup-onboarding-start-again', 'Try again', _startAgain)
          : ('photos-backup-onboarding-start-again', 'Starting…', null),
      exit: (
        'photos-backup-onboarding-leave',
        'Leave without starting',
        failed ? _leave : null,
      ),
    ),
    _Access(:final access, :final asking) => switch (access.media) {
      LibraryAccess.notDetermined => _Choice(
        body: const _Explanation(),
        primary: asking
            ? ('photos-backup-onboarding-allow', 'Asking…', null)
            : ('photos-backup-onboarding-allow', 'Allow access', _ask),
        onSkip: asking ? null : _skip,
      ),
      LibraryAccess.denied => _Choice(
        body: Column(
          crossAxisAlignment: CrossAxisAlignment.stretch,
          children: <Widget>[
            StubeMessageBlock.error(message: access.summary),
            if (_settingsFailed) ...<Widget>[
              SizedBox(
                height: Theme.of(context).extension<StubeTokens>()!.space4,
              ),
              const StubeMessageBlock.error(
                message:
                    'The settings could not be opened. Try again, or open '
                    'them from your phone, then check again.',
              ),
            ],
          ],
        ),
        primary: (
          'photos-backup-onboarding-settings',
          'Open settings',
          _openingSettings ? null : _showSettings,
        ),
        secondary: (
          'photos-backup-onboarding-check-again',
          'Check again',
          _recheck,
        ),
        onSkip: _skip,
      ),
      LibraryAccess.restricted => _Choice(
        body: StubeMessageBlock.error(message: access.summary),
        primary: (
          'photos-backup-onboarding-check-again',
          'Check again',
          _recheck,
        ),
        onSkip: _skip,
      ),
      LibraryAccess.full || LibraryAccess.limited => Column(
        children: <Widget>[
          if (access.selectedOnly || !access.location)
            Padding(
              padding: EdgeInsets.fromLTRB(
                Theme.of(context).extension<StubeTokens>()!.space6,
                Theme.of(context).extension<StubeTokens>()!.space4,
                Theme.of(context).extension<StubeTokens>()!.space6,
                0,
              ),
              child: StubeMessageBlock.info(message: access.summary),
            ),
          Expanded(
            child: PhotosBackupSetupForm(
              scope: widget.scope,
              suggestedDeviceName: widget.ports.suggestedDeviceName(
                widget.scope,
              ),
              countItems: widget.ports.countItems,
              onSubmit: (choice) => _submit(choice, access),
              onSkip: _skip,
              now: widget.now,
            ),
          ),
        ],
      ),
    },
  };
}

typedef _Action = (String key, String label, VoidCallback? onPressed);

class _Explanation extends StatelessWidget {
  const _Explanation();

  @override
  Widget build(BuildContext context) {
    final tokens = Theme.of(context).extension<StubeTokens>()!;
    final text = Theme.of(context).textTheme;
    return Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      children: <Widget>[
        Text('Back up your photos', style: text.headlineSmall),
        SizedBox(height: tokens.space4),
        const Text(
          'Stube reads your photos and videos to back them up to your server. '
          'Your phone will ask for access first. You can share only some items '
          'instead, and then only those are backed up. Stube never changes or '
          'deletes them.',
        ),
      ],
    );
  }
}

/// A step with a message, one main action, an optional quieter one and skip.
class _Choice extends StatelessWidget {
  const _Choice({
    required this.body,
    required this.primary,
    this.onSkip,
    this.exit,
    this.secondary,
  });

  final Widget body;
  final _Action primary;
  final _Action? secondary;

  /// Skip: nothing is registered. Null with no [exit] disables it.
  final VoidCallback? onSkip;

  /// Replaces skip once something is registered, so the way out says what it does.
  final _Action? exit;

  @override
  Widget build(BuildContext context) => StubeActionPage(
    body: body,
    actions: <Widget>[
      FilledButton(
        key: ValueKey(primary.$1),
        onPressed: primary.$3,
        child: Text(primary.$2),
      ),
      if (secondary case final action?)
        TextButton(
          key: ValueKey(action.$1),
          onPressed: action.$3,
          child: Text(action.$2),
        ),
      if (exit case final action?)
        TextButton(
          key: ValueKey(action.$1),
          onPressed: action.$3,
          child: Text(action.$2),
        )
      else
        TextButton(
          key: const ValueKey('photos-backup-onboarding-skip'),
          onPressed: onSkip,
          child: const Text('Skip for now'),
        ),
    ],
  );
}
