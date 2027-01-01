import 'dart:async';

import 'package:flutter/foundation.dart';
import 'package:flutter/services.dart';
import 'package:stube_core/stube_core.dart' show CoreApi, StubeProblem;
import 'package:stube_module/stube_module.dart' show StubeClient;

import 'watch_shopping.dart' show watchChannel;

Future<String?> _ask(String method, [Map<String, Object?>? arguments]) =>
    watchChannel
        .invokeMethod<String>(method, arguments)
        .timeout(const Duration(seconds: 45), onTimeout: () => 'unanswered');

/// Ends the Watch's own sign-in because nobody is signed in to Hub. A Watch out of reach learns it
/// later; the server ended the sign-in with Hub's.
Future<void> endWatchDirect() async {
  if (defaultTargetPlatform != TargetPlatform.iOS) return;
  try {
    await watchChannel.invokeMethod<String>('directOff');
  } on PlatformException {
    // The next signed-in screen ends what belongs to somebody else.
  }
}

/// How the Watch's own connection stands.
enum WatchDirectStatus {
  /// No Watch with Hub is paired, so nothing is offered.
  unknown,

  /// The Watch gets everything through the iPhone.
  off,

  /// The Watch is signing in.
  connecting,

  /// The Watch asks the server itself.
  on,

  /// The Watch is giving up its sign-in.
  ending,
}

/// Why it could not be changed.
enum WatchDirectFailure {
  /// The server does not know this sign-in yet.
  outdated,

  /// The iPhone does not reach the Watch.
  watch,

  /// The Watch does not reach the server's public address.
  address,

  /// The Watch learns later that it is turned off.
  later,

  /// The server or the Watch refused.
  refused,
}

/// Lets the paired Watch read shared lists without the iPhone, for one account in one household.
///
/// It hands the Watch a code that works once, never a token of Hub.
final class WatchDirect extends ChangeNotifier {
  /// Creates it; [isCurrent] says whether Hub still shows this account and household.
  WatchDirect({
    required this.household,
    required this.account,
    required this.api,
    required this.isCurrent,
  });

  /// The household whose lists the Watch reads.
  final String household;

  /// The ID of the account it signs in.
  final String account;

  /// Makes Hub's client, bound to the account and household.
  final StubeClient Function() api;

  /// Whether Hub still shows this account and household.
  final bool Function() isCurrent;

  /// How it stands.
  WatchDirectStatus get status => _status;
  WatchDirectStatus _status = WatchDirectStatus.unknown;

  /// Why the last try failed.
  WatchDirectFailure? get failure => _failure;
  WatchDirectFailure? _failure;

  bool _disposed = false;

  /// Drops the answer of a reading that a change overtook.
  int _run = 0;

  bool get _busy =>
      _status == WatchDirectStatus.connecting ||
      _status == WatchDirectStatus.ending;

  @override
  void dispose() {
    _disposed = true;
    super.dispose();
  }

  void _show(WatchDirectStatus status, [WatchDirectFailure? failure]) {
    if (_disposed) return;
    _status = status;
    _failure = failure;
    notifyListeners();
  }

  Future<Map<Object?, Object?>?> _state() =>
      watchChannel.invokeMethod<Map<Object?, Object?>>('directState');

  /// Asks the iPhone what the Watch last said, and ends a sign-in of another account or household.
  Future<void> read() async {
    if (_busy) return;
    final run = ++_run;
    bool overtaken() => run != _run || _disposed || !isCurrent();
    try {
      final found = await _state();
      if (overtaken()) return;
      var status = switch (found?['status']) {
        'on' => WatchDirectStatus.on,
        'off' => WatchDirectStatus.off,
        _ => WatchDirectStatus.unknown,
      };
      if (status == WatchDirectStatus.on &&
          (found?['household'] != household || found?['account'] != account)) {
        await watchChannel.invokeMethod<String>('directOff');
        if (overtaken()) return;
        status = WatchDirectStatus.off;
      }
      _show(status, status == _status ? _failure : null);
    } on PlatformException {
      if (!overtaken()) _show(WatchDirectStatus.unknown);
    }
  }

  /// Gives the Watch a sign-in of its own.
  Future<void> turnOn() async {
    if (_busy) return;
    _run++;
    _show(WatchDirectStatus.connecting);
    void failed(WatchDirectFailure why) => _show(WatchDirectStatus.off, why);
    try {
      if ((await _state())?['reachable'] != true) {
        return failed(WatchDirectFailure.watch);
      }
      final core = CoreApi(api());
      final name = (await core.getHousehold()).name;
      final given = await core.createWatchSignIn();
      if (!isCurrent()) return;
      final answer = await _ask('directOn', {
        'code': given.code,
        'server': given.server,
        'name': name,
        'household': household,
        'account': account,
      });
      // Hub changed the account or the household while the Watch signed in.
      if (!isCurrent()) return await endWatchDirect();
      switch (answer) {
        case 'on':
          _show(WatchDirectStatus.on);
        case 'address':
          failed(WatchDirectFailure.address);
        case 'unreachable':
          failed(WatchDirectFailure.watch);
        case 'unanswered':
          // The Watch may have signed in, so this is off only once the Watch says so.
          if (await _ask('directOff') == 'off') {
            failed(WatchDirectFailure.watch);
          } else {
            _show(WatchDirectStatus.on, WatchDirectFailure.later);
          }
        default:
          failed(WatchDirectFailure.refused);
      }
    } on StubeProblem catch (problem) {
      failed(
        problem.status == 404
            ? WatchDirectFailure.outdated
            : WatchDirectFailure.refused,
      );
    } on Object {
      failed(WatchDirectFailure.refused);
    }
  }

  /// Ends it. A Watch out of reach keeps its access until it hears from the iPhone.
  Future<void> turnOff() async {
    if (_busy) return;
    _run++;
    _show(WatchDirectStatus.ending);
    try {
      switch (await _ask('directOff')) {
        case 'off':
          _show(WatchDirectStatus.off);
        case 'unreachable' || 'unanswered':
          _show(WatchDirectStatus.on, WatchDirectFailure.later);
        default:
          _show(WatchDirectStatus.on, WatchDirectFailure.refused);
      }
    } on PlatformException {
      _show(WatchDirectStatus.on, WatchDirectFailure.refused);
    }
  }
}
