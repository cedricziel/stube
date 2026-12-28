import 'dart:async';

import 'package:stube_core/stube_core.dart';

import 'native_server.dart';

const noticeAlbum = 'stube:photos:album:$albumUuid';

Notice notice(int n, {bool read = false, String? subject = noticeAlbum}) =>
    Notice(
      id: 'stube:core:notification:$n',
      title: '$n new photos',
      createdAt: DateTime(2026, 3, n),
      read: read,
      subject: subject == null ? null : (id: subject, title: 'Hillside'),
      actor: (name: 'Bea'),
    );

class FakeNotices implements NotificationsSource {
  List<Notice> items = [];

  /// A second page, read with the first one's cursor.
  List<Notice> next = [];
  int unread = 0;
  StubeProblem? failure;

  /// Why a page after the first cannot be read.
  StubeProblem? nextFailure;
  final lists = <({String? cursor, int? limit})>[];
  final read = <String>[];
  final dismissed = <String>[];
  var allRead = 0;

  List<NoticeCategory> switches = [
    (id: 'photos-albums', title: 'Photo albums', inApp: true),
    (id: 'sharing', title: 'Shared with you', inApp: true),
  ];
  final patched = <({String id, bool inApp})>[];

  /// Held back until completed, to leave the switches while one is being saved.
  Completer<void>? patchGate;

  /// Why nothing can be changed.
  StubeProblem? changeFailure;

  /// Held back until completed, to change something while a page is being read.
  Completer<void>? listGate;

  @override
  Future<NoticePage> list({String? cursor, int? limit}) async {
    lists.add((cursor: cursor, limit: limit));
    // What the server held when it was asked, however late the answer.
    final held = (items: items, next: next, unread: unread);
    if (listGate case final gate?) {
      listGate = null;
      await gate.future;
    }
    if (failure case final problem?) throw problem;
    if (cursor != null) {
      if (nextFailure case final problem?) throw problem;
    }
    if (cursor != null) {
      return (items: held.next, nextCursor: null, unread: held.unread);
    }
    return (
      items: limit == 1 ? held.items.take(1).toList() : held.items,
      nextCursor: held.next.isEmpty ? null : 'more',
      unread: held.unread,
    );
  }

  @override
  Future<int> markRead(String id) async {
    read.add(id);
    return unread = unread > 0 ? unread - 1 : 0;
  }

  @override
  Future<void> dismiss(String id) async {
    if (changeFailure case final problem?) throw problem;
    dismissed.add(id);
    if (items.any((n) => n.id == id && !n.read)) unread--;
    items = [...items.where((n) => n.id != id)];
    next = [...next.where((n) => n.id != id)];
  }

  @override
  Future<int> markAllRead() async {
    if (changeFailure case final problem?) throw problem;
    allRead++;
    items = [for (final n in items) n.asRead()];
    next = [for (final n in next) n.asRead()];
    return unread = 0;
  }

  @override
  Future<List<NoticeCategory>> categories() async {
    if (failure case final problem?) throw problem;
    return switches;
  }

  @override
  Future<List<NoticeCategory>> setCategory(
    String id, {
    required bool inApp,
  }) async {
    patched.add((id: id, inApp: inApp));
    if (patchGate case final gate?) await gate.future;
    if (changeFailure case final problem?) throw problem;
    return switches = [
      for (final c in switches)
        c.id == id ? (id: c.id, title: c.title, inApp: inApp) : c,
    ];
  }
}
