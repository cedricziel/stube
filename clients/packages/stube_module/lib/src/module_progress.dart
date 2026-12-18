import 'package:flutter/foundation.dart';

import 'contract.dart';

/// Where one mounted page's `ctx.progress` reports go.
///
/// A [ModuleWebViewHost] reports every task its page starts or updates and
/// clears the sink when the page's bridge closes (the host is disposed, ends,
/// fails or starts a new page), so a destroyed webview leaves no row behind.
abstract interface class ModuleProgressSink {
  /// Shows or updates the row of [taskId]; a null [state] ends it.
  void report(String taskId, TaskProgress? state);

  /// Ends every row this sink reported; it takes new reports afterwards.
  void clear();

  /// Ends every row this sink reported and refuses every later report, for a
  /// host that is gone.
  void close();
}

/// One row the app shows: a module's running task.
final class ModuleProgressEntry {
  /// Creates the row of [taskId] of [moduleId].
  const ModuleProgressEntry({
    required this.moduleId,
    required this.taskId,
    required this.label,
    required this.done,
    required this.total,
  });

  /// The module that reported the task.
  final String moduleId;

  /// The module's own id of the task.
  final String taskId;

  /// What the task is doing, as the module says it.
  final String label;

  /// Units finished.
  final int done;

  /// Units in all, or null while the size is unknown.
  final int? total;
}

/// The progress rows of one household's modules (mobile-apps task 24.3b.2).
///
/// One row exists per module and task id, in the order tasks first reported.
/// The store belongs above every view of a module, next to the hosts it serves:
/// a row survives leaving the module and ends only when the module reports
/// `null`, the task completes, its page's sink is cleared or the store is
/// disposed. Create a new store for every household and dispose the old one on
/// a switch and on sign-out; a store never takes a report for another
/// household.
///
/// ```dart
/// final store = ModuleProgressStore(householdId: householdId);
/// // Per Files host:
/// ModuleWebViewHost(
///   // ...
///   progress: store.openSource(moduleId: 'files', householdId: householdId),
/// );
/// ```
final class ModuleProgressStore extends ChangeNotifier {
  /// Creates the store of [householdId], the household's global ID.
  ModuleProgressStore({required this.householdId});

  /// The household whose modules this store shows rows for.
  final String householdId;

  final _rows = <(String, String), _Row>{};
  final _sources = <_Source>{};
  var _order = 0;
  var _nextSource = 0;
  var _disposed = false;

  /// The rows to show, oldest first.
  List<ModuleProgressEntry> get entries {
    final rows = _rows.values.toList()..sort((a, b) => a.order - b.order);
    return List.unmodifiable([for (final row in rows) row.entry]);
  }

  /// The sink of one host of [moduleId] opened for [householdId].
  ///
  /// Throws an [ArgumentError] for a household other than the store's, so a
  /// host of another household cannot feed it, and a [StateError] after
  /// [dispose]. Every host needs its own sink; a closed one is not reused.
  ModuleProgressSink openSource({
    required String moduleId,
    required String householdId,
  }) {
    if (householdId != this.householdId) {
      throw ArgumentError.value(
        householdId,
        'householdId',
        'The store is for another household',
      );
    }
    if (_disposed) throw StateError('The progress store was disposed');
    final source = _Source(this, moduleId, _nextSource++);
    _sources.add(source);
    return source;
  }

  /// Ends every row and refuses every later report.
  @override
  void dispose() {
    if (_disposed) return;
    _disposed = true;
    _rows.clear();
    _sources.clear();
    super.dispose();
  }

  void _report(_Source source, String taskId, TaskProgress? state) {
    if (_disposed || !_sources.contains(source)) return;
    final key = (source.moduleId, taskId);
    final existing = _rows[key];
    // A replacement page can reuse a task id while its predecessor winds down.
    if (existing != null && existing.source.sequence > source.sequence) return;
    final done = state != null && _complete(state);
    if (state == null || done) {
      if (existing?.source == source) {
        _rows.remove(key);
        notifyListeners();
      }
      return;
    }
    final row = _Row(
      source,
      ModuleProgressEntry(
        moduleId: source.moduleId,
        taskId: taskId,
        label: state.label,
        done: state.done,
        total: state.total,
      ),
      existing?.order ?? _order++,
    );
    if (existing != null &&
        existing.source == source &&
        existing.entry.label == row.entry.label &&
        existing.entry.done == row.entry.done &&
        existing.entry.total == row.entry.total) {
      return;
    }
    _rows[key] = row;
    notifyListeners();
  }

  void _clear(_Source source) {
    if (_disposed) return;
    final before = _rows.length;
    _rows.removeWhere((_, row) => row.source == source);
    if (_rows.length != before) notifyListeners();
  }

  void _close(_Source source) {
    _clear(source);
    _sources.remove(source);
  }

  static bool _complete(TaskProgress state) {
    final total = state.total;
    return total != null && total > 0 && state.done >= total;
  }
}

final class _Row {
  const _Row(this.source, this.entry, this.order);

  final _Source source;
  final ModuleProgressEntry entry;
  final int order;
}

final class _Source implements ModuleProgressSink {
  _Source(this._store, this.moduleId, this.sequence);

  final int sequence;

  final ModuleProgressStore _store;
  final String moduleId;

  @override
  void report(String taskId, TaskProgress? state) =>
      _store._report(this, taskId, state);

  @override
  void clear() => _store._clear(this);

  @override
  void close() => _store._close(this);
}
