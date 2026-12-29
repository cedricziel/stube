import 'dart:async';

import 'package:flutter/foundation.dart'
    show TargetPlatform, defaultTargetPlatform;
import 'package:material_ui/material_ui.dart';
import 'package:stube_ui/stube_ui.dart';

import 'backup/account_scope.dart';
import 'backup/backup_access.dart';
import 'backup/existing_device_folders.dart';
import 'backup/library_source.dart' show LibraryAccess;
import 'backup/pending_continue.dart';
import 'device_word.dart';
import 'photos_backup_album_choice.dart';
import 'photos_backup_setup_form.dart';
import 'photos_existing_folder_choice.dart';
import 'photos_pending_consent.dart';
import 'photos_pending_continue.dart';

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

/// What the person confirmed to continue an earlier backup, and the access it was confirmed
/// under, for one account: the folder they chose by its id, the policy and start day, and no
/// name of their own (the device takes the folder's).
final class BackupContinueSubmission {
  /// A confirmed Continue of [folder] for a device of [scope].
  const BackupContinueSubmission({
    required this.scope,
    required this.folder,
    required this.choice,
    required this.access,
  });

  /// The account the device is set up for.
  final AccountScope scope;

  /// The folder the person chose, as discovery offered it.
  final ExistingDeviceFolder folder;

  /// The folder's name as the device name, the policy and the start day.
  final BackupSetupChoice choice;

  /// What the app may read of the library, as read when the person confirmed.
  final BackupAccess access;
}

/// Thrown by a Continue port when the chosen folder can no longer be continued: it is gone,
/// renamed, moved, replaced, shared or cannot be checked. Nothing was bound. The flow goes back to
/// the choice, says so, and selects nothing: neither another folder nor a new device is taken on
/// the person's behalf.
final class OnboardingContinueFolderGone implements Exception {
  /// The chosen folder cannot be continued.
  const OnboardingContinueFolderGone();

  @override
  String toString() => 'OnboardingContinueFolderGone';
}

/// Thrown by a Continue port when the chosen folder can no longer be continued **and the setup
/// for it was already saved**: it stays pending for that folder, so only that folder can be tried
/// again and no other can be chosen. Nothing was started. The flow says so and offers the same
/// folder again; it does not send the person to choose.
final class OnboardingContinuePinned implements Exception {
  /// The saved setup's folder cannot be continued now.
  const OnboardingContinuePinned();

  @override
  String toString() => 'OnboardingContinuePinned';
}

/// What the flow needs to offer a saved, pending Continue again after a restart (mobile-apps
/// 17.2), injected like the rest. Nothing here writes: it reads the saved setup and the household
/// and asks whether the session is still the active one.
final class PhotosBackupPendingPorts {
  /// The pending-Continue ports of one signed-in session.
  const PhotosBackupPendingPorts({
    required this.read,
    required this.currentHousehold,
    required this.isCurrent,
    this.automaticChoice,
  });

  /// Reads the saved setup of the account; it only reads (see `readPendingContinue`).
  final Future<PendingContinueRead> Function(AccountScope scope) read;

  /// The household the session is in now, or null when it cannot be told.
  final Future<String?> Function() currentHousehold;

  /// Whether the session is still the active one.
  final bool Function() isCurrent;

  /// The "Keep backing up automatically" choice already saved for the account (on or off), or
  /// null when none was made. Without this port the confirmation cannot tell, and asks.
  final Future<bool?> Function()? automaticChoice;
}

/// What the flow needs to continue an earlier backup (mobile-apps 17.2), injected like the rest.
final class PhotosBackupContinuePorts {
  /// The Continue ports of one signed-in [session].
  const PhotosBackupContinuePorts({
    required this.session,
    required this.find,
    required this.prepareContinue,
    this.startContinue,
    this.pending,
  });

  /// The signed-in session the folders are read and bound through, by identity (`==`): another
  /// session starts the flow over and drops any selected folder.
  final Object session;

  /// Looks for the account's earlier device folders. Only reads.
  final Future<ExistingDeviceFolders> Function(AccountScope scope) find;

  /// Binds a new device to the chosen folder, leaving its setup pending (nothing is started).
  /// It checks the session, the account and the access again when it is called, every time. It
  /// may throw [OnboardingAccessBroadened] (nothing was bound; the form is shown again for the
  /// same folder), [OnboardingContinueFolderGone] (nothing was saved) or
  /// [OnboardingContinuePinned] (the setup was saved for that folder); any other failure is shown on the form,
  /// which can be submitted again with the same folder.
  final Future<void> Function(BackupContinueSubmission submission)
  prepareContinue;

  /// Starts the first run of the Continue [prepareContinue] bound, given the exact submission
  /// that was bound. Null for a prepare-only caller: the flow then leaves as
  /// [BackupOnboardingOutcome.continuePending] and starts nothing. When given, the flow calls it
  /// once the binding succeeded, and it completes when a run has been *accepted* for start, not
  /// when the backup is done: the flow leaves as [BackupOnboardingOutcome.continueStarted] and
  /// whoever launched the run owns it from then on. A failure is shown with a retry that calls
  /// this again and binds nothing again. It may throw [OnboardingAccessBroadened]: the flow
  /// shows the form for the same folder under the new access, with the policy and start day
  /// chosen, and only an explicit confirmation there binds again and launches.
  final Future<void> Function(BackupContinueSubmission submission)?
  startContinue;

  /// Offers a saved, pending Continue again when the flow opens, before anything else: the saved
  /// setup is shown to be confirmed, the library access is read fresh, the person consents to
  /// exactly what was saved, and only then [prepareContinue] and [startContinue] run, with that
  /// folder, policy and start day. A saved setup that is gone or finished is the ordinary flow;
  /// one that cannot be read, is another household's or no longer matches is never replaced by a
  /// new device. Null where there is nothing to look for.
  final PhotosBackupPendingPorts? pending;
}

/// Thrown by a port when the library now shows more than the person confirmed: they chose with
/// only selected items in view, and everything is readable now. Nothing was registered or started
/// by the call that threw it. The flow does not carry on under the broader grant on its own: it
/// says what changed, and the person confirms again (before registration) or starts the first run
/// (after it) knowing [access].
final class OnboardingAccessBroadened implements Exception {
  /// The library reads as [access] now.
  const OnboardingAccessBroadened(this.access);

  /// What the app may read now.
  final BackupAccess access;

  @override
  String toString() => 'OnboardingAccessBroadened';
}

/// How the person left the flow.
enum BackupOnboardingOutcome {
  /// The device was registered and its first backup started.
  setUp,

  /// The person chose not to set backup up now; nothing was registered, counted or scanned. Never
  /// the outcome of leaving a Continue whose setup was saved: that is [continuePending].
  skipped,

  /// The device was registered but its first backup did not start, and the person left.
  registeredNotStarted,

  /// The device was bound to the earlier folder the person chose, and its setup is pending: the
  /// ledger still has to be reconciled with that folder, and no backup was started. Also what
  /// leaving a bound Continue says when its launch failed or access grew before it, and the person
  /// did not go on.
  continuePending,

  /// The device was bound to the earlier folder the person chose and its first run was accepted
  /// for start. The backup itself is not done: it runs on, owned by whoever launched it.
  continueStarted,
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
    this.continuing,
    this.automaticPhone,
    this.albums,
  });

  /// How the setup form names the phone in "Keep backing up automatically", or null where the
  /// choice is not offered (the form then shows no such row).
  final String? automaticPhone;

  /// The phone's albums for [BackupSetupAlbums], or null where the choice of albums is not
  /// offered.
  final BackupSetupAlbums Function(AccountScope scope)? albums;

  /// Continue an earlier backup, or null where there is none to offer: the flow then has no
  /// choice step and is the one of a new device.
  final PhotosBackupContinuePorts? continuing;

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
  /// starting the run is retried. It may throw [OnboardingAccessBroadened]: nothing was
  /// registered, and the flow asks the person to confirm again under the broader access.
  final Future<void> Function(BackupOnboardingSubmission submission)
  registerDevice;

  /// Starts the first backup run of the registered device. It completes when a run has been
  /// accepted for start, not when it has finished: the flow waits for it to leave setup, so a
  /// launch failure is thrown for a retry (which registers nothing again), and a long upload must
  /// not hold the flow. Whoever starts the run owns it and its errors from then on. It may throw
  /// [OnboardingAccessBroadened]; the flow then offers the start with that access, to be pressed
  /// by the person, and never registers again.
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

/// A saved, pending Continue is being looked for, shown or (after a refusal) shown again with
/// [notice].
final class _Pending extends _Step {
  const _Pending({this.notice, this.afterRefusal = false});
  final String? notice;

  /// The person was already resuming and the saved setup was refused: should nothing be pending
  /// any more, that is said, and the ordinary onboarding does not take its place.
  final bool afterRefusal;
}

/// A setup the person was resuming is gone or finished: nothing was started.
final class _Changed extends _Step {
  const _Changed();
}

final class _ReadFailed extends _Step {
  const _ReadFailed();
}

/// The device is registered with [submission]; its first run is starting, or did not start.
final class _Registered extends _Step {
  const _Registered(this.submission, {required this.failed, this.broadened});
  final BackupOnboardingSubmission submission;

  /// The library showed more than was confirmed when the start was tried: the person starts
  /// with this access, or leaves.
  final BackupAccess? broadened;

  /// The last start failed and none is under way.
  final bool failed;
}

/// A Continue is bound with [submission]; its first run is starting, or did not start.
final class _ContinueStarting extends _Step {
  const _ContinueStarting(this.submission, {required this.failed});
  final BackupContinueSubmission submission;

  /// The last start failed and none is under way.
  final bool failed;
}

final class _Access extends _Step {
  const _Access(
    this.access, {
    this.asking = false,
    this.notice,
    this.picked,
    this.choiceNotice,
    this.pinned = false,
    this.kept,
  });
  final BackupAccess access;

  /// What the person chose on the Continue form that was just left (policy and start day), shown
  /// again for the same folder so a retry does not overwrite the saved setup with defaults.
  final BackupSetupChoice? kept;
  final bool asking;

  /// The setup was saved for [picked]: no other folder can be chosen, so the way back is gone.
  final bool pinned;

  /// What the person chose between a new device and an earlier folder, or null while they have
  /// not (the choice step, when there is one).
  final ExistingFolderChoice? picked;

  /// Said above the choice: why the person is choosing again.
  final String? choiceNotice;

  /// Said above the form: why it starts over.
  final String? notice;
}

class _PhotosBackupOnboardingState extends State<PhotosBackupOnboarding> {
  _Step _step = const _Reading();
  var _epoch = 0;

  /// Changes when the form must start over (new fields, a new count) under a new access.
  var _formGeneration = 0;
  var _finished = false;
  var _openingSettings = false;
  var _settingsFailed = false;

  /// The saved, pending Continue the person confirmed after a restart: set once they did, until
  /// the flow is left or starts over. While it is set the flow is the resume of that exact
  /// setup, never the choice or the form.
  PendingContinueConfirmation? _resuming;

  /// The existing prepare ran for [_resuming] and rewrote the saved setup with a later
  /// confirmation time: that rewrite is ours and is not a change.
  var _prepared = false;

  /// The saved setup was made without anyone being asked about "Keep backing up automatically"
  /// (nothing saved, or it cannot be told): the consent asks, with [_automaticOn] preselected as in
  /// a new setup. When a choice is saved, on or off, the consent never touches it.
  var _askAutomatic = false;
  var _automaticOn = true;

  @override
  void initState() {
    super.initState();
    _begin();
  }

  /// Starts the flow: the saved pending Continue first when it can be looked for, otherwise the
  /// access.
  void _begin() {
    _asked = false;
    _resuming = null;
    _prepared = false;
    _askAutomatic = false;
    _automaticOn = true;
    if (widget.ports.continuing?.pending != null) {
      _epoch++;
      _step = const _Pending();
    } else {
      _read();
    }
  }

  @override
  void didUpdateWidget(PhotosBackupOnboarding old) {
    super.didUpdateWidget(old);
    if (old.scope != widget.scope ||
        old.ports.continuing?.session != widget.ports.continuing?.session ||
        (old.ports.continuing?.pending == null) !=
            (widget.ports.continuing?.pending == null)) {
      _finished = false;
      _begin();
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

  // Whether the system was asked in this flow and answered.
  var _asked = false;

  // Android has no "never asked": access that was never requested reads as denied. So while
  // it is off the person is asked first; a request that comes back denied, at once when it
  // was refused for good, leaves the settings.
  LibraryAccess _offered(LibraryAccess media) =>
      defaultTargetPlatform == TargetPlatform.android &&
          media == LibraryAccess.denied &&
          !_asked
      ? LibraryAccess.notDetermined
      : media;

  Future<void> _ask() async {
    if (_finished) return;
    final current = _step;
    if (current is! _Access || current.asking) return;
    final epoch = ++_epoch;
    setState(() => _step = _Access(current.access, asking: true));
    await _answer(epoch, () async {
      final granted = await widget.ports.requestAccess(widget.scope);
      _asked = true;
      return granted;
    });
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
    final step = _step;
    // Once registered or bound, skipping would claim nothing was.
    if (step is _Registered || step is _ContinueStarting) return;
    // A saved Continue the person is resuming (or was shown) stays pending whatever they leave.
    if (_resuming != null || step is _Pending) {
      _finish(BackupOnboardingOutcome.continuePending);
      return;
    }
    // A form shown again for a Continue whose setup was saved (pinned) is leaving a bound device:
    // it stays pending for that folder, so the outcome says so instead of "nothing was done".
    _finish(
      step is _Access && step.pinned
          ? BackupOnboardingOutcome.continuePending
          : BackupOnboardingOutcome.skipped,
    );
  }

  /// Registers the device. A failure goes back to the form, which stays editable; once it is
  /// registered the form is gone and only the start of the run is left to do, with exactly what
  /// was confirmed.
  Future<void> _submit(BackupSetupChoice choice, BackupAccess access) async {
    if (_finished || _step is _Registered || _step is _ContinueStarting) return;
    final submission = BackupOnboardingSubmission(
      scope: widget.scope,
      choice: choice,
      access: access,
    );
    final epoch = _epoch;
    try {
      await widget.ports.registerDevice(submission);
    } on OnboardingAccessBroadened catch (broadened) {
      // The person confirmed what they saw; more is readable now. Nothing was registered: show
      // the form again for the new access, so that pressing "Set up" is a new confirmation.
      if (!mounted || epoch != _epoch || _finished) return;
      setState(() {
        _formGeneration++;
        _step = _Access(
          broadened.access,
          picked: switch (_step) {
            _Access(picked: final SetUpAsNew kept) => kept,
            _ => const SetUpAsNew(),
          },
          kept: submission.choice,
          notice:
              'What Stube Photos may read changed while you were setting up, so '
              'please check the settings again.',
        );
      });
      return;
    }
    if (!mounted || epoch != _epoch) return;
    setState(() => _step = _Registered(submission, failed: false));
    unawaited(_start(submission, epoch));
  }

  /// Continues the earlier folder the person chose. Nothing is registered and no run is started:
  /// the device is bound to that folder and its setup stays pending. A failure goes back to the
  /// form (still editable, still that folder); a folder that cannot be continued any more goes
  /// back to the choice and keeps no target.
  Future<void> _submitContinue(
    ExistingDeviceFolder folder,
    BackupSetupChoice choice,
    BackupAccess access,
  ) async {
    final continuing = widget.ports.continuing;
    if (_finished ||
        _step is _Registered ||
        _step is _ContinueStarting ||
        continuing == null) {
      return;
    }
    final resumed = _resuming != null;
    final wasPinned = switch (_step) {
      _Access(:final pinned) => pinned,
      _ => false,
    };
    final submission = BackupContinueSubmission(
      scope: widget.scope,
      folder: folder,
      choice: BackupSetupChoice(
        deviceName: folder.name,
        policy: choice.policy,
        since: choice.since,
        automatic: choice.automatic,
        albums: choice.albums,
        sharedAlbums: choice.sharedAlbums,
      ),
      access: access,
    );
    final epoch = _epoch;
    try {
      await continuing.prepareContinue(submission);
    } on OnboardingAccessBroadened catch (broadened) {
      if (!mounted || epoch != _epoch || _finished) return;
      setState(() {
        _formGeneration++;
        _step = _Access(
          broadened.access,
          picked: ContinueExistingFolder(folder),
          pinned: wasPinned,
          kept: submission.choice,
          notice:
              'What Stube Photos may read changed while you were setting up, so '
              'please check the settings again.',
        );
      });
      return;
    } on OnboardingContinuePinned {
      if (!mounted || epoch != _epoch || _finished) return;
      setState(() {
        _formGeneration++;
        _step = _Access(
          access,
          picked: ContinueExistingFolder(folder),
          pinned: true,
          kept: submission.choice,
          notice:
              '“${folder.name}” cannot be continued right now: it changed, '
              'is shared or could not be checked. Your setup is saved for it, '
              'so try again when it is back.',
        );
      });
      return;
    } on OnboardingContinueFolderGone {
      if (!mounted || epoch != _epoch || _finished) return;
      if (resumed) {
        // The setup is saved for this folder: it stays, nothing else is offered.
        setState(() {
          _formGeneration++;
          _step = _Access(
            access,
            notice:
                '“${folder.name}” cannot be continued right now: it changed, '
                'is shared or could not be checked. Your setup is saved for '
                'it, so try again when it is back.',
          );
        });
        return;
      }
      setState(() {
        _formGeneration++;
        _step = _Access(
          access,
          choiceNotice:
              'That folder changed or can no longer be continued, so nothing '
              'was set up. Choose again.',
        );
      });
      return;
    }
    if (!mounted || epoch != _epoch) return;
    if (resumed) _prepared = true;
    if (continuing.startContinue == null) {
      _finish(BackupOnboardingOutcome.continuePending);
      return;
    }
    setState(() => _step = _ContinueStarting(submission, failed: false));
    unawaited(_startContinue(continuing, submission, epoch));
  }

  /// Launches the bound Continue with exactly what was bound. A failure leaves it bound and
  /// offers the launch again; broader access sends the person back to the form of the same
  /// folder, whose submit binds under the new access and launches again. An answer of an earlier
  /// epoch, a disposed flow or another account or session is dropped.
  Future<void> _startContinue(
    PhotosBackupContinuePorts continuing,
    BackupContinueSubmission submission,
    int epoch,
  ) async {
    var started = true;
    BackupAccess? broadened;
    try {
      await continuing.startContinue!(submission);
    } on OnboardingAccessBroadened catch (e) {
      started = false;
      broadened = e.access;
    } on Object {
      started = false;
    }
    if (!mounted || epoch != _epoch) return;
    if (started) {
      _finish(BackupOnboardingOutcome.continueStarted);
    } else if (broadened != null) {
      setState(() {
        _formGeneration++;
        _step = _Access(
          broadened!,
          picked: ContinueExistingFolder(submission.folder),
          pinned: true,
          kept: submission.choice,
          notice:
              'What Stube Photos may read changed before your backup started, so '
              'please check the settings again.',
        );
      });
    } else {
      setState(() => _step = _ContinueStarting(submission, failed: true));
    }
  }

  /// Nothing is pending after all (no saved setup, or a finished one): the ordinary flow.
  void _pendingNothing() {
    final step = _step;
    if (_finished || step is! _Pending) return;
    if (step.afterRefusal) {
      setState(() => _step = const _Changed());
      return;
    }
    setState(_read);
  }

  /// Looks for the saved setup again after it was told gone; still never the ordinary flow.
  void _lookAgain() {
    if (_finished || _step is! _Changed) return;
    setState(() {
      _formGeneration++;
      _step = const _Pending(afterRefusal: true);
    });
  }

  /// The person confirmed the saved setup after the restart: the library access is read fresh
  /// and asked for if need be, then the consent follows. Nothing is bound.
  Future<void> _pendingConfirmed(PendingContinueConfirmation confirmed) async {
    if (_finished || _step is! _Pending) return;
    final epoch = _epoch;
    final ask = await _automaticUnasked();
    if (!mounted || epoch != _epoch || _finished || _step is! _Pending) return;
    setState(() {
      _resuming = confirmed;
      _askAutomatic = ask;
      _automaticOn = true;
      _read();
    });
  }

  /// Whether the person was never asked about "Keep backing up automatically" for this account:
  /// only where it is offered at all, and also when the saved choice cannot be read.
  Future<bool> _automaticUnasked() async {
    if (widget.ports.automaticPhone == null) return false;
    final read = widget.ports.continuing?.pending?.automaticChoice;
    if (read == null) return true;
    try {
      return await read() == null;
    } on Object {
      return true;
    }
  }

  /// The resumed setup is no longer what the person confirmed: nothing was bound, and the saved
  /// setup is shown again for a new confirmation (never replaced by a new device).
  void _resumeRefused() {
    setState(() {
      _resuming = null;
      _prepared = false;
      _askAutomatic = false;
      _formGeneration++;
      _step = const _Pending(
        afterRefusal: true,
        notice:
            'Your saved backup changed or could not be checked while you were '
            'deciding, so nothing was started. Please look at it again.',
      );
    });
  }

  /// Whether what the person confirmed still covers what can be read now: they are asked a
  /// second time only when more of the library has become readable.
  bool _stillCovers(PendingContinueConfirmation confirmed, BackupAccess now) =>
      switch (confirmed.setup.confirmedAccess) {
        null => false,
        final then =>
          then.media != LibraryAccess.limited ||
              now.media != LibraryAccess.full,
      };

  bool _resumeStill(int epoch) =>
      mounted && epoch == _epoch && !_finished && _resuming != null;

  /// The consent was given: the saved setup, the session and the household are looked at again
  /// and, only if all of it is still what the person confirmed, the existing prepare and start
  /// path runs with the exact saved folder, policy and start day under [access]. A failure of
  /// that path is thrown to the consent, which says so and can press again.
  Future<void> _launchResumed(BackupAccess access) async {
    final confirmed = _resuming;
    final pending = widget.ports.continuing?.pending;
    if (confirmed == null || pending == null) return;
    if (_step is! _Access) return;
    final epoch = _epoch;
    // The household first, the saved setup last: whatever is slow is behind us when the record
    // is looked at, so it is looked at as close to the handoff as the ports allow.
    String? household;
    try {
      household = await pending.currentHousehold();
    } on Object {
      household = null;
    }
    if (!_resumeStill(epoch)) return;
    // The saved household is never blank (the saved setup was read as one), so an unknown or
    // blank answer is a mismatch too.
    if (household != confirmed.household) return _resumeRefused();
    PendingContinueRead saved;
    try {
      saved = await pending.read(widget.scope);
    } on Object {
      saved = const PendingContinueUnreadable();
    }
    if (!_resumeStill(epoch)) return;
    if (!pending.isCurrent() || saved is! PendingContinueFound) {
      return _resumeRefused();
    }
    final setup = saved.setup;
    var consent = confirmed;
    if (!setup.matches(confirmed.setup)) {
      // Only our own earlier preparation rewrites it, with a later confirmation time.
      if (!_prepared || !isRepreparedSetup(confirmed.setup, setup)) {
        return _resumeRefused();
      }
      consent = PendingContinueConfirmation(
        scope: confirmed.scope,
        setup: setup,
      );
      _resuming = consent;
    }
    await _submitContinue(
      consent.folder,
      BackupSetupChoice(
        deviceName: consent.choice.deviceName,
        policy: consent.choice.policy,
        since: consent.choice.since,
        albums: consent.choice.albums,
        sharedAlbums: consent.choice.sharedAlbums,
        automatic: _askAutomatic ? _automaticOn : null,
      ),
      access,
    );
  }

  void _startContinueAgain() {
    final step = _step;
    final continuing = widget.ports.continuing;
    if (_finished ||
        step is! _ContinueStarting ||
        !step.failed ||
        continuing?.startContinue == null) {
      return;
    }
    setState(() => _step = _ContinueStarting(step.submission, failed: false));
    unawaited(_startContinue(continuing!, step.submission, _epoch));
  }

  /// The person chose on the choice step: a folder to continue, or a new device.
  void _picked(ExistingFolderChoice choice) {
    final step = _step;
    if (_finished || step is! _Access) return;
    setState(
      () => _step = _Access(step.access, picked: choice, kept: step.kept),
    );
  }

  /// Back to the choice, which looks again; nothing stays selected there, and what was set
  /// in the form is kept for the next one.
  void _chooseAgain(BackupSetupChoice kept) {
    final step = _step;
    if (_finished || step is! _Access) return;
    setState(() {
      _formGeneration++;
      _step = _Access(step.access, kept: kept);
    });
  }

  /// Starts again after a failure, or with the broader access the person was just told about.
  void _startAgain() {
    final step = _step;
    if (_finished || step is! _Registered || !step.failed) return;
    final submission = switch (step.broadened) {
      final access? => BackupOnboardingSubmission(
        scope: step.submission.scope,
        choice: step.submission.choice,
        access: access,
      ),
      null => step.submission,
    };
    setState(() => _step = _Registered(submission, failed: false));
    unawaited(_start(submission, _epoch));
  }

  Future<void> _start(BackupOnboardingSubmission submission, int epoch) async {
    var started = true;
    BackupAccess? broadened;
    try {
      await widget.ports.startFirstRun(submission);
    } on OnboardingAccessBroadened catch (e) {
      started = false;
      broadened = e.access;
    } on Object {
      started = false;
    }
    if (!mounted || epoch != _epoch) return;
    if (started) {
      _finish(BackupOnboardingOutcome.setUp);
    } else {
      setState(
        () =>
            _step = _Registered(submission, failed: true, broadened: broadened),
      );
    }
  }

  void _leave() {
    final step = _step;
    if (step is _Registered && step.failed) {
      _finish(BackupOnboardingOutcome.registeredNotStarted);
    } else if (step is _ContinueStarting && step.failed) {
      // Bound to the earlier folder, nothing started: the setup stays pending.
      _finish(BackupOnboardingOutcome.continuePending);
    }
  }

  @override
  Widget build(BuildContext context) => switch (_step) {
    _Pending(:final notice) => PhotosPendingContinue(
      key: ValueKey(('pending', _formGeneration)),
      scope: widget.scope,
      session: widget.ports.continuing!.session,
      read: () => widget.ports.continuing!.pending!.read(widget.scope),
      currentHousehold: widget.ports.continuing!.pending!.currentHousehold,
      isCurrent: widget.ports.continuing!.pending!.isCurrent,
      onConfirmed: _pendingConfirmed,
      onLeave: () => _finish(BackupOnboardingOutcome.continuePending),
      onNothing: _pendingNothing,
      notice: notice,
      now: widget.now,
    ),
    _Changed() => _Choice(
      body: const StubeMessageBlock.error(
        message:
            'Your saved backup is not there any more or was already '
            'finished, so nothing was started.',
      ),
      primary: (
        'photos-backup-onboarding-changed-again',
        'Look again',
        _lookAgain,
      ),
      exit: (
        'photos-backup-onboarding-changed-leave',
        'Leave',
        () => _finish(BackupOnboardingOutcome.skipped),
      ),
    ),
    _Reading() => const StubeLoading(
      label: 'Checking access to your photos and videos',
    ),
    _ReadFailed() => _Choice(
      body: const StubeMessageBlock.error(
        message: 'Access to your photos and videos could not be checked.',
      ),
      primary: ('photos-backup-onboarding-retry', 'Try again', _recheck),
      onSkip: _skip,
    ),
    _Registered(:final submission, :final failed, :final broadened) => _Choice(
      body: switch ((failed, broadened)) {
        (true, final access?) => StubeMessageBlock.error(
          message:
              '“${submission.choice.deviceName}” is set up, but access to your '
              'library changed before its first backup started. '
              '${access.summary} Nothing is being backed up yet.',
        ),
        (true, null) => StubeMessageBlock.error(
          message:
              '“${submission.choice.deviceName}” is set up with the settings '
              'you confirmed, but its first backup did not start. Nothing is '
              'being backed up yet.',
        ),
        (false, _) => const Text('Starting your first backup…'),
      },
      primary: failed
          ? (
              'photos-backup-onboarding-start-again',
              broadened == null ? 'Try again' : 'Back up with this access',
              _startAgain,
            )
          : ('photos-backup-onboarding-start-again', 'Starting…', null),
      exit: (
        'photos-backup-onboarding-leave',
        'Leave without starting',
        failed ? _leave : null,
      ),
    ),
    _ContinueStarting(:final submission, :final failed) => _Choice(
      body: failed
          ? StubeMessageBlock.error(
              message:
                  '“${submission.folder.name}” is continued with the settings '
                  'you confirmed, but its backup did not start. Nothing is '
                  'being backed up yet.',
            )
          : const Text('Starting your backup…'),
      primary: failed
          ? (
              'photos-backup-onboarding-start-again',
              'Try again',
              _startContinueAgain,
            )
          : ('photos-backup-onboarding-start-again', 'Starting…', null),
      exit: (
        'photos-backup-onboarding-leave',
        'Leave without starting',
        failed ? _leave : null,
      ),
    ),
    _Access(
      :final access,
      :final asking,
      :final notice,
      :final picked,
      :final choiceNotice,
      :final pinned,
      :final kept,
    ) =>
      switch (_offered(access.media)) {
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
                StubeMessageBlock.error(
                  message:
                      'The settings could not be opened. Try again, or open '
                      'them from your ${deviceWord()}, then check again.',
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
            if (notice != null || access.selectedOnly || !access.location)
              Padding(
                padding: EdgeInsets.fromLTRB(
                  Theme.of(context).extension<StubeTokens>()!.space6,
                  Theme.of(context).extension<StubeTokens>()!.space4,
                  Theme.of(context).extension<StubeTokens>()!.space6,
                  0,
                ),
                child: StubeMessageBlock.info(
                  message: notice == null
                      ? access.summary
                      : '$notice ${access.summary}',
                ),
              ),
            Expanded(
              child: _resuming != null
                  ? PhotosPendingConsent(
                      key: ValueKey(('consent', _formGeneration)),
                      confirmation: _resuming!,
                      autoStart:
                          !_askAutomatic && _stillCovers(_resuming!, access),
                      automaticPhone: _askAutomatic
                          ? widget.ports.automaticPhone
                          : null,
                      automaticOn: _automaticOn,
                      onAutomaticChanged: (on) =>
                          setState(() => _automaticOn = on),
                      onStart: () => _launchResumed(access),
                      onLeave: _skip,
                    )
                  : switch ((widget.ports.continuing, picked)) {
                      (final continuing?, null) => PhotosExistingFolderChoice(
                        key: ValueKey(('choice', _formGeneration)),
                        scope: widget.scope,
                        session: continuing.session,
                        find: continuing.find,
                        notice: choiceNotice,
                        onChosen: _picked,
                        onSkip: _skip,
                      ),
                      (_, ContinueExistingFolder(:final folder)) =>
                        PhotosBackupSetupForm(
                          key: ValueKey((
                            'continue',
                            _formGeneration,
                            folder.id,
                          )),
                          scope: widget.scope,
                          suggestedDeviceName: folder.name,
                          fixedDeviceName: folder.name,
                          countItems: widget.ports.countItems,
                          albums: widget.ports.albums?.call(widget.scope),
                          onSubmit: (choice) =>
                              _submitContinue(folder, choice, access),
                          onSkip: _skip,
                          onBack: pinned ? null : _chooseAgain,
                          initialChoice: kept,
                          automaticPhone: widget.ports.automaticPhone,
                          now: widget.now,
                        ),
                      (_, final other) => PhotosBackupSetupForm(
                        key: ValueKey(_formGeneration),
                        takenNames: other is SetUpAsNew
                            ? other.takenNames
                            : const [],
                        scope: widget.scope,
                        suggestedDeviceName: widget.ports.suggestedDeviceName(
                          widget.scope,
                        ),
                        countItems: widget.ports.countItems,
                        albums: widget.ports.albums?.call(widget.scope),
                        onSubmit: (choice) => _submit(choice, access),
                        initialChoice: kept,
                        automaticPhone: widget.ports.automaticPhone,
                        onSkip: _skip,
                        now: widget.now,
                      ),
                    },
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
        Text('Back up your photos and videos', style: text.headlineSmall),
        SizedBox(height: tokens.space4),
        Text(
          'Stube Photos reads your photos and videos to back them up to Stube. '
          'Your ${deviceWord()} will ask for access first. You can share only '
          'some photos and videos instead, and then only those are backed up. '
          'Stube Photos never changes or deletes them.',
        ),
        if (defaultTargetPlatform == TargetPlatform.android) ...<Widget>[
          SizedBox(height: tokens.space2),
          const Text(
            'Android may also ask whether Stube Photos may see where photos were '
            'taken. Please allow it: without it, only your videos are backed '
            'up and your photos wait.',
          ),
        ],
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
