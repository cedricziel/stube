import 'package:flutter/foundation.dart';

/// A count read from the server, shown on the Photos tab and on the notifications bell.
///
/// The last count stays when a read fails.
final class ReadCount extends ValueNotifier<int> {
  /// Creates an empty count.
  ReadCount({this.now = DateTime.now}) : super(0);

  /// The clock the minute is measured on; it goes on while the app sleeps.
  final DateTime Function() now;

  DateTime? _readAt;
  int _reports = 0;
  int _reads = 0;
  int _run = 0;
  bool _disposed = false;

  /// Takes what [read] answers. With [throttled], not when a read was begun less than a minute
  /// ago. A report, [clear] or a later read while it runs outdates its answer. A null answer is a
  /// read that failed: the count stays and the next call reads again.
  Future<void> refresh(
    Future<int?> Function() read, {
    bool throttled = true,
  }) async {
    final at = now();
    if (_readAt case final last?
        when throttled && at.difference(last) < const Duration(minutes: 1)) {
      return;
    }
    _readAt = at;
    final run = _run;
    final reports = _reports;
    final turn = ++_reads;
    final count = await read();
    if (_disposed || run != _run || turn != _reads) return;
    if (count == null) {
      _readAt = null;
      return;
    }
    if (reports == _reports) value = count;
  }

  /// What a page counted itself; null is nothing.
  void report(int? count) {
    _reports++;
    value = count ?? 0;
  }

  /// Forgets the count, as for another household.
  void clear() {
    _run++;
    _readAt = null;
    value = 0;
  }

  @override
  void dispose() {
    _disposed = true;
    super.dispose();
  }
}
