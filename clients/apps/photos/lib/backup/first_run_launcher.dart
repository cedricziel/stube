import 'dart:async';
import 'dart:collection';

import '../photos_backup_onboarding.dart';
import 'account_scope.dart';
import 'backup_policy.dart';
import 'backup_run_start.dart';
import 'foreground_run.dart';
import 'run_progress.dart';

/// Where the first backup of a freshly registered device is.
enum FirstRunPhase {
  /// Nothing was launched, or the launcher was closed.
  idle,

  /// The run is being prepared (setup record, household and ledger agree?).
  preparing,

  /// The run was accepted and is going.
  running,

  /// The run ended: [FirstRunState.result] says how.
  ended,

  /// The launch was refused or the run failed: [FirstRunState.error] says why.
  failed,
}

/// What a host can show of the first run. A snapshot, never mutated.
final class FirstRunState {
  /// A state.
  const FirstRunState(this.phase, {this.progress, this.result, this.error});

  /// Where the run is.
  final FirstRunPhase phase;

  /// The last report of the run, if it reported any.
  final RunProgress? progress;

  /// How the run ended, once it did.
  final ForegroundRunResult? result;

  /// Why the launch was refused or the run failed: the error of the preparation or of the
  /// caller's check, a [FirstRunRefused] from the launcher, or whatever the run threw late.
  final Object? error;
}

/// Why a [FirstRunLauncher] did not accept a launch itself (as opposed to a
/// [BackupRunRefused] of the preparation or the error of the caller's check).
enum FirstRunRefusal {
  /// The submission, or the prepared run, belongs to another account than the launcher's.
  otherAccount,

  /// The session had ended, or its end signal failed.
  sessionEnded,

  /// [FirstRunLauncher.cancel] was called before the run started.
  cancelled,

  /// The launcher was closed.
  closed,

  /// A launch of another submission is preparing or its run goes.
  busy,
}

/// A launch that was not accepted. Nothing was started and the prepared ledger, if any, is
/// closed.
final class FirstRunRefused implements Exception {
  /// A refusal for [reason].
  const FirstRunRefused(this.reason);

  /// Why.
  final FirstRunRefusal reason;

  @override
  String toString() => 'FirstRunRefused(${reason.name})';
}

/// The caller's last word on [submission] before its first run starts: throws to refuse.
typedef FirstRunCheck = Future<void> Function(
  BackupOnboardingSubmission submission,
);

/// The lifecycle of the first backup run of a registered device (mobile-apps 17.1): accepts a
/// launch, hands back, and keeps the run observable until it is over.
///
/// **Accepting.** [launch] takes the submission the person confirmed (it must be of [scope]).
/// The launch is refused, with nothing started, unless at each of these points the launcher is
/// not closed, was not cancelled and the session is current ([isCurrent], and [sessionEnded] has
/// neither completed nor failed): before [prepare], right after it, and after [beforeStart]. In
/// between, the prepared run must be of [scope] and [beforeStart] is asked about this very
/// submission, with the prepared ledger held. It is where a change the preparation cannot see,
/// such as the library access having grown since the person confirmed the setup, stops a held
/// preparation from crossing it; what it throws is what [launch] throws, and it is asked again
/// on every launch, so a retry with a changed submission is judged on its own. Whatever refuses,
/// or throws, from any of these points, closes the prepared ledger first.
///
/// **Handing back.** [launch] returns as soon as the run was started and does not await it. The
/// run's progress goes to [observer] (the host's, such as the status controller's) and into
/// [state]; how it ended, or what it threw late, is [state] too, never an unhandled error.
///
/// **One at a time.** A launch of the same submission while it is preparing joins it (one
/// preparation, one ledger, one run) and does nothing while its run goes; a launch of another
/// submission then is refused as busy. After the run ended or the launch failed, a launch
/// starts a new one. The launcher owns that state before it tells anyone about it, so a
/// listener of [states] may call back in at any change.
///
/// **Closing the ledger.** The prepared ledger is closed exactly once on every exit, and before
/// the terminal state is published: the run ended, was cancelled, stopped for the session or
/// threw, or the launch was refused.
///
/// It reads and writes nothing of the library or the account by itself, knows no widget and
/// requests no permission: library access is checked by [beforeStart] and by the run's own
/// scan.
final class FirstRunLauncher {
  /// A launcher for [scope]. [prepare] makes the run (and opens its ledger); [beforeStart] is the
  /// caller's check; [isCurrent] and [sessionEnded] say whether the account session still counts;
  /// [observer] hears the run's progress.
  FirstRunLauncher({
    required this.scope,
    required this.prepare,
    required this.beforeStart,
    required this.isCurrent,
    required this.sessionEnded,
    this.observer,
    this.origin = RunOrigin.explicit,
  }) {
    unawaited(
      sessionEnded.then(
        (_) => _sessionOver = true,
        onError: (Object _) => _sessionOver = true,
      ),
    );
  }

  /// The account the first run is for.
  final AccountScope scope;

  /// Prepares the run; it owns the ledger it opened until the run ended or it is closed.
  final Future<PreparedBackup> Function() prepare;

  /// The caller's check of a submission, between a successful preparation and the start.
  final FirstRunCheck beforeStart;

  /// Whether the account session still counts.
  final bool Function() isCurrent;

  /// Completes (or fails) when the session ended.
  final Future<void> sessionEnded;

  /// Told about the run as it goes, besides [state].
  final RunObserver? observer;

  /// Why the run was asked for.
  final RunOrigin origin;

  var _state = const FirstRunState(FirstRunPhase.idle);
  final _states = StreamController<FirstRunState>.broadcast(sync: true);
  var _sessionOver = false;
  var _closed = false;
  var _cancelled = false;
  var _cancel = Completer<void>();
  BackupOnboardingSubmission? _submission;
  Future<void>? _launching;
  Future<void> _settled = Future<void>.value();

  /// Where the first run is now.
  FirstRunState get state => _state;

  /// Every change of [state], in order, as it happens ([state] may already be ahead of the
  /// change a listener is told about when listeners make changes themselves).
  Stream<FirstRunState> get states => _states.stream;

  /// Whether a run was accepted and has not ended.
  bool get running => _state.phase == FirstRunPhase.running;

  /// Completes, never with an error, when the run that is going has ended, its ledger is closed
  /// and its terminal [state] published; already completed when none is going.
  Future<void> get settled => _settled;

  final _unpublished = Queue<FirstRunState>();
  var _publishing = false;

  /// Makes [next] the state at once and tells the listeners, in order. A listener that makes
  /// another change gets it queued behind the one it is told about, so [state] may already be
  /// ahead of the change a listener is handling, and a stream is never fired from inside itself.
  void _emit(FirstRunState next) {
    _state = next;
    _unpublished.add(next);
    if (_publishing) return;
    _publishing = true;
    try {
      while (_unpublished.isNotEmpty) {
        final published = _unpublished.removeFirst();
        if (!_states.isClosed) _states.add(published);
      }
    } finally {
      _publishing = false;
    }
  }

  /// Prepares and starts the first run of [submission], and hands back once it started.
  ///
  /// Throws what [prepare] or [beforeStart] threw, or a [FirstRunRefused]; see the class.
  Future<void> launch(BackupOnboardingSubmission submission) {
    if (_closed) {
      return Future.error(const FirstRunRefused(FirstRunRefusal.closed));
    }
    if (submission.scope != scope) {
      return Future.error(const FirstRunRefused(FirstRunRefusal.otherAccount));
    }
    if (_launching != null || running) {
      return identical(submission, _submission)
          ? (_launching ?? Future<void>.value())
          : Future.error(const FirstRunRefused(FirstRunRefusal.busy));
    }
    _submission = submission;
    final done = Completer<void>();
    _launching = done.future;
    _launch(submission).then(
      (_) {
        _launching = null;
        done.complete();
      },
      onError: (Object error, StackTrace trace) {
        _launching = null;
        done.completeError(error, trace);
      },
    );
    return done.future;
  }

  void _requireAccepting() {
    if (_closed) throw const FirstRunRefused(FirstRunRefusal.closed);
    if (_cancelled) throw const FirstRunRefused(FirstRunRefusal.cancelled);
    if (_sessionOver || !isCurrent()) {
      throw const FirstRunRefused(FirstRunRefusal.sessionEnded);
    }
  }

  Future<void> _launch(BackupOnboardingSubmission submission) async {
    _cancelled = false;
    _cancel = Completer<void>();
    _emit(const FirstRunState(FirstRunPhase.preparing));
    PreparedBackup? prepared;
    try {
      _requireAccepting();
      prepared = await prepare();
      _requireAccepting();
      if (prepared.scope != scope) {
        throw const FirstRunRefused(FirstRunRefusal.otherAccount);
      }
      await beforeStart(submission);
      _requireAccepting();
    } on Object catch (error) {
      if (prepared != null) await _closeQuietly(prepared);
      _emit(FirstRunState(FirstRunPhase.failed, error: error));
      rethrow;
    }
    final settled = Completer<void>();
    _settled = settled.future;
    _emit(const FirstRunState(FirstRunPhase.running));
    unawaited(_drive(prepared).whenComplete(settled.complete));
  }

  Future<void> _drive(PreparedBackup prepared) async {
    FirstRunState terminal;
    try {
      final result = await prepared.backup.run(
        origin: origin,
        observer: _observe,
        cancel: _cancel.future,
      );
      terminal = FirstRunState(
        FirstRunPhase.ended,
        progress: _state.progress,
        result: result,
      );
    } on Object catch (error) {
      terminal = FirstRunState(
        FirstRunPhase.failed,
        progress: _state.progress,
        error: error,
      );
    }
    await _closeQuietly(prepared);
    _emit(terminal);
  }

  void _observe(RunProgress progress) {
    if (running) {
      _emit(FirstRunState(FirstRunPhase.running, progress: progress));
    }
    try {
      observer?.call(progress);
    } on Object {
      // A host observer must not stop the run.
    }
  }

  Future<void> _closeQuietly(PreparedBackup prepared) async {
    try {
      await prepared.close();
    } on Object {
      // The outcome of the launch or the run is what is reported.
    }
  }

  /// Asks the run to stop: a run that goes ends as `cancelled`, a launch that is preparing is
  /// refused as [FirstRunRefusal.cancelled]. Does nothing when neither is the case.
  void cancel() {
    if (_state.phase == FirstRunPhase.preparing) _cancelled = true;
    if (!_cancel.isCompleted) _cancel.complete();
  }

  /// Cancels what goes, waits for the launch to be refused or the run to end and its ledger to
  /// be closed, and refuses every later launch. Safe to call again.
  Future<void> close() async {
    _closed = true;
    cancel();
    try {
      await _launching;
    } on Object {
      // Refused: the launch reported it.
    }
    await _settled;
    if (!_states.isClosed) unawaited(_states.close());
  }
}

/// The onboarding's `startFirstRun` port over [launcher]: the confirmed submission is what the
/// launcher checks and starts, and the port returns once the run started, not when it is done. A
/// launch that was not accepted reaches the flow as the error it shows as "the first backup did
/// not start" and can retry.
Future<void> Function(BackupOnboardingSubmission submission)
startFirstRunThrough(FirstRunLauncher launcher) => launcher.launch;
