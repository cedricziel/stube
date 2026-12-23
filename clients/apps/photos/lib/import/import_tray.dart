import 'dart:async';

import 'package:flutter/foundation.dart';
import 'package:material_ui/material_ui.dart';
import 'package:stube_ui/stube_ui.dart';

import 'foreground_import.dart';
import 'import_composition.dart' show ImportComposition;
import 'import_progress_row.dart' show ImportRowWords;

/// What the tray says first: the most pressing state among the running shares.
enum ImportTrayKind {
  /// A share waits for the person (sign in, switch back, a file that cannot be read, copies that
  /// could not be removed, anything the engine cannot go on from by itself).
  needsPerson,

  /// A share is being prepared, uploaded or added to its album.
  running,

  /// Every open share waits for something that ends by itself (the network, Wi-Fi, the server).
  waiting,
}

/// One reading of every share that has not ended, for ONE row (photos-share-import 4.13).
final class ImportTrayReading {
  /// A reading of [shares] shares in [kind], with [reason] of the first that is why it is [kind].
  const ImportTrayReading({
    required this.kind,
    required this.shares,
    required this.reason,
    required this.added,
    required this.total,
    required this.leftOut,
    required this.bytesDone,
    required this.bytesTotal,
  });

  /// The most pressing state.
  final ImportTrayKind kind;

  /// How many shares are in [kind].
  final int shares;

  /// The engine's reason for the first share in [kind] when it is paused, or `cleanup`.
  final String? reason;

  /// Files added (not left out) over all open shares.
  final int added;

  /// Files over all open shares.
  final int total;

  /// Files left out over all open shares.
  final int leftOut;

  /// Bytes up over all open shares.
  final int bytesDone;

  /// Bytes of all open shares; 0 while no file has a size.
  final int bytesTotal;

  /// The row's first line.
  String get label {
    final many = shares > 1;
    return switch (kind) {
      ImportTrayKind.needsPerson =>
        many ? '$shares shares need you' : 'A share needs you',
      ImportTrayKind.running => many ? 'Uploading $shares shares' : 'Uploading',
      ImportTrayKind.waiting => many ? '$shares shares paused' : 'Paused',
    };
  }

  /// The row's second line: what the person can read of it.
  String get detail => switch (kind) {
    ImportTrayKind.needsPerson =>
      '${reason == _cleanup ? "Couldn't remove temporary copies." : ImportRowWords.pause(reason)} '
          'Tap to open Imports.',
    ImportTrayKind.running => [
      '$added of $total added',
      if (leftOut > 0) '$leftOut left out',
    ].join(' · '),
    ImportTrayKind.waiting => ImportRowWords.pause(reason),
  };

  static const _cleanup = 'cleanup';

  /// What the engine pauses for that ends without the person.
  static const _byItself = {
    'offline',
    'waiting_for_wifi',
    'roaming',
    'no_conditions',
    'conditions_unavailable',
    'unavailable',
    'waiting_asset',
    'not_added_to_album',
    'adding_to_album',
  };

  /// The tray's reading of [open] (every share that has not ended), or null for none.
  /// [cleanupOwed] says which ended shares still owe the removal of their staged copies.
  static ImportTrayReading? of(
    Iterable<ImportProgress> all, {
    required bool Function(String batchId) cleanupOwed,
  }) {
    final open = <(ImportProgress, ImportTrayKind, String?)>[];
    for (final p in all) {
      final over =
          p.phase == ImportPhase.done || p.phase == ImportPhase.cancelled;
      if (over) {
        if (cleanupOwed(p.batchId)) {
          open.add((p, ImportTrayKind.needsPerson, _cleanup));
        }
        continue;
      }
      switch (p.phase) {
        case ImportPhase.paused:
          open.add((
            p,
            _byItself.contains(p.pausedFor)
                ? ImportTrayKind.waiting
                : ImportTrayKind.needsPerson,
            p.pausedFor,
          ));
        default:
          open.add((p, ImportTrayKind.running, null));
      }
    }
    if (open.isEmpty) return null;
    final kind = [
      ImportTrayKind.needsPerson,
      ImportTrayKind.running,
      ImportTrayKind.waiting,
    ].firstWhere((k) => open.any((o) => o.$2 == k));
    final inKind = open.where((o) => o.$2 == kind).toList();
    var added = 0, total = 0, leftOut = 0, bytesDone = 0, bytesTotal = 0;
    for (final (p, _, _) in open) {
      added += p.settled - p.leftOut;
      total += p.total;
      leftOut += p.leftOut;
      bytesDone += p.bytesDone;
      bytesTotal += p.bytesTotal;
    }
    return ImportTrayReading(
      kind: kind,
      shares: inKind.length,
      reason: inKind.first.$3,
      added: added,
      total: total,
      leftOut: leftOut,
      bytesDone: bytesDone,
      bytesTotal: bytesTotal,
    );
  }
}

/// The tray's reading of one engine, kept up to date from the engine's own progress stream (no
/// polling): it starts from the engine's readings now and follows every later one.
final class ImportTrayModel extends ChangeNotifier {
  /// Follows [progress]; [readings] is what the engine holds now.
  ImportTrayModel({
    required Stream<ImportProgress> progress,
    required List<ImportProgress> Function() readings,
    required this._cleanupOwed,
  }) {
    for (final p in readings()) {
      _by[p.batchId] = p;
    }
    _sub = progress.listen((p) {
      _by[p.batchId] = p;
      _publish();
    });
    _reading = _read();
  }

  /// The model of [engine].
  factory ImportTrayModel.of(ForegroundImport engine) => ImportTrayModel(
    progress: engine.progress,
    readings: engine.readings,
    cleanupOwed: engine.cleanupOwed,
  );

  final bool Function(String batchId) _cleanupOwed;
  final _by = <String, ImportProgress>{};
  late final StreamSubscription<ImportProgress> _sub;
  late ImportTrayReading? _reading;
  bool _disposed = false;

  /// What to show now, or null when nothing is open.
  ImportTrayReading? get reading => _reading;

  ImportTrayReading? _read() =>
      ImportTrayReading.of(_by.values, cleanupOwed: _cleanupOwed);

  void _publish() {
    if (_disposed) return;
    _reading = _read();
    notifyListeners();
  }

  @override
  void dispose() {
    if (_disposed) return;
    _disposed = true;
    unawaited(_sub.cancel());
    super.dispose();
  }
}

/// The ONE row for the shares that run, above the Library's navigation: it appears with the first
/// share, follows the engine of [composition], goes when nothing is open and opens Imports on a tap.
class ImportTray extends StatelessWidget {
  /// A tray over the engine that [composition] publishes (none: nothing shows).
  const ImportTray({
    required this.composition,
    required this.onOpen,
    super.key,
  });

  /// The import's published composition, null while there is none.
  final ValueListenable<ImportComposition?> composition;

  /// Opens the Imports screen.
  final VoidCallback onOpen;

  @override
  Widget build(BuildContext context) =>
      ValueListenableBuilder<ImportComposition?>(
        valueListenable: composition,
        builder: (_, made, _) => made == null
            ? const SizedBox.shrink()
            : _TrayFor(
                key: ObjectKey(made.engine),
                engine: made.engine,
                onOpen: onOpen,
              ),
      );
}

class _TrayFor extends StatefulWidget {
  const _TrayFor({required this.engine, required this.onOpen, super.key});

  final ForegroundImport engine;
  final VoidCallback onOpen;

  @override
  State<_TrayFor> createState() => _TrayForState();
}

class _TrayForState extends State<_TrayFor> {
  late final ImportTrayModel _model = ImportTrayModel.of(widget.engine);

  @override
  void dispose() {
    _model.dispose();
    super.dispose();
  }

  @override
  Widget build(BuildContext context) =>
      ImportTrayRow(model: _model, onOpen: widget.onOpen);
}

/// The tray of one [model]: its one row, or no space while nothing is open.
class ImportTrayRow extends StatelessWidget {
  /// A tray that draws [model] and calls [onOpen] on a tap of its row.
  const ImportTrayRow({required this.model, required this.onOpen, super.key});

  /// What to draw.
  final ImportTrayModel model;

  /// Opens the Imports screen.
  final VoidCallback onOpen;

  @override
  Widget build(BuildContext context) => ListenableBuilder(
    listenable: model,
    builder: (context, _) {
      final reading = model.reading;
      return StubeProgressTray(
        label: 'Shares in progress',
        rows: <Widget>[
          if (reading != null)
            Semantics(
              button: true,
              onTapHint: 'Opens Imports',
              child: InkWell(
                key: const ValueKey('import-tray-row'),
                onTap: onOpen,
                child: StubeProgressRow(
                  label: reading.label,
                  done: reading.bytesTotal > 0
                      ? reading.bytesDone
                      : reading.added,
                  total: reading.bytesTotal > 0
                      ? reading.bytesTotal
                      : reading.total,
                  detail: reading.detail,
                ),
              ),
            ),
        ],
      );
    },
  );
}
