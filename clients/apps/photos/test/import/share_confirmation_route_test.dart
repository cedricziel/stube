// The route that hosts the confirmation sheet of ONE staged share (task 4.3g):
// it stays open for what can be tried again, cannot be closed while Add or
// Cancel is being worked on, sends every idle dismissal through the guarded
// Cancel exactly once, closes exactly once on a terminal outcome and says why,
// and a stale or disposed route can neither pop another route nor act on a late
// answer. A real Navigator, real staging, real queue (a file database), real
// gate and engine, a fake server; Add and Cancel are held and failed at the
// staging area's own steps.

import 'dart:async';
import 'dart:io';

import 'package:flutter/scheduler.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:photos/import/import_queue.dart';
import 'package:photos/import/share_confirmation_route.dart';
import 'package:photos/import/share_decision.dart';
import 'package:photos/import/share_eligibility.dart';
import 'package:photos/import/share_intake.dart' show NativeShare;
import 'package:photos/import/share_sheet.dart';
import 'package:stube_ui/stube_ui.dart';

import 'share_decision_support.dart';
import 'share_intake_support.dart';

const _added = ShareRouteResult(
  ShareRouteOutcome.added,
  ShareRouteReason.confirmed,
);
const _removed = ShareRouteResult(
  ShareRouteOutcome.dismissed,
  ShareRouteReason.removed,
);

/// Counts what the navigator did, by kind.
final class _Watch extends NavigatorObserver {
  int pops = 0;
  final List<Route<dynamic>> removed = [];

  /// The scheduler's phase at every pop and removal: a route is never closed inside a build.
  final List<SchedulerPhase> phases = [];

  @override
  void didPop(Route<dynamic> route, Route<dynamic>? previous) {
    pops++;
    phases.add(SchedulerBinding.instance.schedulerPhase);
  }

  @override
  void didRemove(Route<dynamic> route, Route<dynamic>? previous) {
    removed.add(route);
    phases.add(SchedulerBinding.instance.schedulerPhase);
  }
}

/// The routes of one test: a page under them that a stray pop would take.
final class Host {
  Host(this.e);

  final Env e;
  final watch = _Watch();
  final List<ShareRouteResult?> results = [];
  final List<ModalBottomSheetRoute<ShareRouteResult>> routes = [];

  /// Runs once inside the build of a page of the app (not an ancestor of the routes it
  /// pushes), the way a rebuild of the app's root ends a session; [rebuild] asks for it.
  void Function()? duringBuild;
  final ValueNotifier<int> _tick = ValueNotifier<int>(0);

  Future<void> rebuild() async {
    _tick.value++;
    await e.tester.pump();
  }

  NavigatorState get navigator => e.navigator.currentState!;

  Future<void> start() async {
    e.tester.view.physicalSize = const Size(800, 2400);
    e.tester.view.devicePixelRatio = 1;
    addTearDown(e.tester.view.reset);
    await e.tester.pumpWidget(
      MaterialApp(
        navigatorKey: e.navigator,
        navigatorObservers: [watch],
        theme: StubeTheme.light(),
        home: ListenableBuilder(
          listenable: _tick,
          builder: (_, _) {
            final run = duringBuild;
            duringBuild = null;
            run?.call();
            return const Scaffold(body: Text('home'));
          },
        ),
      ),
    );
    unawaited(
      navigator.push(
        MaterialPageRoute<void>(
          builder: (_) => const Scaffold(body: Text('under')),
        ),
      ),
    );
    await frames();
    watch.pops = 0;
  }

  /// A few frames of fake time: a busy sheet never settles.
  Future<void> frames([int n = 12]) async {
    for (var i = 0; i < n; i++) {
      await e.tester.pump(const Duration(milliseconds: 50));
    }
  }

  Future<ModalBottomSheetRoute<ShareRouteResult>> open(
    ShareDecision d,
    StagedShare s,
  ) async {
    final route = shareConfirmationRoute(
      context: e.navigator.currentContext!,
      decision: d,
      accounts: e.accounts,
      albumsFor: (_) => e.h.rig.albums,
      items: e.itemsOf(s),
      networkAllowed: e.networkAllowed,
      initial: adaAccount.identity,
      now: e.sheetNow ?? e.h.rig.area.now,
    );
    routes.add(route);
    unawaited(navigator.push(route).then(results.add));
    await frames();
    return route;
  }

  /// True when no route was popped or removed inside a build, layout or paint.
  bool get neverClosedInAFrame =>
      !watch.phases.contains(SchedulerPhase.persistentCallbacks);

  bool get sheetShown =>
      find.byType(ShareConfirmationSheet).evaluate().isNotEmpty;

  bool get underShown => find.text('under').evaluate().isNotEmpty;

  /// The ways a person can try to close the route.
  Future<void> attempt(String how) async {
    switch (how) {
      case 'back':
        await e.io(e.tester.binding.handlePopRoute);
      case 'barrier':
        await e.io(() async => e.tester.tapAt(const Offset(400, 20)));
      case 'drag':
        await e.io(() async {
          final g = await e.tester.startGesture(
            e.tester.getCenter(find.text('Add to Stube Photos')),
          );
          await g.moveBy(const Offset(0, 40));
          await g.moveBy(const Offset(0, 900));
          await g.up();
        });
      case 'cancel':
        await e.io(() async => e.tester.tap(cancel));
      default:
        throw ArgumentError(how);
    }
    await e.tester.pump();
  }

  int deletes() => e.steps.where((s) => s == 'delete').length;
}

Future<void> hosted(
  WidgetTester tester,
  Future<void> Function(Env e, Host host) body, {
  bool networkAllowed = true,
}) => scenario(tester, networkAllowed: networkAllowed, show: false, (e) async {
  final host = Host(e);
  await host.start();
  await host.open(e.decision, e.share);
  await body(e, host);
});

void main() {
  group('a route that stays open for what can be tried again', () {
    testWidgets('a refused choice is shown, the route stays and the corrected '
        'choice closes it once', (tester) async {
      await hosted(tester, (e, host) async {
        await e.tap(albumTile(notGlobal));
        await e.tap(ackBox);
        await e.tap(add);
        await e.settled();
        await host.frames();

        expect(e.decision.state, DecisionState.ready);
        expect(host.sheetShown, isTrue);
        expect(errors, findsOneWidget);
        expect(host.results, isEmpty);
        expect(host.watch.pops, 0);
        expect(cancel, findsOneWidget);

        await e.tap(privateTile);
        await e.tap(add);
        await e.settled();
        await host.frames();

        expect(host.results, [_added]);
        expect(host.sheetShown, isFalse);
        expect(host.underShown, isTrue);
        expect(host.watch.pops, 1);
      });
    });

    testWidgets('Cancel fails twice, each failure shown, and the third reaches '
        'the gate, deletes the staging and closes the route once', (
      tester,
    ) async {
      await hosted(tester, (e, host) async {
        e.fails.add('delete');
        for (var failed = 1; failed <= 2; failed++) {
          await e.tap(cancel);
          await e.settled();
          await host.frames();

          expect(host.deletes(), failed);
          expect(e.decision.state, DecisionState.ready);
          expect(host.sheetShown, isTrue);
          expect(errors, findsOneWidget);
          expect(host.results, isEmpty);
          expect(e.batchDir('b1').existsSync(), isTrue);
        }

        e.fails.clear();
        await e.tap(cancel);
        await e.settled();
        await host.frames();

        expect(host.deletes(), 3);
        expect(host.results, [_removed]);
        expect(host.watch.pops, 1);
        expect(host.underShown, isTrue);
        expect(e.batchDir('b1').existsSync(), isFalse);
        expect(await e.io(e.h.rig.area.stagedBytes), 0);
      });
    });
  });

  group('no way out while Add or Cancel is being worked on', () {
    for (final how in ['back', 'barrier', 'drag']) {
      testWidgets('$how during a held Add changes nothing and the route '
          'closes once when it lands', (tester) async {
        await hosted(tester, (e, host) async {
          e.holds['adopt'] = Completer<void>();
          await e.tap(add);
          await e.waitFor(() => e.steps.contains('adopt'));
          await host.frames();
          expect(find.text('Adding'), findsOneWidget);

          await host.attempt(how);
          await host.frames();
          await host.attempt(how);
          await host.frames();

          expect(host.sheetShown, isTrue);
          expect(host.results, isEmpty);
          expect(host.watch.pops, 0);
          expect(host.deletes(), 0);
          expect(e.decision.state, DecisionState.confirming);
          expect(e.manifest('b1')['phase'], 'confirmed');

          e.holds['adopt']!.complete();
          await e.settled();
          await host.frames();

          expect(host.results, [_added]);
          expect(host.watch.pops, 1);
          expect(host.deletes(), 0);
          expect(await e.rows(), 1);
        });
      });

      testWidgets('$how during a held Cancel does not close the route or '
          'delete twice', (tester) async {
        await hosted(tester, (e, host) async {
          e.holds['delete'] = Completer<void>();
          await e.tap(cancel);
          await e.waitFor(() => e.steps.contains('delete'));
          await host.frames();
          expect(e.decision.state, DecisionState.dismissing);

          await host.attempt(how);
          await host.frames();
          await host.attempt(how);
          await host.frames();

          expect(host.sheetShown, isTrue);
          expect(host.results, isEmpty);
          expect(host.watch.pops, 0);
          expect(host.deletes(), 1);
          expect(e.decision.state, DecisionState.dismissing);

          e.holds['delete']!.complete();
          await e.settled();
          await host.frames();

          expect(host.results, [_removed]);
          expect(host.watch.pops, 1);
          expect(host.deletes(), 1);
          expect(e.batchDir('b1').existsSync(), isFalse);
        });
      });
    }

    testWidgets('a held Cancel that fails, then the system back: the problem '
        'stays visible and the route open, and back is a retry', (
      tester,
    ) async {
      await hosted(tester, (e, host) async {
        e.holds['delete'] = Completer<void>();
        e.fails.add('delete');
        await e.tap(cancel);
        await e.waitFor(() => e.steps.contains('delete'));
        await e.back();
        await host.frames();
        expect(host.sheetShown, isTrue);

        e.holds['delete']!.complete();
        await e.settled();
        await host.frames();

        expect(e.decision.state, DecisionState.ready);
        expect(e.decision.deciding, isFalse);
        expect(host.sheetShown, isTrue);
        expect(errors, findsOneWidget);
        expect(host.results, isEmpty);
        expect(host.deletes(), 1);

        e.holds.clear();
        await e.back();
        await e.settled();
        await host.frames();
        expect(host.deletes(), 2, reason: 'back is one more try');
        expect(host.sheetShown, isTrue);
        expect(errors, findsOneWidget);

        e.fails.clear();
        await e.back();
        await e.settled();
        await host.frames();

        expect(host.deletes(), 3);
        expect(host.results, [_removed]);
        expect(host.watch.pops, 1);
      });
    });
  });

  group('an idle dismissal goes through the guarded Cancel once', () {
    for (final how in ['back', 'barrier', 'drag', 'cancel']) {
      testWidgets('$how deletes once and closes only after it was deleted', (
        tester,
      ) async {
        await hosted(tester, (e, host) async {
          e.holds['delete'] = Completer<void>();
          await host.attempt(how);
          await e.waitFor(() => e.steps.contains('delete'));
          await host.frames();

          expect(host.sheetShown, isTrue, reason: 'not before it was deleted');
          expect(host.results, isEmpty);
          expect(host.watch.pops, 0);
          expect(e.batchDir('b1').existsSync(), isTrue);

          await host.attempt('back');
          await host.frames();
          expect(host.deletes(), 1);

          e.holds['delete']!.complete();
          await e.settled();
          await host.frames();

          expect(host.deletes(), 1);
          expect(host.results, [_removed]);
          expect(host.watch.pops, 1);
          expect(host.underShown, isTrue);
          expect(e.batchDir('b1').existsSync(), isFalse);
          expect(await e.io(e.h.rig.area.stagedBytes), 0);
          expect(await e.rows(), 0);
          expect(e.asked, 0);
        });
      });
    }
  });

  group('a terminal outcome closes once and says why', () {
    testWidgets('an Add whose adoption did not follow is still an added '
        'share, and says the adoption waits', (tester) async {
      await hosted(tester, (e, host) async {
        e.fails.add('adopt');
        await e.tap(add);
        await e.settled();
        await host.frames();

        expect(host.results, [
          const ShareRouteResult(
            ShareRouteOutcome.added,
            ShareRouteReason.adoptionWaiting,
          ),
        ]);
        expect(host.watch.pops, 1);
        expect(errors, findsNothing);
      });
    });

    testWidgets('a share decided elsewhere ended it, and the route says so', (
      tester,
    ) async {
      await hosted(tester, (e, host) async {
        await e.io(() => e.h.intake.gate.confirm(e.share));
        await e.tap(add);
        await e.settled();
        await host.frames();

        expect(host.results, [
          const ShareRouteResult(
            ShareRouteOutcome.ended,
            ShareRouteReason.alreadyDecided,
          ),
        ]);
        expect(host.watch.pops, 1);
        expect(host.deletes(), 0);
      });
    });

    testWidgets('an account that signed out under a held Add ends the share '
        'once, for the account', (tester) async {
      await hosted(tester, (e, host) async {
        e.h.reader.hold = Completer<void>();
        await e.tap(add);
        await e.waitFor(() => e.h.reader.calls > e.baseline);
        e.h.reader.answer = const SnapshotProblem(Ineligible.signedOut);
        await host.attempt('back');
        await host.frames();
        expect(host.results, isEmpty);

        e.h.reader.hold!.complete();
        await e.settled();
        await host.frames();

        expect(host.results, [
          const ShareRouteResult(
            ShareRouteOutcome.ended,
            ShareRouteReason.accountChanged,
          ),
        ]);
        expect(host.watch.pops, 1);
        expect(await e.rows(), 0);
      });
    });

    testWidgets('a share restaged under its batch id ends the old route as '
        'replaced and the newer staging stays', (tester) async {
      await hosted(tester, (e, host) async {
        await e.io(() => e.h.rig.area.deleteBatch('b1'));
        e.h.rig.stagingWorld.advance(const Duration(minutes: 1));
        await e.io(
          () => e.h.intake.gate.stage('b1', h1, 1, [streamed('s0', 40)]),
        );
        final before = host.deletes();
        final bytes = await e.io(e.h.rig.area.stagedBytes);

        await e.tap(cancel);
        await e.settled();
        await host.frames();

        expect(host.results, [
          const ShareRouteResult(
            ShareRouteOutcome.ended,
            ShareRouteReason.replaced,
          ),
        ]);
        expect(host.deletes(), before);
        expect(await e.io(e.h.rig.area.stagedBytes), bytes);
        expect(e.manifest('b1')['phase'], 'unconfirmed');
      });
    });

    testWidgets('a decision that was already over when the route was built '
        'closes it once', (tester) async {
      await scenario(tester, show: false, (e) async {
        await e.io(() => e.decision.confirm(e.privately()));
        expect(e.decision.state, DecisionState.added);
        final host = Host(e);
        await host.start();
        await host.open(e.decision, e.share);
        await host.frames();

        expect(host.results, [_added]);
        expect(host.watch.pops, 1);
        expect(host.neverClosedInAFrame, isTrue);
        expect(host.underShown, isTrue);
      });
    });

    testWidgets('once closed, nothing more closes anything: late taps, a '
        'second Add and the old sheet\'s own Cancel', (tester) async {
      await hosted(tester, (e, host) async {
        final sheet = e.onScreen;
        await e.tap(add);
        await e.settled();
        await host.frames();
        expect(host.results, [_added]);

        await e.closeBy(sheet);
        await e.io(() async => sheet.onConfirm(e.privately()));
        expect(
          await e.io(() => e.decision.confirm(e.privately())),
          DecisionOutcome.closed,
        );
        expect(await e.io(() => e.decision.dismiss()), DecisionOutcome.closed);
        await host.frames();

        expect(host.results, [_added]);
        expect(host.watch.pops, 1, reason: 'the page under it is still there');
        expect(host.underShown, isTrue);
        expect(host.deletes(), 0);
        expect(await e.rows(), 1);
      });
    });
  });

  group('the session ends while the framework is building', () {
    // The decision is terminal at once (no Add can run), but no listener of it touches a route
    // or marks a widget dirty inside a build: they hear it, and the route closes, after the frame.
    testWidgets('closes the route after the frame, with no framework error', (
      tester,
    ) async {
      await hosted(tester, (e, host) async {
        host.duringBuild = () => unawaited(e.decision.sessionEnded());
        await host.rebuild();

        expect(tester.takeException(), isNull);
        expect(e.decision.state, DecisionState.ended);
        await host.frames();

        expect(tester.takeException(), isNull);
        expect(host.results, [
          const ShareRouteResult(
            ShareRouteOutcome.ended,
            ShareRouteReason.accountChanged,
          ),
        ]);
        expect(host.watch.pops, 1);
        expect(host.neverClosedInAFrame, isTrue);
        expect(host.sheetShown, isFalse);
        expect(host.underShown, isTrue);
      });
    });

    testWidgets('its listeners hear the end once, after the frame', (
      tester,
    ) async {
      await hosted(tester, (e, host) async {
        var heard = 0;
        var stateWhenHeard = DecisionState.ready;
        e.decision.addListener(() {
          heard++;
          stateWhenHeard = e.decision.state;
        });
        host.duringBuild = () {
          unawaited(e.decision.sessionEnded());
          expect(e.decision.state, DecisionState.ended);
          expect(heard, 0, reason: 'nothing is told inside the build');
        };
        await host.rebuild();
        await host.frames();

        expect(heard, 1);
        expect(stateWhenHeard, DecisionState.ended);
      });
    });

    testWidgets('keeps the decision terminal at once: a tap in the same frame '
        'sends nothing', (tester) async {
      await hosted(tester, (e, host) async {
        host.duringBuild = () => unawaited(e.decision.sessionEnded());
        await host.rebuild();

        expect(
          await e.io(() => e.decision.confirm(e.privately())),
          DecisionOutcome.closed,
        );
        await host.frames();

        expect(e.steps, isNot(contains('adopt')));
        expect(host.results, hasLength(1));
        expect(tester.takeException(), isNull);
      });
    });

    testWidgets('a failed deletion still closes the route, and says nothing '
        'was removed', (tester) async {
      await hosted(tester, (e, host) async {
        e.fails.add('delete');
        host.duringBuild = () => unawaited(e.decision.sessionEnded());
        await host.rebuild();
        await e.settled();
        await host.frames();

        expect(tester.takeException(), isNull);
        expect(host.results, hasLength(1));
        expect(host.results.single!.outcome, ShareRouteOutcome.ended);
        expect(host.watch.pops, 1);
        expect(host.underShown, isTrue);
      });
    });

    testWidgets('a deletion that answers after the end changes nothing', (
      tester,
    ) async {
      await hosted(tester, (e, host) async {
        e.holds['delete'] = Completer<void>();
        host.duringBuild = () => unawaited(e.decision.sessionEnded());
        await host.rebuild();
        await e.waitFor(() => e.steps.contains('delete'));
        await host.frames();
        expect(host.results, hasLength(1));

        e.holds['delete']!.complete();
        await e.settled();
        await host.frames();

        expect(tester.takeException(), isNull);
        expect(host.results, hasLength(1));
        expect(host.watch.pops, 1);
        expect(e.decision.state, DecisionState.ended);
      });
    });

    testWidgets('a route another route covers is removed from under it, and '
        'the one on top is neither popped nor touched', (tester) async {
      await hosted(tester, (e, host) async {
        e.h.bridge.active = NativeShare(shareId: 2, itemCount: 1);
        final other = await e.io(e.h.stage);
        final second = e.controllerFor(other);
        final top = await host.open(second, other);
        expect(top.isCurrent, isTrue);

        host.duringBuild = () => unawaited(e.decision.sessionEnded());
        await host.rebuild();
        await host.frames();

        expect(tester.takeException(), isNull);
        expect(host.results, hasLength(1));
        expect(host.watch.removed, [host.routes.first]);
        expect(host.watch.pops, 0);
        expect(host.neverClosedInAFrame, isTrue);
        expect(top.isCurrent, isTrue);
        expect(host.sheetShown, isTrue);
        expect(second.state, DecisionState.ready);
      });
    });

    testWidgets('a route taken off the stack before the frame is over is left '
        'alone and gets no second close', (tester) async {
      await hosted(tester, (e, host) async {
        host.duringBuild = () {
          // First in the frame's after-callbacks, so the route is gone before the close runs.
          WidgetsBinding.instance.addPostFrameCallback(
            (_) => host.navigator.removeRoute(host.routes.first),
          );
          unawaited(e.decision.sessionEnded());
        };
        await host.rebuild();
        await host.frames();

        expect(tester.takeException(), isNull);
        expect(host.results, [null]);
        expect(host.watch.pops, 0);
        expect(host.underShown, isTrue);
      });
    });

    testWidgets('a host that is unmounted before the frame is over is left '
        'alone', (tester) async {
      await hosted(tester, (e, host) async {
        unawaited(e.decision.sessionEnded());
        // The whole tree goes in the frame that would have closed the route.
        await tester.pumpWidget(const SizedBox());
        await tester.pump();

        expect(tester.takeException(), isNull);
        expect(host.sheetShown, isFalse);
      });
    });

    testWidgets('outside a build the route closes after one frame, without '
        'anything else asking for it', (tester) async {
      await hosted(tester, (e, host) async {
        unawaited(e.decision.sessionEnded());
        expect(e.decision.state, DecisionState.ended);
        expect(
          tester.binding.hasScheduledFrame,
          isTrue,
          reason: 'an idle app must be asked for the frame that closes it',
        );

        await tester.pump();

        expect(host.watch.pops, 1);
        await host.frames();
        expect(host.results, hasLength(1));
        expect(host.sheetShown, isFalse);
        expect(tester.takeException(), isNull);
      });
    });
  });

  group('a stale or disposed route acts on nothing but itself', () {
    testWidgets('a route another route covers is removed when its share ends '
        'and the one on top is neither popped nor touched', (tester) async {
      await hosted(tester, (e, host) async {
        e.holds['adopt'] = Completer<void>();
        await e.tap(add);
        await e.waitFor(() => e.steps.contains('adopt'));
        e.h.bridge.active = NativeShare(shareId: 2, itemCount: 1);
        final other = await e.io(e.h.stage);
        final second = e.controllerFor(other);
        final top = await host.open(second, other);
        expect(top.isCurrent, isTrue);

        e.holds['adopt']!.complete();
        await e.settled();
        await host.frames();

        expect(host.results, [_added]);
        expect(host.watch.removed, [host.routes.first]);
        expect(host.watch.pops, 0, reason: 'nothing was popped');
        expect(top.isCurrent, isTrue);
        expect(host.sheetShown, isTrue);
        expect(second.state, DecisionState.ready);
        expect(host.deletes(), 0);
      });
    });

    testWidgets('a route taken off the stack under a held Cancel gets no '
        'late pop, setState or second result', (tester) async {
      await hosted(tester, (e, host) async {
        e.holds['delete'] = Completer<void>();
        await e.tap(cancel);
        await e.waitFor(() => e.steps.contains('delete'));
        host.navigator.removeRoute(host.routes.first);
        await host.frames();
        expect(host.sheetShown, isFalse);
        expect(host.results, [null]);
        expect(host.underShown, isTrue);

        e.holds['delete']!.complete();
        await e.settled();
        await host.frames();

        expect(tester.takeException(), isNull);
        expect(host.results, [null]);
        expect(host.watch.pops, 0);
        expect(host.underShown, isTrue);
        expect(e.decision.state, DecisionState.dismissed);
        expect(e.batchDir('b1').existsSync(), isFalse);
      });
    });

    testWidgets('a route taken off the stack under a held Add gets no late '
        'answer either', (tester) async {
      await hosted(tester, (e, host) async {
        e.holds['adopt'] = Completer<void>();
        await e.tap(add);
        await e.waitFor(() => e.steps.contains('adopt'));
        host.navigator.removeRoute(host.routes.first);
        await host.frames();

        e.holds['adopt']!.complete();
        await e.settled();
        await host.frames();

        expect(tester.takeException(), isNull);
        expect(host.results, [null]);
        expect(host.watch.pops, 0);
        expect(host.underShown, isTrue);
        expect(e.decision.state, DecisionState.added);
        expect(await e.rows(), 1);
      });
    });

    testWidgets('an old route over a restaged batch id cannot delete the '
        'newer staging, nor pop the newer route', (tester) async {
      await hosted(tester, (e, host) async {
        final old = e.onScreen;
        await e.io(() => e.h.rig.area.deleteBatch('b1'));
        e.h.rig.stagingWorld.advance(const Duration(minutes: 1));
        final staged = await e.io(
          () => e.h.intake.gate.stage('b1', h1, 1, [streamed('s0', 40)]),
        ) as Staged;
        final newer = e.controllerFor(staged.share);
        final top = await host.open(newer, staged.share);
        final bytes = await e.io(e.h.rig.area.stagedBytes);
        final before = host.deletes();

        await e.closeBy(old);
        await e.settled();
        await host.frames();

        expect(e.decision.state, DecisionState.ended);
        expect(host.deletes(), before);
        expect(await e.io(e.h.rig.area.stagedBytes), bytes);
        expect(e.manifest('b1')['phase'], 'unconfirmed');
        expect(host.results, [
          const ShareRouteResult(
            ShareRouteOutcome.ended,
            ShareRouteReason.replaced,
          ),
        ]);
        expect(host.watch.pops, 0);
        expect(top.isCurrent, isTrue);
        expect(newer.state, DecisionState.ready);

        await e.tap(cancel);
        await e.waitFor(() => newer.state == DecisionState.dismissed);
        await host.frames();
        expect(host.results, hasLength(2));
        expect(host.results.last, _removed);
        expect(e.batchDir('b1').existsSync(), isFalse);
      });
    });
  });

  group('what the sheet did before still holds on the route', () {
    testWidgets('the album, the acknowledgement and the mobile data choice '
        'reach the queue, and Add pressed twice confirms once', (tester) async {
      await hosted(tester, networkAllowed: false, (e, host) async {
        await e.tap(albumTile(album));
        await e.tap(ackBox);
        await e.tap(cellularSwitch);
        await e.io(() async {
          await tester.tap(add);
          await tester.tap(add);
        });
        await e.settled();
        await host.frames();

        expect(host.results, [_added]);
        final row = (await e.row('b1'))!;
        expect(row.albumId, album);
        expect(row.cellularOk, isTrue);
        expect(AudienceAck.parse(row.albumAck)!.albumId, album);
        expect(await e.rows(), 1);
        expect(e.asked, 2, reason: 'one confirm, one adoption');
      });
    });

    testWidgets('no screen or route constructs the host yet', (tester) async {
      final owners = <String>[];
      for (final f in Directory('lib').listSync(recursive: true)) {
        if (f is! File || !f.path.endsWith('.dart')) continue;
        if (f.path.startsWith('lib/import/')) continue;
        final text = f.readAsStringSync();
        if (RegExp(r'\b(shareConfirmationRoute|ShareConfirmationHost)\(')
            .hasMatch(text)) {
          owners.add(f.path);
        }
      }
      expect(owners, isEmpty);
    });
  });
}
