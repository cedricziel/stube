import 'package:flutter/foundation.dart';
import 'package:stube_core/stube_core.dart';

import '../modules/read_count.dart';

/// The notices of one account in one household, kept in memory only: they name albums and
/// people.
final class NotificationsController extends ChangeNotifier {
  /// Reads through [source]; [now] is the clock of the count's minute.
  NotificationsController(this.source, {DateTime Function() now = DateTime.now})
    : unread = ReadCount(now: now);

  /// The server's list.
  final NotificationsSource source;

  /// How many notices are unread.
  final ReadCount unread;

  /// The notices last read, or null before the first successful read.
  List<Notice>? get items => _items;
  List<Notice>? _items;

  /// Where the next page starts, or null on the last one.
  String? get nextCursor => _nextCursor;
  String? _nextCursor;

  /// Why the last read of a page failed, or null when it succeeded.
  StubeProblem? get problem => _problem;
  StubeProblem? _problem;

  /// Whether the page that could not be read is one after the first.
  bool get failedOnMore => _problem != null && _asked != null;

  /// The cursor of the page last asked for.
  String? _asked;

  /// Whether a page is being read.
  bool get loading => _loading;
  bool _loading = false;

  /// Whether these notices were dropped, as on sign-out or a household switch.
  bool get disposed => _disposed;
  bool _disposed = false;

  /// How many changes the server has taken, so that a page read across one is read again.
  int _changes = 0;

  /// Whether the language changed while a page was being read.
  bool _otherLanguage = false;

  /// The notices being dismissed.
  final _dismissing = <String>{};
  bool _markingAll = false;

  /// Reads how many are unread; with [throttled], at most once a minute.
  Future<void> count({required bool throttled}) => unread.refresh(() async {
    try {
      return (await source.list(limit: 1)).unread;
    } on Object {
      return null;
    }
  }, throttled: throttled);

  /// Reads the first page again. What was read before stays when this fails, unless access is gone.
  Future<void> load() => _read(null);

  /// Reads what was read before again, as the titles depend on the app's language.
  Future<void> reload() async {
    if (_loading) {
      // Also a later page on its way: the whole list starts over after it.
      _otherLanguage = true;
    } else if (_items != null) {
      await load();
    }
  }

  /// Reads the page after the last one.
  Future<void> loadMore() => _read(_nextCursor);

  /// Reads the page that failed again.
  Future<void> retry() => _read(_asked);

  Future<void> _read(String? cursor) async {
    if (_loading || _disposed) return;
    _loading = true;
    _asked = cursor;
    _problem = null;
    notifyListeners();
    try {
      NoticePage page;
      int before;
      do {
        before = _changes;
        page = await source.list(cursor: cursor);
        if (_disposed) return;
      } while (before != _changes);
      _items = [if (cursor != null) ...?_items, ...page.items];
      _nextCursor = page.nextCursor;
      unread.report(page.unread);
    } on StubeProblem catch (problem) {
      if (_disposed) return;
      _problem = problem;
      // No longer shown to this account, so not kept either. A refused sign-in that has not ended
      // keeps them, and an ended one closes the page.
      if (problem.status == 403 || problem.status == 404) {
        _items = null;
        _nextCursor = null;
        _asked = null;
        unread.report(0);
      }
    } on Object {
      if (_disposed) return;
      _problem = const StubeProblem(
        type: 'urn:stube:problem:unavailable',
        title: "Couldn't load notifications",
        status: 503,
      );
    }
    _loading = false;
    if (_otherLanguage) {
      _otherLanguage = false;
      return _read(null);
    }
    notifyListeners();
  }

  /// Marks [notice] read. A failure leaves it unread: the next read says what holds.
  Future<void> markRead(Notice notice) async {
    if (notice.read || _disposed) return;
    final int left;
    try {
      left = await source.markRead(notice.id);
    } on Object {
      return;
    }
    if (_disposed) return;
    _changes++;
    _items = [
      for (final item in _items ?? const <Notice>[])
        item.id == notice.id ? item.asRead() : item,
    ];
    unread.report(left);
    notifyListeners();
  }

  /// Deletes [notice] on the server; false when that failed and it stays.
  Future<bool> dismiss(Notice notice) async {
    if (_disposed || !_dismissing.add(notice.id)) return true;
    try {
      await source.dismiss(notice.id);
    } on StubeProblem catch (problem) {
      // Gone already, so it leaves the list all the same.
      if (problem.type != 'urn:stube:problem:not-found') return false;
    } on Object {
      return false;
    } finally {
      _dismissing.remove(notice.id);
    }
    await drop(notice);
    return true;
  }

  /// Marks every notice read, on further pages too; false when that failed.
  Future<bool> markAllRead() async {
    if (_disposed || _markingAll) return true;
    _markingAll = true;
    final int left;
    try {
      left = await source.markAllRead();
    } on Object {
      return false;
    } finally {
      _markingAll = false;
    }
    if (_disposed) return true;
    _changes++;
    _items = [for (final item in _items ?? const <Notice>[]) item.asRead()];
    unread.report(left);
    notifyListeners();
    return true;
  }

  /// Takes a notice about something that is gone off the list, and counts again.
  Future<void> drop(Notice notice) async {
    if (_disposed) return;
    _changes++;
    _items = [
      for (final item in _items ?? const <Notice>[])
        if (item.id != notice.id) item,
    ];
    notifyListeners();
    await count(throttled: false);
  }

  @override
  void dispose() {
    _disposed = true;
    unread.dispose();
    super.dispose();
  }
}
