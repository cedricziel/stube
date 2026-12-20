import 'dart:async';

import 'package:material_ui/material_ui.dart';
import 'package:stube_ui/stube_ui.dart';

import 'backup/account_scope.dart';
import 'backup/backup_policy.dart';
import 'backup/backup_registration.dart';
import 'backup/existing_device_folders.dart';
import 'backup/pending_continue.dart';
import 'photos_backup_setup_form.dart' show BackupSetupChoice;

/// What the person re-confirmed on [PhotosPendingContinue]: the pending Continue exactly as it
/// was saved, checked again just before this was handed back.
///
/// It is a confirmation and nothing more: nothing is bound, registered, started or finished.
/// Whoever acts on it reads the folder again by [folder] id, never by name.
final class PendingContinueConfirmation {
  /// The confirmation of [setup] for [scope].
  PendingContinueConfirmation({required this.scope, required this.setup})
    : folder = setup.continueFolder!,
      choice = BackupSetupChoice(
        deviceName: setup.deviceName,
        policy: setup.policy,
        since: setup.since,
      ),
      household = setup.household;

  /// The account.
  final AccountScope scope;

  /// The saved record that was confirmed.
  final BackupSetup setup;

  /// The folder, by its Files id and its name.
  final ExistingDeviceFolder folder;

  /// The folder's name as the device name, the saved policy and the saved start day.
  final BackupSetupChoice choice;

  /// The household the folder was chosen in, and that the session still is in.
  final String household;
}

/// A backup that was being continued and not finished, offered again after the app restarted
/// (mobile-apps 17.2).
///
/// It reads the saved record through the injected [read] and shows exactly what is saved: the
/// folder's name and its Files id, the network, power and video choices and the start day. It
/// asks the person to confirm it again, in words, and nothing happens by itself: the saved
/// choices are not applied, access is not reused, no other folder or new device is offered, and
/// nothing is registered, bound, deleted or started. Leaving keeps the record pending.
///
/// **Guards.** Before anything is shown, [isCurrent] must hold and the household [currentHousehold]
/// names must be the saved one, neither blank. Pressing "Continue this backup" reads the record
/// again and hands the choice back only if it still [BackupSetup.matches] what was shown, the
/// session is still current and the household still the same; otherwise it says so and offers
/// another look. A replaced [session] or [scope] starts over and drops every answer still out; a
/// second press, or a press while the check is out, does nothing.
///
/// [onConfirmed] or [onLeave] is called once; [onNothing] once when there is nothing pending (no
/// record, a finished one or a new device's), and then nothing is shown.
class PhotosPendingContinue extends StatefulWidget {
  /// The pending Continue of [scope], over [read].
  const PhotosPendingContinue({
    required this.scope,
    required this.session,
    required this.read,
    required this.currentHousehold,
    required this.isCurrent,
    required this.onConfirmed,
    required this.onLeave,
    required this.onNothing,
    this.now = DateTime.now,
    this.notice,
    super.key,
  });

  /// The account.
  final AccountScope scope;

  /// The signed-in session, by identity (`==`). A new value starts over.
  final Object session;

  /// Reads the saved record. A thrown error counts as unreadable.
  final Future<PendingContinueRead> Function() read;

  /// The household the session is in now, or `null` when it cannot be told. A thrown error
  /// counts as `null`.
  final Future<String?> Function() currentHousehold;

  /// Whether the session is still the active one.
  final bool Function() isCurrent;

  /// The person confirmed.
  final void Function(PendingContinueConfirmation confirmation) onConfirmed;

  /// The person left; the record stays pending.
  final VoidCallback onLeave;

  /// Nothing is pending.
  final VoidCallback onNothing;

  /// The current time, for the start day's words.
  final DateTime Function() now;

  /// Said above the saved setup: why it is shown again.
  final String? notice;

  @override
  State<PhotosPendingContinue> createState() => _PhotosPendingContinueState();
}

sealed class _View {
  const _View();
}

final class _Looking extends _View {
  const _Looking();
}

final class _Nothing extends _View {
  const _Nothing();
}

final class _Problem extends _View {
  const _Problem(this.words);
  final String words;
}

final class _Showing extends _View {
  const _Showing(this.setup, {this.checking = false});
  final BackupSetup setup;
  final bool checking;
}

class _PhotosPendingContinueState extends State<PhotosPendingContinue> {
  _View _view = const _Looking();
  var _epoch = 0;
  var _done = false;

  @override
  void initState() {
    super.initState();
    _look();
  }

  @override
  void didUpdateWidget(PhotosPendingContinue old) {
    super.didUpdateWidget(old);
    if (old.scope != widget.scope || old.session != widget.session) {
      _done = false;
      _look();
    }
  }

  void _look() {
    final epoch = ++_epoch;
    _view = const _Looking();
    unawaited(_ask(epoch));
  }

  Future<PendingContinueRead> _readNow() async {
    try {
      return await widget.read();
    } on Object {
      return const PendingContinueUnreadable();
    }
  }

  Future<String?> _householdNow() async {
    try {
      final household = await widget.currentHousehold();
      return household == null || household.trim().isEmpty ? null : household;
    } on Object {
      return null;
    }
  }

  Future<void> _ask(int epoch) async {
    final read = await _readNow();
    if (!mounted || epoch != _epoch) return;
    if (!widget.isCurrent()) {
      setState(() => _view = const _Problem(_sessionWords));
      return;
    }
    switch (read) {
      case NoPendingContinue():
        setState(() => _view = const _Nothing());
        _done = true;
        widget.onNothing();
        return;
      case PendingContinueUnreadable():
        setState(() => _view = const _Problem(_unreadableWords));
        return;
      case PendingContinueFound(:final setup):
        final household = await _householdNow();
        if (!mounted || epoch != _epoch) return;
        if (!widget.isCurrent()) {
          setState(() => _view = const _Problem(_sessionWords));
          return;
        }
        if (household == null) {
          setState(() => _view = const _Problem(_householdUnknownWords));
          return;
        }
        if (household != setup.household) {
          setState(() => _view = const _Problem(_householdChangedWords));
          return;
        }
        setState(() => _view = _Showing(setup));
    }
  }

  void _retry() {
    if (_done || _view is _Looking || _view is _Showing) return;
    setState(_look);
  }

  void _leave(int look) {
    if (_done || look != _epoch) return;
    _done = true;
    _epoch++;
    widget.onLeave();
  }

  Future<void> _confirm(int look) async {
    final shown = _view;
    if (_done || look != _epoch || shown is! _Showing || shown.checking) return;
    final setup = shown.setup;
    setState(() => _view = _Showing(setup, checking: true));
    final read = await _readNow();
    if (!_stillAsked(look)) return;
    if (!widget.isCurrent()) {
      return setState(() => _view = const _Problem(_sessionWords));
    }
    if (read is PendingContinueUnreadable) {
      return setState(() => _view = const _Problem(_unreadableWords));
    }
    if (read is! PendingContinueFound || !read.setup.matches(setup)) {
      return setState(() => _view = const _Problem(_changedWords));
    }
    final household = await _householdNow();
    if (!_stillAsked(look)) return;
    if (!widget.isCurrent()) {
      return setState(() => _view = const _Problem(_sessionWords));
    }
    if (household == null) {
      return setState(() => _view = const _Problem(_householdUnknownWords));
    }
    if (household != setup.household) {
      return setState(() => _view = const _Problem(_householdChangedWords));
    }
    _done = true;
    _epoch++;
    widget.onConfirmed(
      PendingContinueConfirmation(scope: widget.scope, setup: setup),
    );
  }

  /// Whether the question [look] belongs to is still the one on screen: not left, not replaced
  /// and not disposed.
  bool _stillAsked(int look) => mounted && look == _epoch && !_done;

  @override
  Widget build(BuildContext context) {
    final tokens = Theme.of(context).extension<StubeTokens>()!;
    final text = Theme.of(context).textTheme;
    final look = _epoch;
    final leave = TextButton(
      key: const ValueKey('photos-pending-continue-leave'),
      onPressed: () => _leave(look),
      child: const Text('Not now'),
    );
    return switch (_view) {
      _Nothing() => const SizedBox.shrink(),
      _Looking() => StubeActionPage(
        body: const StubeLoading(label: 'Looking for your saved backup'),
        actions: <Widget>[leave],
      ),
      _Problem(:final words) => StubeActionPage(
        body: StubeMessageBlock.error(message: words),
        actions: <Widget>[
          FilledButton(
            key: const ValueKey('photos-pending-continue-retry'),
            onPressed: _retry,
            child: const Text('Try again'),
          ),
          leave,
        ],
      ),
      _Showing(:final setup, :final checking) => StubeActionPage(
        body: Column(
          crossAxisAlignment: CrossAxisAlignment.stretch,
          children: <Widget>[
            if (widget.notice case final notice?) ...<Widget>[
              StubeMessageBlock.info(message: notice),
              SizedBox(height: tokens.space4),
            ],
            Text('Finish continuing this backup?', style: text.headlineSmall),
            SizedBox(height: tokens.space4),
            const Text(
              'You started continuing an earlier backup and it was not '
              'finished. Nothing runs until you confirm it again. Your choices '
              'were saved as shown here.',
            ),
            SizedBox(height: tokens.space4),
            Text('Folder', style: text.bodySmall),
            Text(
              'Photos/${setup.continueFolder!.name}',
              key: const ValueKey('photos-pending-continue-name'),
              style: text.bodyLarge,
            ),
            Text(
              setup.continueFolder!.id,
              key: const ValueKey('photos-pending-continue-id'),
              style: text.bodySmall,
            ),
            SizedBox(height: tokens.space4),
            for (final line in pendingContinueLines(setup.policy, setup.since))
              Text(line),
          ],
        ),
        actions: <Widget>[
          FilledButton(
            key: const ValueKey('photos-pending-continue-confirm'),
            onPressed: checking ? null : () => unawaited(_confirm(look)),
            child: Text(checking ? 'Checking…' : 'Continue this backup'),
          ),
          leave,
        ],
      ),
    };
  }
}

const _unreadableWords =
    'Your saved backup setup could not be read. Nothing was changed. '
    'Try again.';
const _sessionWords =
    'Your account changed while your saved backup was being checked. Try again.';
const _householdUnknownWords =
    'Your saved backup could not be checked: your household could not be '
    'told. Try again.';
const _householdChangedWords =
    'Your saved backup belongs to another household than the one you are in '
    'now, so it cannot be continued here.';
const _changedWords =
    'Your saved backup changed while it was being checked. Nothing was '
    'confirmed. Try again.';

const _months = [
  'Jan', 'Feb', 'Mar', 'Apr', 'May', 'Jun', //
  'Jul', 'Aug', 'Sep', 'Oct', 'Nov', 'Dec', //
];

/// The saved choices in words, one per line: network, battery saver, charging, videos and the
/// start day. The same words wherever a saved setup is shown.
List<String> pendingContinueLines(BackupPolicy policy, DateTime? since) =>
    <String>[
      switch (policy.cellular) {
        CellularUse.never => 'Network: Wi-Fi only',
        CellularUse.photos => 'Network: Wi-Fi and mobile data for photos',
        CellularUse.photosAndVideos =>
          'Network: Wi-Fi and mobile data for photos and videos',
      },
      'Pause on battery saver: ${policy.pauseOnBatterySaver ? 'yes' : 'no'}',
      'Only while charging: ${policy.onlyWhileCharging ? 'yes' : 'no'}',
      'Videos: ${policy.includeVideos ? 'included' : 'left out'}',
      if (since == null)
        'Back up from: all time'
      else
        'Back up from: ${since.day} ${_months[since.month - 1]} ${since.year}',
    ];
