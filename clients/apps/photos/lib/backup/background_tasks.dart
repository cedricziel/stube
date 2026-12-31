import 'dart:async';

import 'package:flutter/foundation.dart'
    show TargetPlatform, defaultTargetPlatform;
import 'package:flutter/services.dart';

/// The tasks of the backup (mobile-apps D8, task 16.1), by the identifier the system knows them by.
enum BackgroundTaskKind {
  /// `dev.stube.photos.refresh`: a short look for new photos.
  refresh('dev.stube.photos.refresh'),

  /// `dev.stube.photos.backup`: longer work while the phone is idle.
  backup('dev.stube.photos.backup'),

  /// `dev.stube.photos.upload-events`: not a scheduled task but the wake the system gives when an
  /// upload session has something to deliver. It lasts about twenty seconds.
  uploadEvents('dev.stube.photos.upload-events'),

  /// `dev.stube.photos.share`: Android goes on with a share that was not finished when Photos
  /// was closed (photos-share-import 7.4). An iPhone knows no such task.
  share('dev.stube.photos.share');

  const BackgroundTaskKind(this.identifier);

  /// The system's identifier.
  final String identifier;

  /// The kind named [identifier], or null.
  static BackgroundTaskKind? of(String? identifier) {
    for (final kind in values) {
      if (kind.identifier == identifier) return kind;
    }
    return null;
  }
}

/// Why the phone may be refusing background runs, as far as it says.
enum BackgroundRefresh {
  /// Background App Refresh is off, and the person can turn it on in the settings.
  denied,

  /// It is off and the person cannot turn it on.
  restricted,

  /// Nothing to name: it is on, Low Power Mode pauses it whatever the setting says, or the
  /// phone has no such setting or did not answer.
  unknown,
}

/// One start of a task by the system, handed to Dart. [expired] completes when the system wants the
/// task back, or started the same task again: stop at once and [finish]. [finish] says how it went,
/// once; a later call does nothing, and an answer for a run the system already replaced is ignored
/// by the platform.
final class BackgroundLaunch {
  BackgroundLaunch._(this.kind, this.number, this.session, this._finish);

  /// Which task it is.
  final BackgroundTaskKind kind;

  /// The number the platform gave this start; new for every start.
  final int number;

  /// The upload session a [BackgroundTaskKind.uploadEvents] wake is for; null for a task.
  final String? session;

  /// True when [expired] came because the person asked for a run now, not because the system took
  /// the task back: the run stops at a file boundary and finishes with success.
  bool get yielded => _yielded;
  var _yielded = false;

  /// Completes when the system's time for the task is over.
  Future<void> get expired => _expired.future;

  final _expired = Completer<void>();
  final Future<void> Function(bool success) _finish;
  var _finished = false;

  /// Hands the task back to the system as [success] or failed.
  Future<void> finish(bool success) {
    if (_finished) return Future.value();
    _finished = true;
    return _finish(success);
  }
}

/// The schedule of the phone's system where the app has one (iPhone and Android), or null.
BackgroundTasks? platformBackgroundTasks() => switch (defaultTargetPlatform) {
  TargetPlatform.iOS || TargetPlatform.android => BackgroundTasks(),
  _ => null,
};

/// Dart's side of `dev.stube.photos/background_tasks` (`BackgroundTasks.swift`): asks the system
/// for the next runs and receives the tasks it starts.
final class BackgroundTasks {
  /// The tasks on [channel], which tests replace.
  BackgroundTasks({MethodChannel? channel})
    : _channel = channel ?? const MethodChannel(channelName);

  /// The channel's name.
  static const channelName = 'dev.stube.photos/background_tasks';

  final MethodChannel _channel;
  final _launches = StreamController<BackgroundLaunch>.broadcast();
  final _running = <int, BackgroundLaunch>{};
  var _listening = false;

  /// Asks the system for the next refresh and backup runs, in place of the ones asked for before.
  /// [requiresExternalPower] is the policy's "only while charging", [wifiOnly] that nothing goes
  /// over mobile data: Android waits for the network they name before it starts a run, iOS cannot
  /// ask for that and the run's policy checks it.
  Future<void> schedule({
    required bool requiresExternalPower,
    required bool wifiOnly,
  }) => _channel.invokeMethod<void>('schedule', {
    'requiresExternalPower': requiresExternalPower,
    'wifiOnly': wifiOnly,
  });

  /// Android: asks for the work that goes on with unfinished shares once Photos is closed, its
  /// own beside the backup's, on an unmetered network unless [anyNetwork].
  Future<void> scheduleShares({required bool anyNetwork}) =>
      _channel.invokeMethod<void>('scheduleShares', {'anyNetwork': anyNetwork});

  /// The person asked for a run now: every run that is going, of whatever kind, is told to stop (its
  /// launch's [BackgroundLaunch.yielded]). True when there was any; false means nothing to wait for.
  Future<bool> yieldRuns() async =>
      await _channel.invokeMethod<bool>('yield') ?? false;

  /// What the iPhone says about Background App Refresh. Only an iPhone is asked.
  Future<BackgroundRefresh> refresh() async {
    if (defaultTargetPlatform != TargetPlatform.iOS) {
      return BackgroundRefresh.unknown;
    }
    try {
      final said = await _channel.invokeMethod<String>('refreshStatus');
      return BackgroundRefresh.values.asNameMap()[said] ??
          BackgroundRefresh.unknown;
    } on Object {
      return BackgroundRefresh.unknown;
    }
  }

  /// Takes the requests back.
  Future<void> cancel() => _channel.invokeMethod<void>('cancel');

  /// The tasks the system starts. Listening tells the platform that Dart is ready, which delivers
  /// the task that woke the engine; a task that came earlier is not lost.
  Stream<BackgroundLaunch> get launches {
    if (!_listening) {
      _listening = true;
      _channel.setMethodCallHandler(_handle);
    }
    return _launches.stream;
  }

  /// Says the listener is attached: the platform delivers what it kept.
  Future<void> ready() => _channel.invokeMethod<void>('ready');

  Future<Object?> _handle(MethodCall call) async {
    final arguments = call.arguments;
    if (arguments is! Map) return null;
    final kind = BackgroundTaskKind.of(arguments['identifier'] as String?);
    final number = arguments['launch'];
    if (kind == null || number is! int) return null;
    switch (call.method) {
      case 'launch':
        final launch = BackgroundLaunch._(
          kind,
          number,
          arguments['session'] as String?,
          (success) => _channel.invokeMethod<void>('finished', {
            'identifier': kind.identifier,
            'launch': number,
            'success': success,
          }),
        );
        _running[number] = launch;
        _launches.add(launch);
      case 'expire':
        final launch = _running[number];
        if (launch != null && !launch._expired.isCompleted) {
          launch._yielded = arguments['reason'] == 'yield';
          launch._expired.complete();
        }
    }
    return null;
  }
}

/// What a task does: runs the backup for [kind] and ends when [cancel] completes or the work is over.
/// True when it ran as far as it should, false when it could not.
typedef ScheduledBackupRun = Future<bool> Function(
  BackgroundTaskKind kind, {
  required Future<void> cancel,
});

/// Runs every start of a task through [run] and hands each back with the answer; a run the system
/// replaced is told to stop through its `cancel`. A run that throws is a failed task, never a crash of the engine.
///
/// It returns when [tasks]' launch stream ends; the headless engine never ends it, the system
/// destroys the engine instead.
Future<void> serveBackgroundTasks({
  required BackgroundTasks tasks,
  required ScheduledBackupRun run,
}) async {
  final done = Completer<void>();
  final pending = <Future<void>>[];
  final subscription = tasks.launches.listen((launch) {
    pending.add(() async {
      var ok = false;
      try {
        ok = await run(launch.kind, cancel: launch.expired);
      } on Object {
        ok = false;
      }
      // The person asked for a run now: the task stops at a file boundary and counts as done.
      await launch.finish(ok || launch.yielded);
    }());
  }, onDone: () => done.complete());
  await tasks.ready();
  await done.future;
  await subscription.cancel();
  await Future.wait(pending);
}
