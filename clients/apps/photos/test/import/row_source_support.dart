// A scripted [ImportRowSource] for widget tests of the progress row and the queue
// screen: readings per batch, the calls it received, and answers a test can hold
// or make fail. No engine, no queue.

import 'dart:async';

import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:photos/backup/account_scope.dart';
import 'package:photos/import/foreground_import.dart';
import 'package:photos/import/import_composition.dart' show ImportSessionStamp;
import 'package:photos/import/import_progress_row.dart';
import 'package:photos/import/import_queue_screen.dart';

class ScriptedSource implements ImportRowSource {
  ScriptedSource(this.reading);

  ImportProgress? reading;
  final others = <String, ImportProgress>{};
  final owedBatches = <String>{};
  bool retryClears = true;
  final changes = StreamController<ImportProgress>.broadcast(sync: true);
  final calls = <String>[];
  Completer<void>? hold;
  Object? fail;

  @override
  Stream<ImportProgress> get progress => changes.stream;
  @override
  ImportProgress? current(String batchId) =>
      reading?.batchId == batchId ? reading : others[batchId];
  @override
  bool cleanupOwed(String batchId) => owedBatches.contains(batchId);
  @override
  bool canCancel(String batchId) => true;
  @override
  bool canResume(String batchId) => true;

  set owed(bool value) =>
      value ? owedBatches.add('b1') : owedBatches.remove('b1');

  Future<void> close() => changes.close();

  Future<void> _act(String name) async {
    calls.add(name);
    await hold?.future;
    if (fail != null) throw fail!;
  }

  @override
  Future<void> cancel(String batchId) => _act('cancel');
  @override
  Future<void> resume(String batchId) => _act('resume');
  @override
  Future<void> retryCleanup(String batchId) async {
    await _act('retry:$batchId');
    if (retryClears) owedBatches.remove(batchId);
  }
}

ImportProgress at(
  ImportPhase phase, {
  int total = 3,
  int settled = 0,
  int leftOut = 0,
  int bytesDone = 0,
  int bytesTotal = 0,
  String? pausedFor,
  bool goesOnByItself = false,
  String batch = 'b1',
  DateTime? createdAt,
}) => ImportProgress(
  batchId: batch,
  phase: phase,
  total: total,
  settled: settled,
  leftOut: leftOut,
  bytesDone: bytesDone,
  bytesTotal: bytesTotal,
  pausedFor: pausedFor,
  goesOnByItself: goesOnByItself,
  createdAt: createdAt,
);

final cancel = find.byKey(const ValueKey('import-cancel'));
final resume = find.byKey(const ValueKey('import-resume'));
final retry = find.byKey(const ValueKey('import-retry'));

/// The queue of one binding. [name] only labels it in a test; the binding is the
/// object, made once, with the stamp it was made for.
final class ScriptedQueue implements ImportQueueSource {
  ScriptedQueue(
    this.name,
    this.batches, [
    Map<String, ImportProgress>? at,
    String server = 'https://home.example',
    String household = 'h1',
    int generation = 1,
  ]) : stamp = ImportSessionStamp(
         scope: AccountScope(server: server, account: 'acct'),
         household: household,
         tokenGeneration: generation,
         aclEpoch: 1,
       ),
       rows = ScriptedSource(null) {
    rows.others.addAll(at ?? const {});
    named[name] = this;
  }

  /// Every queue by [name], so a test can find a row of a binding.
  static final named = <String, ScriptedQueue>{};

  final String name;
  @override
  final ImportSessionStamp stamp;
  @override
  List<String>? batches;
  @override
  final ScriptedSource rows;
  final lists = StreamController<List<String>>.broadcast(sync: true);

  /// How often the list was read again, and what that read does.
  int reloads = 0;
  Completer<void>? reloadHold;
  Object? reloadFails;
  List<String> reloadResult = const [];

  @override
  Stream<List<String>> get changes => lists.stream;

  @override
  Future<List<String>> reload() async {
    reloads++;
    await reloadHold?.future;
    if (reloadFails != null) throw reloadFails!;
    return batches = reloadResult;
  }

  Future<void> close() async {
    await lists.close();
    await rows.close();
  }
}

ScriptedQueue queue(String name, Map<String, ImportProgress> at) =>
    ScriptedQueue(name, at.keys.toList(), at);
