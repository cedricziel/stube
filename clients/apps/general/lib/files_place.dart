import 'dart:async';

import 'package:flutter/foundation.dart';
import 'package:flutter/services.dart';
import 'package:stube_core/stube_core.dart' show CoreApi, StubeProblem;
import 'package:stube_module/stube_module.dart' show StubeClient;

/// Whether the system's place for files is Finder, and not the Files app.
bool get _mac => defaultTargetPlatform == TargetPlatform.macOS;

/// Hub's native side, which adds Stube to the Files app or Finder. Older installations lack it.
const filesPlaceChannel = OptionalMethodChannel(
  'dev.stube.general/files_place',
);

/// Changes the place. The system can hang while it adds or removes one, so the page does not wait
/// for ever; the next reading shows what came of it.
Future<Object?> _change(String method, [Map<String, Object?>? arguments]) =>
    filesPlaceChannel
        .invokeMethod<Object?>(method, arguments)
        .timeout(
          const Duration(seconds: 45),
          onTimeout: () => throw PlatformException(code: 'timeout'),
        );

/// Takes Stube out of the Files app or Finder because nobody is signed in to Hub.
Future<void> endFilesPlace() async {
  if (defaultTargetPlatform != TargetPlatform.iOS && !_mac) return;
  try {
    await filesPlaceChannel.invokeMethod<void>('turnOff');
  } on PlatformException {
    // The server ended its sign-in with Hub's, and the next start tries again.
  }
}

/// How Stube stands in the Files app or Finder.
enum FilesPlaceStatus {
  /// This installation cannot say, so nothing is offered.
  unknown,

  /// It is not there.
  off,

  /// Hub is adding or removing it.
  busy,

  /// It is there.
  on,

  /// It is there, but turned off in the Mac's System Settings.
  disabled,

  /// Its sign-in ended.
  ended,
}

/// Why it could not be added.
enum FilesPlaceFailure {
  /// The server does not know this sign-in yet.
  outdated,

  /// The server refused or did not answer.
  server,

  /// The device refused.
  device,
}

/// Shows Stube in the Files app or Finder for one account in one household of Hub.
///
/// It hands the native side a code that works once, never a token of Hub.
final class FilesPlace extends ChangeNotifier {
  /// Creates it; [isCurrent] says whether Hub still shows this account and household.
  FilesPlace({
    required this.household,
    required this.account,
    required this.server,
    required this.api,
    required this.isCurrent,
  });

  /// The household whose files it shows.
  final String household;

  /// The key of the account it belongs to.
  final String account;

  /// The server's address.
  final Uri server;

  /// Makes Hub's client, bound to the account and household.
  final StubeClient Function() api;

  /// Whether Hub still shows this account and household.
  final bool Function() isCurrent;

  /// Whether it is in Finder, and not in the Files app.
  bool get inFinder => _mac;

  /// How it stands.
  FilesPlaceStatus get status => _status;
  FilesPlaceStatus _status = FilesPlaceStatus.unknown;

  /// The folders with changes that the server did not have when the Mac removed the place.
  List<String> get kept => _kept;
  List<String> _kept = const [];

  /// Why the last try failed.
  FilesPlaceFailure? get failure => _failure;
  FilesPlaceFailure? _failure;

  bool _disposed = false;

  /// Drops the answer of a reading that a change overtook.
  int _run = 0;

  @override
  void dispose() {
    _disposed = true;
    pause();
    super.dispose();
  }

  void _show(FilesPlaceStatus status, [FilesPlaceFailure? failure]) {
    if (_disposed) return;
    _status = status;
    _failure = failure;
    if (status == FilesPlaceStatus.on) {
      _checks ??= Timer.periodic(_checkEvery, (_) => unawaited(_check()));
    } else {
      pause();
    }
    notifyListeners();
  }

  static const _checkEvery = Duration(minutes: 1);
  Timer? _checks;

  /// Stops looking for changes until the next [read], because Hub is no longer running.
  void pause() {
    _checks?.cancel();
    _checks = null;
  }

  /// Lets the system ask for changes that other people made. It doesn't do so by itself for a
  /// folder that is already open.
  Future<void> _check() async {
    try {
      await filesPlaceChannel.invokeMethod<void>('check');
    } on PlatformException {
      // The next one tries again.
    }
  }

  void _readKept(Object? answer) {
    if (answer case {'kept': final List<Object?> folders}) {
      _kept = [...folders.whereType<String>()];
    }
  }

  /// Opens [kept] in Finder.
  Future<void> showKept() async {
    try {
      await filesPlaceChannel.invokeMethod<void>('showKept');
    } on PlatformException {
      _show(_status, FilesPlaceFailure.device);
    }
  }

  /// Stops pointing to [kept]. The folders stay.
  Future<void> forgetKept() async {
    try {
      await filesPlaceChannel.invokeMethod<void>('forgetKept');
      _kept = const [];
      _show(_status);
    } on PlatformException {
      _show(_status, FilesPlaceFailure.device);
    }
  }

  /// Asks the device, and removes a place of another account or household.
  ///
  /// Nobody waits for this, so an answer that never comes leaves the last state on screen.
  Future<void> read() async {
    if (_status == FilesPlaceStatus.busy) return;
    final run = ++_run;
    bool overtaken() => run != _run || _disposed || !isCurrent();
    try {
      final found = await filesPlaceChannel.invokeMethod<Map<Object?, Object?>>(
        'state',
      );
      if (overtaken()) return;
      _readKept(found);
      var status = switch (found?['status']) {
        'on' => FilesPlaceStatus.on,
        'disabled' => FilesPlaceStatus.disabled,
        'ended' => FilesPlaceStatus.ended,
        'off' => FilesPlaceStatus.off,
        _ => FilesPlaceStatus.unknown,
      };
      final there =
          status != FilesPlaceStatus.off && status != FilesPlaceStatus.unknown;
      if (there &&
          (found?['household'] != household || found?['account'] != account)) {
        final left = await filesPlaceChannel.invokeMethod<Object?>('turnOff');
        if (overtaken()) return;
        _readKept(left);
        status = FilesPlaceStatus.off;
      }
      _show(status, status == _status ? _failure : null);
      if (status == FilesPlaceStatus.on) await _check();
    } on PlatformException {
      if (!overtaken()) _show(FilesPlaceStatus.unknown);
    }
  }

  /// Adds it, or gives it a new sign-in.
  Future<void> turnOn() async {
    if (_status == FilesPlaceStatus.busy) return;
    final before = _status;
    _run++;
    _show(FilesPlaceStatus.busy);
    try {
      final core = CoreApi(api());
      final name = (await core.getHousehold()).name;
      final code = (await core.createFilesProviderSignIn()).code;
      if (!isCurrent()) return;
      final answer = await _change('turnOn', {
        'code': code,
        'server': '$server',
        'name': name,
        'household': household,
        'account': account,
      });
      // Hub changed the account while the device was adding it.
      if (!isCurrent()) return await endFilesPlace();
      _readKept(answer);
      _show(
        answer is Map && answer['status'] == 'disabled'
            ? FilesPlaceStatus.disabled
            : FilesPlaceStatus.on,
      );
    } on StubeProblem catch (problem) {
      _show(
        before,
        problem.status == 404
            ? FilesPlaceFailure.outdated
            : FilesPlaceFailure.server,
      );
    } on PlatformException {
      _show(before, FilesPlaceFailure.device);
    } on Object {
      _show(before, FilesPlaceFailure.server);
    }
  }

  /// Removes it.
  Future<void> turnOff() async {
    if (_status == FilesPlaceStatus.busy) return;
    final before = _status;
    _run++;
    _show(FilesPlaceStatus.busy);
    try {
      _readKept(await _change('turnOff'));
      _show(FilesPlaceStatus.off);
    } on PlatformException {
      _show(before, FilesPlaceFailure.device);
    }
  }
}
