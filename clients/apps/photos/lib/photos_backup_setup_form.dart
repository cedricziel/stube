import 'dart:async';

import 'package:material_ui/material_ui.dart';
import 'package:stube_ui/stube_ui.dart';

import 'backup/account_scope.dart';
import 'backup/backup_policy.dart';
import 'backup/backup_registration.dart';
import 'backup/device_folder_name.dart';
import 'device_word.dart';
import 'photos_backup_album_choice.dart';
import 'photos_backup_network_choice.dart';

/// What the setup form asks its caller to count (mobile-apps 17.1): the items a backup of
/// [scope] would cover, from [since] on.
final class BackupSetupCountRequest {
  /// A question about [scope], from [since] (null: all time), with or without videos.
  const BackupSetupCountRequest({
    required this.scope,
    required this.since,
    required this.includeVideos,
    this.albums,
    this.sharedAlbums,
  });

  /// The account the count is for. A reply for another scope is never shown.
  final AccountScope scope;

  /// The start of the range, the beginning of a local day, or null for the whole library.
  final DateTime? since;

  /// Whether videos count.
  final bool includeVideos;

  /// The ids of the picked albums, or null for all photos.
  final Set<String>? albums;

  /// The ids of the ticked iCloud Shared Albums, or null for none.
  final Set<String>? sharedAlbums;
}

/// What the person confirmed in the setup form.
final class BackupSetupChoice {
  /// A confirmed choice.
  const BackupSetupChoice({
    required this.deviceName,
    required this.policy,
    required this.since,
    this.automatic,
    this.albums,
    this.sharedAlbums,
  });

  /// The device folder name, trimmed: the backup goes to `Photos/<deviceName>`.
  final String deviceName;

  /// The network, power and video policy.
  final BackupPolicy policy;

  /// Back up from this local day on, or null for all time.
  final DateTime? since;

  /// Whether the person keeps "Keep backing up automatically" on (mobile-apps 16.4, A34), or null
  /// when nobody was asked here: the choice already saved stays as it is, on or off, and none
  /// is made for the person. The form asks only when it is given an `automaticPhone`.
  final bool? automatic;

  /// The ids of the picked albums, or null for all photos.
  final Set<String>? albums;

  /// The ids of the ticked iCloud Shared Albums, or null for none.
  final Set<String>? sharedAlbums;
}

/// How many items a backup would cover, asked of the caller; a failure is "could not be counted".
typedef BackupSetupCounter = Future<int> Function(
  BackupSetupCountRequest request,
);

/// The setup form of a new backup device (mobile-apps 17.1, D6, D7): the device folder name the
/// person confirms, what to back up (all photos or selected albums, A36), the policy (defaults
/// of D7), where the backup starts and how many items that
/// is, and a way to skip.
///
/// It reads nothing and writes nothing: the caller supplies [countItems] and [onSubmit].
/// [countItems] is null while Photos may not read the library, and then nothing is asked and no
/// number is shown. Counts arrive later; one that answers a question since replaced (another date,
/// the videos setting, another account) is dropped. A submit runs once: the form stays locked while
/// it is under way and after it succeeded. A change of [scope] starts the form over, with the
/// defaults and [suggestedDeviceName], and ignores what the previous account's calls answer.
///
/// With [fixedDeviceName] the form continues an earlier backup instead (mobile-apps 17.2): the
/// folder was chosen on its own screen, so its name is shown and cannot be edited, the policy and
/// start day are asked as always, and the submitted choice carries that name. A different
/// [fixedDeviceName] starts the form over; [onBack] (when given) returns to that choice with what
/// is set in the form, and is off while a submit is under way.
///
/// It is a page body: put it under a `Scaffold`.
class PhotosBackupSetupForm extends StatefulWidget {
  /// Creates the form for [scope].
  const PhotosBackupSetupForm({
    required this.scope,
    required this.suggestedDeviceName,
    required this.countItems,
    required this.onSubmit,
    required this.onSkip,
    this.now = DateTime.now,
    this.fixedDeviceName,
    this.onBack,
    this.initialChoice,
    this.takenNames = const [],
    this.automaticPhone,
    this.albums,
    super.key,
  });

  /// How the phone is named in the words of "Keep backing up automatically", or null to not offer
  /// the choice: the row is then not shown and nothing is asked of the system.
  final String? automaticPhone;

  /// The policy and start day to show instead of the defaults, or null for the defaults. Its
  /// device name is ignored. It is for a form shown again for the same folder, so that what the
  /// person chose is not lost; a start day is kept exactly, even when it is no longer today.
  final BackupSetupChoice? initialChoice;

  /// Names of backup folders already on the server: the suggestion is numbered past them.
  final List<String> takenNames;

  /// The phone's albums, or null where there is no choice of albums to offer.
  final BackupSetupAlbums? albums;

  /// The name of the folder being continued, or null for a new device whose name is edited.
  final String? fixedDeviceName;

  /// Goes back to the choice of an earlier folder; null shows no such button.
  final ValueChanged<BackupSetupChoice>? onBack;

  /// The account the device is set up for.
  final AccountScope scope;

  /// The platform's device name to confirm or edit; empty when there is none to offer.
  final String suggestedDeviceName;

  /// Counts the items of a range; null while the library may not be read.
  final BackupSetupCounter? countItems;

  /// Sets the device up as chosen. A throw or a failed future shows "could not be set up".
  final Future<void> Function(BackupSetupChoice choice) onSubmit;

  /// The person leaves without setting backup up.
  final VoidCallback onSkip;

  /// The current time; "today" is its day in the phone's local time zone, so a UTC clock near
  /// midnight still names the person's own day.
  final DateTime Function() now;

  @override
  State<PhotosBackupSetupForm> createState() => _PhotosBackupSetupFormState();
}

/// Where a backup starts. [_fromByDefault] is what a form nobody chose in shows.
enum _From { today, allTime }

const _fromByDefault = _From.allTime;

sealed class _Count {
  const _Count();
}

final class _CountUnavailable extends _Count {
  const _CountUnavailable();
}

final class _Counting extends _Count {
  const _Counting();
}

final class _Counted extends _Count {
  const _Counted(this.items);
  final int items;
}

final class _CountFailed extends _Count {
  const _CountFailed();
}

class _PhotosBackupSetupFormState extends State<PhotosBackupSetupForm> {
  static const _months = [
    'Jan', 'Feb', 'Mar', 'Apr', 'May', 'Jun', //
    'Jul', 'Aug', 'Sep', 'Oct', 'Nov', 'Dec', //
  ];

  final _name = TextEditingController();
  late DateTime _today;
  var _cellular = CellularUse.never;
  var _pauseOnBatterySaver = true;
  var _onlyWhileCharging = false;
  var _includeVideos = true;
  var _automatic = true;
  var _from = _fromByDefault;
  Set<String>? _albums;
  Set<String> _shared = const {};
  DateTime? _keptDay;
  _Count _count = const _CountUnavailable();
  var _countGeneration = 0;
  var _epoch = 0;
  var _submitting = false;
  var _submitted = false;
  var _submitFailed = false;
  String? _nameOnServer;
  final _nameField = GlobalKey();
  final _failure = GlobalKey();

  @override
  void initState() {
    super.initState();
    _start();
  }

  @override
  void didUpdateWidget(PhotosBackupSetupForm old) {
    super.didUpdateWidget(old);
    if (old.scope != widget.scope ||
        old.fixedDeviceName != widget.fixedDeviceName) {
      _epoch++;
      _start();
    } else if ((old.countItems == null) != (widget.countItems == null)) {
      _startCount();
    }
  }

  @override
  void dispose() {
    _name.dispose();
    super.dispose();
  }

  /// Puts the form in its D7 defaults for the current scope and asks for the first count.
  void _start() {
    // The person's day is the phone's local day, whatever zone the clock answers in.
    final now = widget.now().toLocal();
    _today = DateTime(now.year, now.month, now.day);
    _name.text = _freeName(widget.suggestedDeviceName);
    final kept = widget.initialChoice;
    final policy = kept?.policy ?? const BackupPolicy();
    _cellular = policy.cellular;
    _pauseOnBatterySaver = policy.pauseOnBatterySaver;
    _onlyWhileCharging = policy.onlyWhileCharging;
    _includeVideos = policy.includeVideos;
    _automatic = kept?.automatic ?? true;
    _keptDay = kept?.since;
    _albums = widget.albums == null ? null : kept?.albums;
    _shared = widget.albums == null ? const {} : kept?.sharedAlbums ?? const {};
    _from = switch (kept) {
      null => _fromByDefault,
      BackupSetupChoice(since: null) => _From.allTime,
      _ => _From.today,
    };
    _submitting = false;
    _submitted = false;
    _submitFailed = false;
    _nameOnServer = null;
    _startCount();
  }

  /// [suggested], or the first numbered form of it that no known folder is called.
  String _freeName(String suggested) {
    final taken = {for (final name in widget.takenNames) name.toLowerCase()};
    if (suggested.isEmpty || !taken.contains(suggested.toLowerCase())) {
      return suggested;
    }
    var n = 2;
    while (taken.contains('$suggested $n'.toLowerCase())) {
      n++;
    }
    return '$suggested $n';
  }

  DateTime? get _since => _from == _From.today ? (_keptDay ?? _today) : null;

  void _startCount() {
    final generation = ++_countGeneration;
    final count = widget.countItems;
    if (count == null || _noAlbum) {
      _count = const _CountUnavailable();
      return;
    }
    _count = const _Counting();
    final request = BackupSetupCountRequest(
      scope: widget.scope,
      since: _since,
      includeVideos: _includeVideos,
      albums: _albums,
      sharedAlbums: _shared.isEmpty ? null : _shared,
    );
    Future<int> answer;
    try {
      answer = count(request);
    } on Object {
      answer = Future<int>.error(StateError('count failed'));
    }
    answer
        .then<_Count>(_Counted.new, onError: (Object _) => const _CountFailed())
        .then((result) {
          if (!mounted || generation != _countGeneration) return;
          setState(() => _count = result);
        });
  }

  void _recount() => setState(_startCount);

  String? get _trimmedName {
    final name = (widget.fixedDeviceName ?? _name.text).trim();
    return name.isEmpty ? null : name;
  }

  /// Why the trimmed name would be refused as a Files folder name, or null. An empty name has
  /// no message: the action stays off until something is typed.
  String? get _nameProblem {
    if (widget.fixedDeviceName != null) return null;
    final name = _trimmedName;
    if (name == null) return null;
    if (name == _nameOnServer) {
      return 'A folder “$name” is already on Stube. Choose another name.';
    }
    return deviceFolderNameProblem(name);
  }

  bool get _noAlbum => (_albums?.isEmpty ?? false) && _shared.isEmpty;

  bool get _valid => _trimmedName != null && _nameProblem == null && !_noAlbum;

  bool get _locked => _submitting || _submitted;

  String _day(DateTime d) => '${d.day} ${_months[d.month - 1]} ${d.year}';

  BackupSetupChoice _choice(String deviceName) => BackupSetupChoice(
    deviceName: deviceName,
    policy: BackupPolicy(
      cellular: _cellular,
      pauseOnBatterySaver: _pauseOnBatterySaver,
      onlyWhileCharging: _onlyWhileCharging,
      includeVideos: _includeVideos,
    ),
    since: _since,
    automatic: widget.automaticPhone != null ? _automatic : null,
    albums: _albums,
    sharedAlbums: _shared.isEmpty ? null : _shared,
  );

  Future<void> _submit() async {
    if (_locked || !_valid) return;
    final epoch = _epoch;
    setState(() {
      _submitting = true;
      _submitFailed = false;
    });
    var ok = true;
    String? taken;
    final name = _trimmedName!;
    try {
      await widget.onSubmit(_choice(name));
    } on BackupRegistrationFailure catch (failure) {
      ok = false;
      if (failure.problem == BackupRegistrationProblem.folderNameTaken &&
          widget.fixedDeviceName == null) {
        taken = name;
      }
    } on Object {
      ok = false;
    }
    if (!mounted || epoch != _epoch) return;
    setState(() {
      _submitting = false;
      _submitted = ok;
      _nameOnServer = taken;
      _submitFailed = !ok && taken == null;
    });
    // What went wrong may be off the screen, behind the button that was pressed.
    if (ok) return;
    WidgetsBinding.instance.addPostFrameCallback((_) {
      final shown = (taken == null ? _failure : _nameField).currentContext;
      if (shown != null) unawaited(Scrollable.ensureVisible(shown));
    });
  }

  @override
  Widget build(BuildContext context) {
    final tokens = Theme.of(context).extension<StubeTokens>()!;
    final text = Theme.of(context).textTheme;
    final locked = _locked;
    return StubeActionPage(
      body: Column(
        crossAxisAlignment: CrossAxisAlignment.stretch,
        children: <Widget>[
          Text(
            widget.fixedDeviceName == null
                ? 'Set up backup'
                : 'Continue this backup',
            style: text.headlineSmall,
          ),
          SizedBox(height: tokens.space4),
          if (widget.fixedDeviceName case final fixed?) ...<Widget>[
            Text(deviceNameLabel(), style: text.bodySmall),
            Text(fixed, style: text.bodyLarge),
            SizedBox(height: tokens.space2),
            Text(
              'New photos and videos are saved in this folder on Stube, next to '
              'what is already there:',
              style: text.bodySmall,
            ),
            Text('Photos/$fixed', style: text.bodyMedium),
          ] else ...<Widget>[
            KeyedSubtree(
              key: _nameField,
              child: TextField(
                key: const ValueKey('photos-backup-setup-name'),
                controller: _name,
                enabled: !locked,
                textInputAction: TextInputAction.done,
                onChanged: (_) => setState(() {}),
                decoration: InputDecoration(
                  labelText: deviceNameLabel(),
                  errorText: _nameProblem,
                  // The end of the sentence says what to do, at any text size.
                  errorMaxLines: 20,
                ),
              ),
            ),
            if (_valid) ...<Widget>[
              SizedBox(height: tokens.space2),
              Text(
                'Your photos and videos are saved in this folder on Stube:',
                style: text.bodySmall,
              ),
              Text('Photos/${_trimmedName!}', style: text.bodyMedium),
            ],
          ],
          if (widget.albums case final albums?)
            PhotosBackupAlbumChoice(
              key: ValueKey(_epoch),
              albums: albums,
              picked: _albums,
              onChanged: locked
                  ? null
                  : (picked) => setState(() {
                      _albums = picked;
                      _startCount();
                    }),
              sharedPicked: _shared,
              onSharedChanged: (shared) => setState(() {
                _shared = shared;
                _startCount();
              }),
            ),
          RadioGroup<_From>(
            groupValue: _from,
            onChanged: (value) {
              if (locked || value == null || value == _from) return;
              setState(() {
                _from = value;
                _startCount();
              });
            },
            child: StubeSettingsGroup(
              title: 'Back up from',
              children: <Widget>[
                RadioListTile<_From>(
                  key: const ValueKey('photos-backup-setup-from-all'),
                  value: _From.allTime,
                  enabled: !locked,
                  title: const Text('All time'),
                ),
                RadioListTile<_From>(
                  key: const ValueKey('photos-backup-setup-from-today'),
                  value: _From.today,
                  enabled: !locked,
                  title: Text(
                    _keptDay == null || _keptDay == _today
                        ? 'From today (${_day(_today)})'
                        : 'From ${_day(_keptDay!)}',
                  ),
                ),
              ],
            ),
          ),
          Padding(
            padding: EdgeInsets.symmetric(horizontal: tokens.space4),
            child: _noAlbum
                ? const StubeMessageBlock.info(
                    message: 'Pick at least one album.',
                  )
                : _CountLine(
                    count: _count,
                    since: _since,
                    day: _day,
                    onAgain: locked ? null : _recount,
                  ),
          ),
          PhotosBackupNetworkChoice(
            value: _cellular,
            onChanged: locked
                ? null
                : (value) => setState(() => _cellular = value),
          ),
          StubeSettingsGroup(
            title: 'Battery and videos',
            children: <Widget>[
              StubeSwitchTile(
                title: batterySaverSetting(),
                value: _pauseOnBatterySaver,
                onChanged: locked
                    ? null
                    : (v) => setState(() => _pauseOnBatterySaver = v),
              ),
              StubeSwitchTile(
                title: 'Only while charging',
                value: _onlyWhileCharging,
                onChanged: locked
                    ? null
                    : (v) => setState(() => _onlyWhileCharging = v),
              ),
              StubeSwitchTile(
                title: 'Include videos',
                value: _includeVideos,
                onChanged: locked
                    ? null
                    : (v) => setState(() {
                        _includeVideos = v;
                        _startCount();
                      }),
              ),
            ],
          ),
          if (widget.automaticPhone case final phone?)
            StubeSettingsGroup(
              title: 'Automatic backup',
              children: <Widget>[
                StubeSwitchTile(
                  key: const ValueKey('photos-backup-setup-automatic'),
                  title: 'Keep backing up automatically',
                  subtitle:
                      'Your $phone decides when; it can take hours. '
                      '${_cellular == CellularUse.never ? 'Wi-Fi only.' : 'On the networks chosen above.'}',
                  value: _automatic,
                  onChanged: locked
                      ? null
                      : (v) => setState(() => _automatic = v),
                ),
              ],
            ),
          if (_submitFailed) ...<Widget>[
            SizedBox(height: tokens.space4),
            StubeMessageBlock.error(
              key: _failure,
              message: 'Backup could not be set up. Check the details and try again.',
            ),
          ],
        ],
      ),
      actions: <Widget>[
        FilledButton(
          key: const ValueKey('photos-backup-setup-submit'),
          onPressed: locked || !_valid ? null : _submit,
          child: const Text('Set up backup'),
        ),
        if (widget.onBack case final back?)
          TextButton(
            key: const ValueKey('photos-backup-setup-back'),
            onPressed: locked ? null : () => back(_choice(_trimmedName ?? '')),
            child: const Text('Choose another backup'),
          ),
        TextButton(
          key: const ValueKey('photos-backup-setup-skip'),
          onPressed: _submitting ? null : widget.onSkip,
          child: const Text('Skip for now'),
        ),
      ],
    );
  }
}

class _CountLine extends StatelessWidget {
  const _CountLine({
    required this.count,
    required this.since,
    required this.day,
    required this.onAgain,
  });

  final _Count count;
  final DateTime? since;
  final String Function(DateTime) day;
  final VoidCallback? onAgain;

  @override
  Widget build(BuildContext context) => switch (count) {
    _CountUnavailable() => const StubeMessageBlock.info(
      message: 'Counts appear once Stube Photos may read your library.',
    ),
    _Counting() => Semantics(liveRegion: true, child: const Text('Counting…')),
    _CountFailed() => Column(
      crossAxisAlignment: CrossAxisAlignment.start,
      children: <Widget>[
        const StubeMessageBlock.error(
          message: 'The photos and videos couldn’t be counted.',
        ),
        TextButton(
          key: const ValueKey('photos-backup-setup-count-again'),
          onPressed: onAgain,
          child: const Text('Count again'),
        ),
      ],
    ),
    _Counted(:final items) => Semantics(
      liveRegion: true,
      child: Text(switch ((items, since)) {
        (0, final DateTime d) => 'Nothing to back up from ${day(d)} yet.',
        (0, null) => 'Nothing to back up yet.',
        (1, final DateTime d) => '1 photo or video from ${day(d)}',
        (1, null) => '1 photo or video, all time',
        (_, final DateTime d) => '$items photos and videos from ${day(d)}',
        (_, null) => '$items photos and videos, all time',
      }),
    ),
  };
}
