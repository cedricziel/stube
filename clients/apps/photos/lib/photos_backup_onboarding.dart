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

  /// Starts the first backup run of the registered device.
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

final class _Access extends _Step {
  const _Access(this.access, {this.asking = false});
  final BackupAccess access;
  final bool asking;
}

class _PhotosBackupOnboardingState extends State<PhotosBackupOnboarding> {
  _Step _step = const _Reading();
  var _epoch = 0;
  BackupOnboardingSubmission? _registered;

  @override
  void initState() {
    super.initState();
    _read();
  }

  @override
  void didUpdateWidget(PhotosBackupOnboarding old) {
    super.didUpdateWidget(old);
    if (old.scope != widget.scope) {
      _registered = null;
      _read();
    }
  }

  /// Reads the access of the current scope; an answer for an earlier read or scope is dropped.
  void _read() {
    final epoch = ++_epoch;
    _step = const _Reading();
    _answer(epoch, () => widget.ports.readAccess(widget.scope));
  }

  Future<void> _ask() async {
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

  void _skip() => widget.onFinished(BackupOnboardingOutcome.skipped);

  Future<void> _submit(BackupSetupChoice choice, BackupAccess access) async {
    final submission = BackupOnboardingSubmission(
      scope: widget.scope,
      choice: choice,
      access: access,
    );
    final epoch = _epoch;
    // Registered once: a start that failed is retried without registering the device again.
    if (_registered == null) {
      await widget.ports.registerDevice(submission);
      if (!mounted || epoch != _epoch) return;
      _registered = submission;
    }
    await widget.ports.startFirstRun(_registered!);
    if (!mounted || epoch != _epoch) return;
    widget.onFinished(BackupOnboardingOutcome.setUp);
  }

  @override
  Widget build(BuildContext context) => switch (_step) {
    _Reading() => const StubeLoading(label: 'Checking access to your photos'),
    _ReadFailed() => _Choice(
      body: const StubeMessageBlock.error(
        message: 'Access to your photos could not be checked.',
      ),
      primary: ('photos-backup-onboarding-retry', 'Try again', _read),
      onSkip: _skip,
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
        body: StubeMessageBlock.error(message: access.summary),
        primary: (
          'photos-backup-onboarding-settings',
          'Open settings',
          widget.ports.showSettings,
        ),
        secondary: (
          'photos-backup-onboarding-check-again',
          'Check again',
          _read,
        ),
        onSkip: _skip,
      ),
      LibraryAccess.restricted => _Choice(
        body: StubeMessageBlock.error(message: access.summary),
        primary: ('photos-backup-onboarding-check-again', 'Check again', _read),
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
    required this.onSkip,
    this.secondary,
  });

  final Widget body;
  final _Action primary;
  final _Action? secondary;
  final VoidCallback? onSkip;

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
      TextButton(
        key: const ValueKey('photos-backup-onboarding-skip'),
        onPressed: onSkip,
        child: const Text('Skip for now'),
      ),
    ],
  );
}
