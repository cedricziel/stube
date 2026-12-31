import 'dart:async';

import 'package:flutter/foundation.dart';
import 'package:flutter/services.dart';
import 'package:stube_core/stube_core.dart' show CoreApi, StubeProblem;
import 'package:stube_module/stube_module.dart' show StubeClient;

/// Hub's native side, which adds Stube to the Files app. Older installations lack it.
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

/// Takes Stube out of the Files app because nobody is signed in to Hub.
Future<void> endFilesPlace() async {
  if (defaultTargetPlatform != TargetPlatform.iOS) return;
  try {
    await filesPlaceChannel.invokeMethod<void>('turnOff');
  } on PlatformException {
    // The server ended its sign-in with Hub's, and the next start tries again.
  }
}

/// How Stube stands in the Files app.
enum FilesPlaceStatus {
  /// This installation cannot say, so nothing is offered.
  unknown,

  /// It is not there.
  off,

  /// Hub is adding or removing it.
  busy,

  /// It is there.
  on,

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

/// Shows Stube in the Files app for one account in one household of Hub.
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

  /// How it stands.
  FilesPlaceStatus get status => _status;
  FilesPlaceStatus _status = FilesPlaceStatus.unknown;

  /// Why the last try failed.
  FilesPlaceFailure? get failure => _failure;
  FilesPlaceFailure? _failure;

  bool _disposed = false;

  /// Drops the answer of a reading that a change overtook.
  int _run = 0;

  @override
  void dispose() {
    _disposed = true;
    super.dispose();
  }

  void _show(FilesPlaceStatus status, [FilesPlaceFailure? failure]) {
    if (_disposed) return;
    _status = status;
    _failure = failure;
    notifyListeners();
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
      var status = switch (found?['status']) {
        'on' => FilesPlaceStatus.on,
        'ended' => FilesPlaceStatus.ended,
        'off' => FilesPlaceStatus.off,
        _ => FilesPlaceStatus.unknown,
      };
      final there =
          status == FilesPlaceStatus.on || status == FilesPlaceStatus.ended;
      if (there &&
          (found?['household'] != household || found?['account'] != account)) {
        await filesPlaceChannel.invokeMethod<void>('turnOff');
        if (overtaken()) return;
        status = FilesPlaceStatus.off;
      }
      _show(status, status == _status ? _failure : null);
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
      await _change('turnOn', {
        'code': code,
        'server': '$server',
        'name': name,
        'household': household,
        'account': account,
      });
      // Hub changed the account while the device was adding it.
      if (!isCurrent()) return await endFilesPlace();
      _show(FilesPlaceStatus.on);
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
      await _change('turnOff');
      _show(FilesPlaceStatus.off);
    } on PlatformException {
      _show(before, FilesPlaceFailure.device);
    }
  }
}
