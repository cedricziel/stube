import 'dart:async';

import 'package:flutter/scheduler.dart';
import 'package:flutter/semantics.dart' show SemanticsService;
import 'package:material_ui/material_ui.dart';

import 'album_guard.dart' show AlbumList;
import 'share_decision.dart';
import 'share_eligibility.dart';
import 'share_preparing.dart';
import 'share_sheet.dart';

/// How the confirmation route of one share ended.
enum ShareRouteOutcome {
  /// The share was confirmed.
  added,

  /// The person cancelled and the unconfirmed copies were deleted.
  dismissed,

  /// The share could take no decision any more.
  ended,
}

/// Why, as a reason and never as words: the caller says what it likes, and no
/// error text, path or title travels with it.
enum ShareRouteReason {
  /// Added, and the adoption followed or is queued.
  confirmed,

  /// Added, and the adoption did not follow yet (a restart's recovery does it).
  adoptionWaiting,

  /// The person's Cancel deleted the unconfirmed copies.
  removed,

  /// The account is not signed in here any more, or its household or
  /// generation moved.
  accountChanged,

  /// The share was decided already, elsewhere.
  alreadyDecided,

  /// The staging is not this share's any more (a newer one took its place).
  replaced,

  /// Anything else that ended it.
  notAddable,
}

/// What a closed confirmation route answers with.
final class ShareRouteResult {
  /// The [outcome] and its [reason].
  const ShareRouteResult(this.outcome, this.reason);

  /// How it ended.
  final ShareRouteOutcome outcome;

  /// Why.
  final ShareRouteReason reason;

  @override
  bool operator ==(Object other) =>
      other is ShareRouteResult &&
      other.outcome == outcome &&
      other.reason == reason;

  @override
  int get hashCode => Object.hash(outcome, reason);

  @override
  String toString() => 'ShareRouteResult($outcome, $reason)';
}

/// The route of the confirmation sheet of ONE staged share (task 4.3g): the
/// sheet from [ShareDecision.sheet] on a bottom sheet route, owned by a host
/// that decides when it may close.
///
/// All inputs are injected; [context] only gives the route its themes and its
/// navigator, which the caller pushes it on: `navigator.push(route)` completes
/// with the [ShareRouteResult], or null when something else removed the route.
///
/// Every way to close it (back, a tap outside, a drag, Cancel) is one attempt
/// at [ShareDecision.dismiss] and no more: the route itself never closes on
/// one. It closes when [ShareDecision.state] is terminal, exactly once and with
/// the result that says how. While Add or Cancel is being worked on
/// ([ShareDecision.deciding]) an attempt does nothing, and a failed Add or
/// Cancel leaves the route open with its problem showing and both retryable.
///
/// A route closes only itself: on top it is popped, covered it is removed from
/// under the one on top, and one that is gone (removed, disposed) takes no
/// late answer.
///
/// The share flow builds this route when a share is held and the account is ready.
ModalBottomSheetRoute<ShareRouteResult> shareConfirmationRoute({
  required BuildContext context,
  required ShareDecision decision,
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
}) {
  final body = shareConfirmationBody(
    decision: decision,
    accounts: accounts,
    albumsFor: albumsFor,
    items: items,
    networkAllowed: networkAllowed,
    leftOut: leftOut,
    unidentified: unidentified,
    unreadable: unreadable,
    tooSlow: tooSlow,
    noSpace: noSpace,
    overSize: overSize,
    overCap: overCap,
    initial: initial,
    now: now,
  );
  return shareBodyRoute(context, body);
}

/// A route showing [body], which is given the route it is on.
ModalBottomSheetRoute<ShareRouteResult> shareBodyRoute(
  BuildContext context,
  Widget Function(ModalBottomSheetRoute<ShareRouteResult> route) body,
) {
  late final ModalBottomSheetRoute<ShareRouteResult> route;
  route = _sheetRoute(context, (_) => body(route));
  return route;
}

/// What the confirmation route shows for [decision], given the route it is on: the sheet, owned
/// by the host that decides when the route may close. The preparing route ([sharePreparingRoute])
/// takes it over when staging ends, so a share that took a while stays on one screen.
Widget Function(ModalBottomSheetRoute<ShareRouteResult> route)
shareConfirmationBody({
  required ShareDecision decision,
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
}) =>
    (route) => _ShareConfirmationHost(
      decision: decision,
      route: route,
      sheet: decision.sheet(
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
        now: now,
        settle: settle,
      ),
    );

/// The route of the screen that stands for a share while its providers are asked: the preparing
/// view with its count and Cancel (design D15), which [SharePreparation.present] turns into the
/// confirmation sheet on the same route. Back is Cancel.
ModalBottomSheetRoute<ShareRouteResult> sharePreparingRoute({
  required BuildContext context,
  required SharePreparation preparation,
}) {
  late final ModalBottomSheetRoute<ShareRouteResult> route;
  route = _sheetRoute(
    context,
    (_) => ListenableBuilder(
      listenable: preparation,
      builder: (_, _) {
        final body = preparation.body;
        if (body != null) return _Replaced(child: body(route));
        return PopScope<Object?>(
          canPop: false,
          onPopInvokedWithResult: (didPop, _) {
            if (!didPop) preparation.cancel();
          },
          child: SharePreparingView(preparation: preparation),
        );
      },
    ),
  );
  return route;
}

// The confirmation sheet where the preparing view was: a screen reader is told that the screen
// changed, with its title, and the focus is on it, since the button that had it is gone.
class _Replaced extends StatefulWidget {
  const _Replaced({required this.child});

  final Widget child;

  @override
  State<_Replaced> createState() => _ReplacedState();
}

class _ReplacedState extends State<_Replaced> {
  final _focus = FocusNode(debugLabel: 'share-confirmation');

  @override
  void initState() {
    super.initState();
    WidgetsBinding.instance.addPostFrameCallback((_) {
      // Another route that came on top meanwhile has the person's attention: it keeps it.
      if (!mounted || !(ModalRoute.of(context)?.isCurrent ?? true)) return;
      _focus.requestFocus();
      unawaited(
        SemanticsService.sendAnnouncement(
          View.of(context),
          shareSheetTitle,
          Directionality.of(context),
        ),
      );
    });
  }

  @override
  void dispose() {
    _focus.dispose();
    super.dispose();
  }

  @override
  Widget build(BuildContext context) => Semantics(
    scopesRoute: true,
    namesRoute: true,
    label: shareSheetTitle,
    explicitChildNodes: true,
    child: Focus(focusNode: _focus, child: widget.child),
  );
}

ModalBottomSheetRoute<ShareRouteResult> _sheetRoute(
  BuildContext context,
  WidgetBuilder builder,
) {
  final navigator = Navigator.of(context);
  final localizations = MaterialLocalizations.of(context);
  return ModalBottomSheetRoute<ShareRouteResult>(
    builder: builder,
    capturedThemes: InheritedTheme.capture(
      from: context,
      to: navigator.context,
    ),
    barrierLabel: localizations.scrimLabel,
    barrierOnTapHint: localizations.scrimOnTapHint(
      localizations.bottomSheetLabel,
    ),
    isScrollControlled: true,
    useSafeArea: true,
    settings: const RouteSettings(name: 'photos.share-confirmation'),
  );
}

/// The result a terminal [decision] closes its route with; null while open.
ShareRouteResult? _resultOf(ShareDecision decision) => switch (decision.state) {
  DecisionState.added => ShareRouteResult(
    ShareRouteOutcome.added,
    decision.submission == null
        ? ShareRouteReason.adoptionWaiting
        : ShareRouteReason.confirmed,
  ),
  DecisionState.dismissed => const ShareRouteResult(
    ShareRouteOutcome.dismissed,
    ShareRouteReason.removed,
  ),
  DecisionState.ended => ShareRouteResult(
    ShareRouteOutcome.ended,
    switch (decision.endedFor) {
      Ineligible.alreadyDecided => ShareRouteReason.alreadyDecided,
      Ineligible.stagedMismatch => ShareRouteReason.replaced,
      Ineligible.signedOut ||
      Ineligible.householdChanged ||
      Ineligible.generationChanged ||
      Ineligible.noAccount ||
      Ineligible.noHousehold => ShareRouteReason.accountChanged,
      _ => ShareRouteReason.notAddable,
    },
  ),
  DecisionState.ready ||
  DecisionState.confirming ||
  DecisionState.dismissing => null,
};

// Owns the pop behaviour: the route never pops by itself (canPop is false), so
// every attempt reaches here, and the sheet's own pop callback (which a latched
// sheet may never send) is not relied on.
class _ShareConfirmationHost extends StatefulWidget {
  const _ShareConfirmationHost({
    required this.decision,
    required this.route,
    required this.sheet,
  });

  final ShareDecision decision;
  final ModalBottomSheetRoute<ShareRouteResult> route;
  final Widget sheet;

  @override
  State<_ShareConfirmationHost> createState() => _ShareConfirmationHostState();
}

class _ShareConfirmationHostState extends State<_ShareConfirmationHost> {
  bool _closed = false;
  bool _closing = false;

  @override
  void initState() {
    super.initState();
    widget.decision.addListener(_changed);
    if (_resultOf(widget.decision) != null) _changed();
  }

  @override
  void dispose() {
    widget.decision.removeListener(_changed);
    super.dispose();
  }

  // Only schedules: the decision may end while a build is running (the app's root ends a session
  // as it builds), and a route is never popped or removed from inside a build. The close runs
  // after the frame, and a frame is asked for in case nothing else does.
  void _changed() {
    if (_closed || _closing || !mounted) return;
    if (_resultOf(widget.decision) == null) return;
    _closing = true;
    final scheduler = WidgetsBinding.instance;
    if (scheduler.schedulerPhase == SchedulerPhase.postFrameCallbacks) {
      _close();
      return;
    }
    scheduler
      ..addPostFrameCallback((_) => _close())
      ..ensureVisualUpdate();
  }

  // Looks at everything again: the host, the route and the decision may all have changed since.
  // Only this host's own route is closed, never one that merely is on top.
  void _close() {
    if (_closed || !mounted) return;
    final result = _resultOf(widget.decision);
    if (result == null) return;
    _closed = true;
    final route = widget.route;
    final navigator = route.navigator;
    if (navigator == null || !route.isActive) return;
    if (route.isCurrent) {
      navigator.pop(result);
    } else {
      navigator.removeRoute(route, result);
    }
  }

  void _attempted(bool didPop, Object? result) {
    if (didPop || _closed || widget.decision.deciding) return;
    unawaited(widget.decision.dismiss());
  }

  @override
  Widget build(BuildContext context) => PopScope<Object?>(
    canPop: false,
    onPopInvokedWithResult: _attempted,
    child: widget.sheet,
  );
}
