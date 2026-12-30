import 'dart:async';
import 'dart:io';

import 'package:flutter/widgets.dart';

import '../backup/backup_policy.dart' show networkWait;
import 'import_composition.dart' show ImportComposition, ImportSessionStamp;
import 'import_session.dart';
import 'share_confirmation_route.dart';
import 'share_decision.dart';
import 'share_eligibility.dart';
import 'share_intake.dart';
import 'share_preparing.dart';
import 'share_sheet.dart';

/// What the share flow asks of the app around it.
final class ShareFlowHost {
  /// The pieces the flow cannot own: the live import of the shown session, the
  /// context to push routes from, how the sheet names the account, and where
  /// the person is told something or taken to the progress.
  const ShareFlowHost({
    required this.session,
    required this.context,
    required this.accountOf,
    required this.tell,
    required this.showProgress,
    this.signInWords = _nothing,
  });

  static String? _nothing() => null;

  /// What to tell the person when the app shows that nobody is signed in (the sign-in or server
  /// screen): [signInFirstWords], or [openOrSignInWords] when the screen offers a signed-in account
  /// to open. Null while an account shows, and while the accounts are still being restored, which
  /// is no answer yet.
  final String? Function() signInWords;

  /// The import of the session that is shown now, or null when none is signed
  /// in (or its binding is gone). Asked at every step, never kept.
  final ImportSession? Function() session;

  /// A context under the app's navigator, or null while there is none.
  final BuildContext? Function() context;

  /// How the confirmation sheet names the account of [session].
  final ShareAccount Function(ImportSession session) accountOf;

  /// Tells the person [words]: reasons and counts only, never a name, a path or
  /// an error text.
  final void Function(String words) tell;

  /// Takes the person to the progress of the share just added to [session].
  final void Function(ImportSession session) showProgress;
}

/// What the person is told when a share is held and nobody is signed in: it waits for the sign-in.
const signInFirstWords = 'Sign in to Stube Photos first.';

/// The same when the screen offers another signed-in account to open: opening it takes the share.
const openOrSignInWords = 'Open an account or sign in first.';

/// What the person is told when taking a share failed unexpectedly. Before Add nothing was sent;
/// after it something may have been queued and stays visible in Shared photos, so nothing is promised.
String shareFailureWords({required bool confirmed}) => confirmed
    ? 'Adding the shared items could not be completed. What was queued stays in Shared photos.'
    : 'That share could not be added. Nothing was sent.';

/// What a Cancel says when the copies it was to delete could not be removed: nobody can try again
/// once the screen is gone, and the next cleanup takes them.
const copiesStayWords =
    'Stube could not remove the copies of the shared items just now. They are removed later.';

/// Takes the shares the platform holds through the whole way to the engine
/// (photos-share-import 4.2 and 4.3), for the signed-in session the app shows:
/// the eligibility gate, bounded staging, the confirmation route, the decision.
///
/// One share at a time: a share that arrives while another is handled is taken
/// after it, from what the platform holds then, never from what the event said.
///
/// **Nothing is done for a share before the app says it is eligible.** The
/// session's own reading (module on, an account bound to a household) is asked
/// before the import is even opened: a share that is refused there creates no
/// queue file, no staging folder and no request, and the platform is told only
/// to finish it, which opens none of its URIs. The gate of the composition then
/// asks again before the platform may open anything and again after, and only
/// the active session's account is ever offered or staged for.
///
/// The confirmation route is the one the person decides in: Add confirms and
/// hands the batch to the engine, Cancel deletes the unconfirmed copies, and a
/// session that ends under an open sheet dismisses it. Nothing is sent before
/// Add.
///
/// **A refusal because another engine owns the account is not the end of a share.** The app can
/// run two Flutter engines in one process, and one of them may be importing for, or signing out,
/// the same account. The share then stays held by the platform, nothing is staged, and the person
/// is told once that it is waiting. The flow asks again every [holdEvery], at most [holdRetries]
/// times, and a later poll or event (the app returning to the front, a new share) takes it again
/// from the start. If the other owner has not let go by then, the share is finished with words that
/// say nothing was sent and to share again. Anything else that closes the import ends the share at
/// once, as before. The share belongs to the engine that began to copy it: an engine that has not
/// ends it only if no other engine copies it, and says nothing when one does (design A11).
///
/// The flow is not armed unless the app is given a bridge: on Android the app is given one
/// (`shareImportFor`), elsewhere nothing here runs.
final class ShareFlow {
  /// A flow over [bridge], asking [host] for what the app knows.
  ShareFlow({
    required this.bridge,
    required this.host,
    this.holdEvery = const Duration(seconds: 3),
    this.holdRetries = 5,
    this.prepareAfter = const Duration(milliseconds: 500),
    this.settleAfterSwap = const Duration(milliseconds: 500),
  }) {
    _events = bridge.events.listen(_onEvent, onError: (Object _) {});
  }

  /// The platform.
  final ShareIntakeBridge bridge;

  /// The app around it.
  final ShareFlowHost host;

  /// How long a share waits between two looks while another engine owns its account.
  final Duration holdEvery;

  /// How many times a share is looked at again before it is ended for good.
  final int holdRetries;

  /// How long a share may be read from its providers before the preparing screen shows.
  final Duration prepareAfter;

  /// How long Add stays off on a sheet that replaced the preparing view.
  final Duration settleAfterSwap;

  late final StreamSubscription<ShareEvent> _events;
  bool _busy = false;
  bool _again = false;
  bool _disposed = false;
  bool _delegated = false;
  ShareDecision? _decision;
  ImportSession? _deciding;

  // The share being read from its providers, and the session it is read for.
  NativeShare? _staging;
  ImportSession? _stagingFor;
  SharePreparation? _preparing;

  /// Whether a share is being handled.
  bool get busy => _busy;

  /// Asks the platform for the share it holds and takes it: at start and when
  /// the app returns to the front, since a share that arrived while the app
  /// was away is held, not announced.
  void poll() => _run();

  /// The session [ended]: a sheet open for it is dismissed, so no decision is
  /// taken for an account that is not shown any more.
  void sessionEnded(ImportSession ended) {
    if (identical(_stagingFor, ended)) {
      _cancelStaging();
      _preparing?.closeAfterFrame();
    }
    if (!identical(_deciding, ended)) return;
    final decision = _decision;
    if (decision != null) unawaited(decision.sessionEnded());
  }

  // The platform stops asking the providers and its copies end as cancelled; the intake then
  // deletes what was staged and ends the share.
  void _cancelStaging() {
    final share = _staging;
    if (share == null) return;
    unawaited(bridge.cancel(share.shareId).catchError((Object _) {}));
  }

  /// Stops listening. A sheet that is open is dismissed.
  void dispose() {
    if (_disposed) return;
    _disposed = true;
    _cancelStaging();
    _preparing?.closeAfterFrame();
    unawaited(_events.cancel());
    final decision = _decision;
    if (decision != null) unawaited(decision.sessionEnded());
  }

  void _onEvent(ShareEvent event) {
    switch (event) {
      case ShareArrived():
        _run();
      case ShareNotHeld():
        host.tell(
          'Stube could not take that share. Try sharing fewer items at once.',
        );
      case CopyProgress():
        break;
    }
  }

  void _run() {
    if (_disposed) return;
    if (_busy) {
      _again = true;
      return;
    }
    _busy = true;
    unawaited(
      _take().whenComplete(() {
        _busy = false;
        _decision = null;
        _deciding = null;
        if (_again && !_disposed) {
          _again = false;
          _run();
        }
      }),
    );
  }

  // The session and binding a share is taken for are pinned before the first await and looked at
  // again after every one: an answer that comes late belongs to what was asked, so it is never
  // taken for whatever account is shown by then.
  //
  // No session yet (the app is still restoring its accounts, or none is signed in) means the share
  // is not asked for at all: it stays held by the platform, and the poll that follows a sign-in
  // takes it for the account that shows then.
  Future<void> _take() async {
    final session = host.session();
    final pinned = session?.stampNow;
    if (session == null && host.signInWords() != null) return _askToSignIn();
    if (session == null || pinned == null) return;
    NativeShare? share;
    try {
      share = await bridge.activeShare();
    } on Object {
      return;
    }
    if (share == null || _disposed) return;
    final held = share;
    _delegated = false;
    try {
      await _handle(held, session, pinned);
    } on Object {
      // The intake ends the share on the platform itself once it has it.
      // A share another engine copies, or already ended, is its copier's to speak of.
      if (!_delegated && !await _release(held)) return;
      host.tell(
        shareFailureWords(confirmed: _decision?.state == DecisionState.added),
      );
    }
  }

  // The share the person was told to sign in for: it stays held, and is taken once an account is
  // signed in. Told once per share, however often the app looks at it.
  int? _toldToSignIn;

  Future<void> _askToSignIn() async {
    final NativeShare? share;
    try {
      share = await bridge.activeShare();
    } on Object {
      return;
    }
    // The answer took time: an account may show now, and then the share is taken, not told about.
    final words = host.signInWords();
    if (share == null ||
        _disposed ||
        words == null ||
        share.shareId == _toldToSignIn) {
      return;
    }
    _toldToSignIn = share.shareId;
    host.tell(words);
  }

  bool _holds(ImportSession session, ImportSessionStamp pinned) =>
      !_disposed &&
      !session.isEnded &&
      identical(host.session(), session) &&
      session.stampNow == pinned;

  Future<void> _moved(NativeShare share) =>
      _refuse(share, _words(Ineligible.generationChanged));

  // Ends a share this engine has not begun to copy. Another engine may have: it is the one that
  // ends that share and says what became of it, so nothing is ended or said here. True when it ended.
  Future<bool> _release(NativeShare share) async {
    try {
      return await bridge.release(share.shareId);
    } on Object {
      // The platform drops it with the process at the latest.
      return true;
    }
  }

  Future<void> _refuse(NativeShare share, String words) async {
    if (await _release(share)) host.tell(words);
  }

  Future<void> _handle(
    NativeShare share,
    ImportSession? session,
    ImportSessionStamp? pinned,
  ) async {
    if (session == null || pinned == null) return _moved(share);
    if (!_holds(session, pinned)) return _moved(share);
    // The app's own answer first: nothing is created for a share it refuses.
    final before = judge(await session.read());
    if (!_holds(session, pinned)) return _moved(share);
    if (before is NotEligible) {
      return _refuse(share, _words(before.reason));
    }
    var opening = await session.tryOpen();
    for (var waited = 0; opening is ImportHeldElsewhere; waited++) {
      if (!_holds(session, pinned)) return _moved(share);
      if (waited == holdRetries) {
        return _refuse(
          share,
          'Stube Photos is still busy with this account. Nothing was sent. Share the '
          'items again in a moment.',
        );
      }
      if (waited == 0) {
        host.tell(
          'Stube Photos is busy with this account. The shared items are waiting.',
        );
      }
      await Future<void>.delayed(holdEvery);
      // The share was taken for this session and binding: once they are not the shown ones it is
      // ended, whatever else was polled meanwhile (an account switch polls). Only then does a
      // poll or a share that came meanwhile take over: it is taken again from the platform.
      if (!_holds(session, pinned)) return _moved(share);
      if (_again) return;
      opening = await session.tryOpen();
    }
    if (!_holds(session, pinned)) return _moved(share);
    if (opening is! ImportOpened) {
      return _refuse(
        share,
        'Stube Photos is not ready to add shared items. Nothing was sent.',
      );
    }
    final composition = opening.composition;
    final eligibility = await composition.intake.check();
    if (!_holds(session, pinned)) return _moved(share);
    if (eligibility is! Eligible) {
      return _refuse(share, _words((eligibility as NotEligible).reason));
    }
    final account = [
      for (final a in eligibility.accounts)
        if (a.scope == pinned.scope && a.household == pinned.household) a,
    ];
    if (account.length != 1 ||
        eligibility.generation != pinned.tokenGeneration) {
      return _moved(share);
    }
    // From here the intake finishes the share on the platform, whatever
    // happens.
    _delegated = true;
    final StageOutcome outcome;
    _staging = share;
    _stagingFor = session;
    // A share that is not read within a moment gets a screen of its own, which becomes the sheet.
    final preparation = SharePreparation(
      onCancel: () => unawaited(_quietly(() => bridge.cancel(share.shareId))),
    );
    _preparing = preparation;
    final showPreparing = Timer(prepareAfter, () {
      final context = host.context();
      if (context == null || !context.mounted || !_holds(session, pinned)) {
        return;
      }
      final route = sharePreparingRoute(
        context: context,
        preparation: preparation,
      );
      preparation.attach(
        route,
        Navigator.of(context).push<ShareRouteResult>(route),
      );
    });
    try {
      try {
        outcome = await composition.intake.stage(
          share,
          account.single,
          eligibility.generation,
          onProgress: preparation.progress,
        );
      } on Object {
        // The intake ended the share on the platform itself.
        if (!preparation.cancelled) host.tell(_words(Ineligible.unavailable));
        return;
      } finally {
        showPreparing.cancel();
        _staging = null;
        _stagingFor = null;
      }
      switch (outcome) {
        case _ when preparation.cancelled:
          // The person cancelled while the providers were asked: what was copied is deleted.
          if (outcome is StageRefused && outcome.copiesStay) {
            host.tell(copiesStayWords);
          }
          if (outcome is Staged) {
            final removed = await ShareDecision(
              share: outcome.share,
              engine: composition.engine,
            ).dismiss();
            if (removed == DecisionOutcome.failed) host.tell(copiesStayWords);
          }
        case StageRefused(:final reason):
          host.tell(_words(reason));
        case StageFull():
          host.tell(
            'Earlier shared items are still waiting. Add or cancel them first.',
          );
        case Staged():
          await _decide(session, pinned, composition, outcome, preparation);
      }
    } finally {
      preparation.close();
      if (identical(_preparing, preparation)) _preparing = null;
    }
  }

  Future<void> _quietly(Future<void> Function() call) async {
    try {
      await call();
    } on Object {
      // The platform drops it with the process at the latest.
    }
  }

  Future<void> _decide(
    ImportSession session,
    ImportSessionStamp pinned,
    ImportComposition composition,
    Staged outcome,
    SharePreparation preparation,
  ) async {
    final staged = outcome.share;
    final decision = ShareDecision(share: staged, engine: composition.engine);
    if (staged.result.staged.isEmpty) {
      await decision.dismiss();
      host.tell(
        _allTooSlow(outcome)
            ? 'The shared items took too long to open. Nothing was sent.'
            : 'None of the shared items could be added. Nothing was sent.',
      );
      return;
    }
    final context = host.context();
    // Staging took time: the share is shown only to the session it was staged for.
    if (context == null || !context.mounted || !_holds(session, pinned)) {
      await decision.dismiss();
      host.tell(_words(Ineligible.generationChanged));
      return;
    }
    _decision = decision;
    _deciding = session;
    final now = session.conditionsNow;
    final shown = host.accountOf(session);
    // The sheet takes the place of the preparing view: Add waits a moment, so a press that was
    // meant for Cancel is not taken for Add.
    final swapping = preparation.shown;
    final body = shareConfirmationBody(
      settle: swapping ? settleAfterSwap : Duration.zero,
      decision: decision,
      accounts: [shown],
      albumsFor: (_) => session.albums(),
      items: [
        for (final item in staged.result.staged)
          ShareItem(
            id: item.id,
            name: item.displayName,
            size: item.size,
            copied: item.size,
            picture: item.mediaType.startsWith('image/')
                ? File(
                    '${composition.engine.area.accountDirectory.path}/'
                    '${staged.result.batchId}/${item.id}',
                  )
                : null,
            video: item.mediaType.startsWith('video/'),
          ),
      ],
      leftOut: outcome.unsupported,
      unidentified: outcome.unidentified,
      unreadable: outcome.unreadable,
      tooSlow: outcome.tooSlow,
      noSpace: outcome.noSpace,
      overSize: outcome.overSize,
      overCap: staged.result.leftOut + outcome.pastCap,
      networkAllowed:
          now != null &&
          networkWait(now.network, cellularAllowed: false) == null,
      initial: shown.identity,
    );
    // On the preparing screen when there is one, so the person sees one screen; else a new route.
    final result = swapping
        ? await preparation.present(body, () => unawaited(decision.dismiss()))
        : await Navigator.of(context)
              .push<ShareRouteResult>(shareBodyRoute(context, body));
    if (result == null) return;
    switch (result.outcome) {
      case ShareRouteOutcome.added:
        if (!session.isEnded) host.showProgress(session);
      case ShareRouteOutcome.dismissed:
        break;
      case ShareRouteOutcome.ended:
        host.tell(switch (result.reason) {
          ShareRouteReason.accountChanged =>
            'The account changed, so the shared items were not added.',
          ShareRouteReason.alreadyDecided => 'That share was already decided.',
          _ => 'The shared items could not be added.',
        });
    }
  }

  // Every item was lost to a provider that took too long, and to nothing else.
  static bool _allTooSlow(Staged outcome) =>
      outcome.tooSlow.isNotEmpty &&
      outcome.unreadable.isEmpty &&
      outcome.unsupported.isEmpty &&
      outcome.unidentified.isEmpty &&
      outcome.noSpace.isEmpty &&
      outcome.overSize.isEmpty;

  static String _words(Ineligible reason) => switch (reason) {
    Ineligible.noAccount => 'Sign in to Stube to add shared photos.',
    Ineligible.noHousehold =>
      'Choose a household in Stube before adding shared photos.',
    Ineligible.moduleOff => 'Photos is not turned on in Stube.',
    Ineligible.signedOut ||
    Ineligible.householdChanged ||
    Ineligible.generationChanged =>
      'The account changed, so the shared items were not added.',
    Ineligible.shareEnded => 'The share ended before it was copied.',
    Ineligible.unavailable =>
      'Stube could not read the shared items. Nothing was added.',
    _ => 'The shared items could not be added.',
  };
}
