import 'package:flutter/foundation.dart';

/// What the Photos tab counts as new: albums, as the Albums button in Photos.
///
/// The app reads it itself, at most once a minute, and takes what open Photos
/// pages report in between.
final class PhotosTabCount extends ValueNotifier<int> {
  /// Creates an empty count.
  PhotosTabCount({this.now = DateTime.now}) : super(0);

  /// The clock the minute is measured on; it goes on while the app sleeps.
  final DateTime Function() now;

  DateTime? _readAt;
  int _reports = 0;
  int _run = 0;
  bool _disposed = false;

  /// Takes what [read] answers, unless a read was begun less than a minute ago.
  /// A report or [clear] while it runs outdates its answer. A null answer is a
  /// read that failed: the count stays and the next call reads again.
  Future<void> refresh(Future<int?> Function() read) async {
    final at = now();
    if (_readAt case final last?
        when at.difference(last) < const Duration(minutes: 1)) {
      return;
    }
    _readAt = at;
    final run = _run;
    final reports = _reports;
    final count = await read();
    if (_disposed || run != _run) return;
    if (count == null) {
      _readAt = null;
      return;
    }
    if (reports == _reports) value = count;
  }

  /// What a Photos page counted; null is nothing.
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
