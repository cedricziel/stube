// The rig the share decision and its route host are tested over: one staged
// share on a real queue (a file database) with real staging, gate and engine, a
// fake server and steps the test can hold or fail.

import 'dart:async';
import 'dart:convert';
import 'dart:io';

import 'package:drift/native.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:photos/import/album_guard.dart';
import 'package:photos/import/destination_rules.dart';
import 'package:photos/import/import_queue.dart';
import 'package:photos/import/share_decision.dart';
import 'package:photos/import/share_eligibility.dart';
import 'package:photos/import/share_sheet.dart';
import 'package:stube_ui/stube_ui.dart';

import 'foreground_support.dart';
import 'share_intake_support.dart';
import 'support.dart';

const album = 'stube:photos:album:018f0f3e-8b2a-7c11-9a4d-6d10a2b3c4a1';
const notGlobal = 'a-trip';

const adaAccount = ShareAccount(
  identity: ShareIdentity(scope: ada, household: 'h1'),
  label: 'Ada',
  serverName: 'home.example',
  householdName: 'Home',
);
const graceAccount = ShareAccount(
  identity: ShareIdentity(scope: grace, household: 'h1'),
  label: 'Grace',
  serverName: 'home.example',
  householdName: 'Home',
);

final add = find.byKey(const ValueKey('share-confirm'));
final cancel = find.byKey(const ValueKey('share-dismiss'));
final ackBox = find.byKey(const ValueKey('share-ack'));
final cellularSwitch = find.byKey(const ValueKey('share-cellular'));
final privateTile = find.byKey(const ValueKey('share-private'));
Finder albumTile(String id) => find.byKey(ValueKey('share-album-$id'));
final errors = find.byWidgetPredicate(
  (w) => w is StubeMessageBlock && w.isError,
);

/// One staged share, its controller and the sheet on screen.
final class Env {
  Env(this.tester, this.dir, this.file);

  final WidgetTester tester;
  final Directory dir;
  final File file;
  late Harness h;
  late StagedShare share;
  late ShareDecision decision;
  final navigator = GlobalKey<NavigatorState>();
  final List<String> steps = [];
  final Map<String, Completer<void>> holds = {};
  final Set<String> fails = {};
  final List<Harness> boots = [];
  List<ShareAccount> accounts = const [adaAccount];
  bool networkAllowed = true;
  DateTime Function()? sheetNow;
  int baseline = 0;

  /// The album service's calls but the own-albums list the sheet reads.
  List<String> get albumWrites => [
    for (final call in h.rig.albums.calls)
      if (call != 'list') call,
  ];

  /// How often the gate asked what the app knows since the share was staged.
  int get asked => h.reader.calls - baseline;

  Future<T> io<T>(Future<T> Function() body) async =>
      (await tester.runAsync(body)) as T;

  Future<void> waitFor(bool Function() done) async {
    for (var i = 0; i < 400 && !done(); i++) {
      await tester.runAsync(
        () => Future<void>.delayed(const Duration(milliseconds: 5)),
      );
      await tester.pump();
    }
    expect(done(), isTrue, reason: 'the condition never held');
  }

  Future<void> idle([int rounds = 4]) async {
    for (var i = 0; i < rounds; i++) {
      await tester.runAsync(
        () => Future<void>.delayed(const Duration(milliseconds: 10)),
      );
      await tester.pump();
    }
  }

  // A tap with no frame after it: the sheet is not rebuilt until [frame].
  Future<void> tapQuiet(Finder finder) =>
      io<void>(() async => tester.tap(finder));

  /// Waits, in real time and without a frame, until the decision has answered.
  Future<void> quiet() async {
    for (var i = 0; i < 400 && _working; i++) {
      await tester.runAsync(
        () => Future<void>.delayed(const Duration(milliseconds: 5)),
      );
    }
    expect(_working, isFalse, reason: 'the decision never answered');
  }

  bool get _working =>
      decision.state == DecisionState.confirming ||
      decision.state == DecisionState.dismissing;

  Future<void> settled() async {
    await waitFor(
      () =>
          decision.state != DecisionState.confirming &&
          decision.state != DecisionState.dismissing,
    );
    await tester.pump();
  }

  Future<Harness> boot({Harness? restartOf}) async {
    final next = await io(
      () => Harness.open(
        executor: NativeDatabase(file),
        restartOf: restartOf,
        albumStep: true,
        watchEvery: const Duration(hours: 1),
      ),
    );
    boots.add(next);
    next.rig.area.onStep = (step) async {
      steps.add(step);
      await holds[step]?.future;
      if (fails.contains(step)) throw const FileSystemException('planted');
    };
    return next;
  }

  List<ShareItem> itemsOf(StagedShare s) => [
    for (final item in s.result.staged)
      ShareItem(
        id: item.id,
        name: item.displayName,
        size: item.size,
        copied: item.size,
      ),
  ];

  ShareDecision controllerFor(StagedShare s) =>
      ShareDecision(share: s, engine: h.engine);

  Widget sheetOf(ShareDecision d, StagedShare s) => d.sheet(
    accounts: accounts,
    albumsFor: (_) => h.rig.albums,
    items: itemsOf(s),
    networkAllowed: networkAllowed,
    initial: adaAccount.identity,
    now: sheetNow ?? h.rig.area.now,
  );

  /// Shows the sheet of [d] on a route, as the app will.
  Future<void> show(ShareDecision d, StagedShare s) async {
    tester.view.physicalSize = const Size(800, 2400);
    tester.view.devicePixelRatio = 1;
    addTearDown(tester.view.reset);
    await tester.pumpWidget(
      MaterialApp(
        navigatorKey: navigator,
        theme: StubeTheme.light(),
        home: const Scaffold(body: Text('home')),
      ),
    );
    unawaited(
      navigator.currentState!.push(
        MaterialPageRoute<void>(builder: (_) => Scaffold(body: sheetOf(d, s))),
      ),
    );
    await tester.pumpAndSettle();
  }

  // Taps run in the real zone: what they start (the engine's run, its timers)
  // must not wait for the test's fake clock.
  Future<void> tap(Finder finder) async {
    await tester.runAsync(() => tester.tap(finder));
    await tester.pump();
  }

  /// The sheet [of]'s own Cancel, called as that (maybe old) widget holds it.
  Future<void> closeBy(ShareConfirmationSheet of) =>
      io<void>(() async => of.onDismiss());

  Future<void> back() async {
    await io(tester.binding.handlePopRoute);
    await tester.pump();
  }

  ShareConfirmationSheet get onScreen => tester.widget<ShareConfirmationSheet>(
    find.byType(ShareConfirmationSheet),
  );

  ShareConfirmation privately([ShareAccount account = adaAccount]) =>
      ShareConfirmation(
        identity: account.identity,
        destination: const PrivateDestination(),
        ack: null,
        cellular: false,
      );

  Future<ImportBatchRow?> row(String id) => io(() => h.rig.queue.batch(id));

  Future<int> rows() async => (await io(() => h.rig.queue.batches())).length;

  Directory batchDir(String id) =>
      Directory('${h.rig.area.accountDirectory.path}/$id');

  Map<String, Object?> manifest(String id) =>
      jsonDecode(File('${batchDir(id).path}/manifest.json').readAsStringSync())
          as Map<String, Object?>;

  String words() => tester.widget<StubeMessageBlock>(errors.first).message;
}

/// Runs [body] over a staged share and its sheet, then tears everything down.
Future<void> scenario(
  WidgetTester tester,
  Future<void> Function(Env e) body, {
  bool networkAllowed = true,
  List<ShareAccount> accounts = const [adaAccount],
  int size = 40,
  bool show = true,
}) async {
  final dir = Directory.systemTemp.createTempSync('stube-decision-');
  final e = Env(tester, dir, File('${dir.path}/queue.db'))
    ..networkAllowed = networkAllowed
    ..accounts = accounts;
  try {
    e.h = await e.boot();
    e.h.rig.albums.listings
      ..clear()
      ..[album] = const AlbumListing(
        id: album,
        role: 'owner',
        name: 'PLANTED-TITLE',
      )
      ..[notGlobal] = const AlbumListing(
        id: notGlobal,
        role: 'owner',
        name: 'PLANTED-TRIP',
      );
    e.h.bridge.items = 1;
    e.h.bridge.declared[0] = size;
    e.share = await e.io(e.h.stage);
    e.baseline = e.h.reader.calls;
    e.decision = e.controllerFor(e.share);
    if (show) await e.show(e.decision, e.share);
    await body(e);
  } finally {
    for (final path in [
      for (final b in e.boots) b.rig.area.accountDirectory.path,
    ]) {
      for (final sub
          in Directory(path).existsSync()
              ? Directory(path).listSync()
              : <FileSystemEntity>[]) {
        if (sub is Directory) unlock(sub.path);
      }
    }
    await e.io(() async {
      for (final b in e.boots.reversed) {
        await b.engine.whenIdle();
      }
      await e.boots.last.dispose();
    });
    dir.deleteSync(recursive: true);
  }
}
