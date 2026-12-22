import 'dart:async';

import 'package:flutter/scheduler.dart';
import 'package:flutter/widgets.dart';

import 'album_guard.dart' show AlbumList;
import 'foreground_import.dart';
import 'share_eligibility.dart';
import 'share_sheet.dart';
import 'staging_area.dart';

/// Where the decision on one staged share is.
enum DecisionState {
  /// Nothing is decided: Add and Cancel are open (a refused or failed try
  /// leaves it here, with a [ShareDecision.problem]).
  ready,

  /// Add is being checked, confirmed and adopted.
  confirming,

  /// Add took effect: the share is confirmed, whether adopted yet or not.
  added,

  /// Cancel is deleting the unconfirmed staging.
  dismissing,

  /// Cancel deleted the unconfirmed staging.
  dismissed,

  /// The share can take no decision any more (signed out, replaced, decided
  /// elsewhere): nothing more is done for it.
  ended,
}

/// What a Cancel that could not delete the unconfirmed copies says.
const removeFailedWords = "Couldn't remove the copies right now. Try again.";

/// What one call of [ShareDecision.confirm] or [ShareDecision.dismiss] did.
enum DecisionOutcome {
  /// The share is confirmed (adopted, parked or waiting to be adopted).
  added,

  /// Nothing was confirmed; the share stays staged and Add may be tried again.
  refused,

  /// Nothing was confirmed and nothing can be: the share is over.
  ended,

  /// The unconfirmed staging was deleted.
  dismissed,

  /// Nothing was deleted: the staging is not this share's unconfirmed copy.
  kept,

  /// The unconfirmed staging could not be deleted; Cancel may be tried again.
  failed,

  /// Another decision of this share is in flight: this call did nothing.
  busy,

  /// A decision of this share already took effect: this call did nothing.
  closed,
}

/// The decisions the confirmation sheet makes for ONE staged share, bound to
/// that share when it is made (task 4.3e).
///
/// The batch, the server and account, the household and the staging epoch all
/// come from the [share]; none is read again from whatever account is current
/// later. The person's Add goes to [ForegroundImport.submitDetailed] with
/// choices carrying exactly that binding, so a sheet of an old share, of
/// another account or of an earlier generation is refused by the gate and
/// never redirected. Cancel goes to [ShareGate.discard], which deletes only
/// this share's own unconfirmed copy.
///
/// Of Add and Cancel exactly one takes effect: the state moves before anything
/// is awaited, a call made while another is in flight is [DecisionOutcome.busy]
/// and one made after a terminal state is [DecisionOutcome.closed]; neither does
/// anything. A refused or failed Add leaves the share staged and the sheet open
/// ([ShareDecision.problem]); an Add that did land (confirmed, even when the
/// adoption did not follow) is never run again, deleted or called a failure.
///
/// The host owns the route; the controller never pops it. The host closes the
/// route when [state] is [DecisionState.added], [DecisionState.dismissed] or
/// [DecisionState.ended] (an ended share's [problem] says why, when there is
/// something to tell), and keeps it open on [DecisionState.ready], where a
/// [problem] may be showing and Add and Cancel may be tried again. While
/// [deciding] (the state is [DecisionState.confirming] or
/// [DecisionState.dismissing]) a pop of the route (back, a tap outside) reaches
/// [dismiss] and is only [DecisionOutcome.busy]: nothing is deleted and the work
/// goes on, so a host that does not want the route to close meanwhile blocks
/// the pop while [deciding], not while [busy], which is true for Add alone. It
/// still acts on the terminal state that follows. Every failure carries a new
/// [ShareProblem.revision], which is what the sheet compares to free Add and
/// Cancel for another try.
///
/// Nothing here constructs the engine or the gate: they are injected, and
/// the share flow builds one for each share it shows.
final class ShareDecision extends ChangeNotifier {
  /// Binds the decisions to [share], taken by [engine].
  ShareDecision({required this.share, required this.engine})
    : _identity = ShareIdentity(
        scope: share.account.scope,
        household: share.account.household,
      );

  /// The share the decisions are bound to.
  final StagedShare share;

  /// The engine that confirms and imports it.
  final ForegroundImport engine;

  final ShareIdentity _identity;
  DecisionState _state = DecisionState.ready;
  ShareProblem? _problem;
  Submission? _submission;
  Ineligible? _endedFor;
  int _revision = 0;

  /// Where the decision is.
  DecisionState get state => _state;

  /// Whether Add is being worked on (not Cancel's deletion: see [deciding]).
  bool get busy => _state == DecisionState.confirming;

  /// Whether Add or Cancel is being worked on: [busy] for Add and Cancel's own
  /// deletion alike. A host blocks the route's pop on this, never on [busy].
  bool get deciding =>
      _state == DecisionState.confirming || _state == DecisionState.dismissing;

  /// Why the share ended, as the reason and never as words; null until the
  /// state is [DecisionState.ended]. A host tells the caller this, not
  /// [problem], whose words are for the sheet.
  Ineligible? get endedFor => _endedFor;

  /// Why the last try did not go through, in words; null when none did.
  ShareProblem? get problem => _problem;

  /// How the engine took the share; null until it did, and when it confirmed it
  /// but the adoption has not happened (a restart's `resumePending` does it).
  Submission? get submission => _submission;

  ShareGate get _gate => engine.intake.gate;

  // Every problem goes through here: a new revision per failure, so the sheet
  // can tell this failure from the last one whatever the frames in between.
  ShareProblem _problemOf(String words, {bool retry = true}) =>
      ShareProblem(words, retry: retry, revision: ++_revision);

  void _move(DecisionState to, {ShareProblem? problem, Submission? taken}) {
    _state = to;
    _problem = problem;
    _submission = taken ?? _submission;
    notifyListeners();
  }

  bool _disposed = false;
  bool _heardAfterFrame = false;

  // The state is always the truth at once, so no Add can run on a stale one; only the telling
  // waits. A session can end inside a build (the app's root asks for its import while it builds),
  // and a listener (the sheet's builder, the route's host) must not mark a widget dirty or touch
  // a route there: they hear it after the frame, once.
  @override
  void notifyListeners() {
    if (_disposed) return;
    final scheduler = SchedulerBinding.instance;
    if (scheduler.schedulerPhase != SchedulerPhase.persistentCallbacks) {
      super.notifyListeners();
      return;
    }
    if (_heardAfterFrame) return;
    _heardAfterFrame = true;
    scheduler.addPostFrameCallback((_) {
      _heardAfterFrame = false;
      if (!_disposed) super.notifyListeners();
    });
  }

  @override
  void dispose() {
    _disposed = true;
    super.dispose();
  }

  /// The person pressed Add with [confirmation].
  Future<DecisionOutcome> confirm(ShareConfirmation confirmation) async {
    final early = _earlyOutcome();
    if (early != null) return early;
    _move(DecisionState.confirming);
    if (confirmation.identity != _identity) {
      return _refuse(Ineligible.choiceStale);
    }
    final destination = confirmation.destination;
    final choices = ConfirmedChoices(
      scope: share.account.scope,
      batchId: share.batchId,
      householdId: share.account.household,
      epoch: share.epoch,
      albumId: destination.albumId,
      albumRole: destination.albumRole,
      ack: confirmation.ack,
      cellular: confirmation.cellular,
    );
    final SubmitResult result;
    try {
      result = await engine.submitDetailed(share, choices: choices);
    } on Object {
      // Whatever it was, the share may have been confirmed before it threw.
      return await _confirmed()
          ? _added(null)
          : _refuse(Ineligible.unavailable);
    }
    final decided = result.confirmation;
    if (decided is Confirmed) {
      final taken = result.submission;
      return _added(taken == Submission.refused ? null : taken);
    }
    if (decided is ConfirmRefused &&
        !decided.deleted &&
        _again.contains(decided.reason)) {
      return _refuse(decided.reason);
    }
    return _end(
      decided is ConfirmRefused ? decided.reason : Ineligible.signedOut,
      DecisionOutcome.ended,
    );
  }

  /// The person pressed Cancel or closed the route.
  Future<DecisionOutcome> dismiss() async {
    final early = _earlyOutcome();
    if (early != null) return early;
    _move(DecisionState.dismissing);
    DiscardOutcome outcome;
    try {
      outcome = await _gate.discard(share);
    } on Object {
      outcome = const DiscardFailed();
    }
    // The session ended while the copies were being deleted: the share is over already and
    // whatever the deletion answered changes nothing.
    if (_state != DecisionState.dismissing) return DecisionOutcome.closed;
    switch (outcome) {
      case Discarded():
        _move(DecisionState.dismissed);
        return DecisionOutcome.dismissed;
      case DiscardRefused(:final reason):
        return _end(reason, DecisionOutcome.kept);
      case DiscardFailed():
        _move(DecisionState.ready, problem: _problemOf(removeFailedWords));
        return DecisionOutcome.failed;
    }
  }

  /// The session this share was staged for ended under the open sheet: the decision is over
  /// at once, whatever it was doing, so the route closes and nothing waits for it. Open
  /// (Add and Cancel both possible) or deleting for Cancel, it ends as [DecisionState.ended]
  /// for [Ineligible.signedOut] even when the unconfirmed copies cannot be deleted; no claim is
  /// made that they were. The deletion is tried once more as a courtesy when it was not already
  /// running; the copies that stay are the session's own cleanup's to remove. An Add that is
  /// already being confirmed is left to the engine, whose gate refuses it for an ended session
  /// and whose answer is the true one.
  Future<void> sessionEnded() async {
    switch (_state) {
      case DecisionState.added ||
          DecisionState.dismissed ||
          DecisionState.ended ||
          DecisionState.confirming:
        return;
      case DecisionState.dismissing:
        _end(Ineligible.signedOut, DecisionOutcome.ended);
      case DecisionState.ready:
        _end(Ineligible.signedOut, DecisionOutcome.ended);
        try {
          await _gate.discard(share);
        } on Object {
          // The copies stay for the session's cleanup; nothing says they were removed.
        }
    }
  }

  /// [ShareConfirmationSheet.onConfirm].
  void onConfirm(ShareConfirmation confirmation) =>
      unawaited(confirm(confirmation));

  /// [ShareConfirmationSheet.onDismiss].
  Future<void> onDismiss() async {
    await dismiss();
  }

  /// The confirmation sheet wired to this controller: Add and Cancel go to it
  /// and its busy and problem states come from it.
  Widget sheet({
    required List<ShareAccount> accounts,
    required AlbumList Function(ShareAccount account) albumsFor,
    required List<ShareItem> items,
    required bool networkAllowed,
    List<String> leftOut = const [],
    List<String> unidentified = const [],
    List<String> unreadable = const [],
    List<String> tooSlow = const [],
    List<String> noSpace = const [],
    List<String> overSize = const [],
    int overCap = 0,
    ShareIdentity? initial,
    DateTime Function() now = DateTime.now,
    Duration settle = Duration.zero,
  }) => ListenableBuilder(
    listenable: this,
    builder: (context, _) => ShareConfirmationSheet(
      accounts: accounts,
      albumsFor: albumsFor,
      items: items,
      leftOut: leftOut,
      unidentified: unidentified,
      unreadable: unreadable,
      tooSlow: tooSlow,
      noSpace: noSpace,
      overSize: overSize,
      overCap: overCap,
      networkAllowed: networkAllowed,
      initial: initial,
      busy: busy,
      problem: problem,
      now: now,
      settle: settle,
      onConfirm: onConfirm,
      onDismiss: onDismiss,
    ),
  );

  DecisionOutcome? _earlyOutcome() => switch (_state) {
    DecisionState.confirming ||
    DecisionState.dismissing => DecisionOutcome.busy,
    DecisionState.added ||
    DecisionState.dismissed ||
    DecisionState.ended => DecisionOutcome.closed,
    DecisionState.ready => null,
  };

  // The refusals a person can answer by choosing again; the rest end the share.
  static const _again = {
    Ineligible.choiceInvalid,
    Ineligible.choiceStale,
    Ineligible.unavailable,
  };

  DecisionOutcome _added(Submission? taken) {
    _move(DecisionState.added, taken: taken);
    return DecisionOutcome.added;
  }

  DecisionOutcome _refuse(Ineligible reason) {
    _move(DecisionState.ready, problem: _problemOf(_words(reason)));
    return DecisionOutcome.refused;
  }

  DecisionOutcome _end(Ineligible reason, DecisionOutcome outcome) {
    _endedFor = reason;
    _move(
      DecisionState.ended,
      problem: _problemOf(_words(reason), retry: false),
    );
    return outcome;
  }

  // Whether this very share is confirmed on disk, read after an error.
  Future<bool> _confirmed() async {
    try {
      final staged = await engine.area.batch(share.batchId);
      final manifest = staged?.manifest;
      return manifest != null &&
          manifest.createdAt == share.result.createdAt &&
          (manifest.phase == StagingPhase.confirmed ||
              manifest.phase == StagingPhase.adopted);
    } on Object {
      return false;
    }
  }

  static String _words(Ineligible reason) => switch (reason) {
    Ineligible.choiceInvalid =>
      "That choice can't be used. Check it and try again.",
    Ineligible.choiceStale =>
      'This was staged for another account. Choose that account to add it.',
    Ineligible.unavailable => "Couldn't add this right now. Try again.",
    Ineligible.alreadyDecided => 'This share was already added.',
    Ineligible.signedOut ||
    Ineligible.householdChanged ||
    Ineligible.generationChanged ||
    Ineligible.noAccount ||
    Ineligible.noHousehold =>
      'This account is not signed in here any more. Nothing was added.',
    _ => "This share can't be added any more.",
  };
}
