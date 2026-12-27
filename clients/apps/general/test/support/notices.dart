import 'package:general/notifications/notifications_source.dart';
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

  @override
  Future<NoticePage> list({String? cursor, int? limit}) async {
    lists.add((cursor: cursor, limit: limit));
    if (failure case final problem?) throw problem;
    if (cursor != null) {
      if (nextFailure case final problem?) throw problem;
    }
    if (cursor != null) return (items: next, nextCursor: null, unread: unread);
    return (
      items: limit == 1 ? items.take(1).toList() : items,
      nextCursor: next.isEmpty ? null : 'more',
      unread: unread,
    );
  }

  @override
  Future<int> markRead(String id) async {
    read.add(id);
    return unread = unread > 0 ? unread - 1 : 0;
  }
}
