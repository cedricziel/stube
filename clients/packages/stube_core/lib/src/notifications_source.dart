import 'package:stube_api/stube_api.dart';

import 'account_sessions.dart';

/// One notice, as `GET /api/v1/notifications` lists it.
final class Notice {
  /// Creates a notice.
  const Notice({
    required this.id,
    required this.title,
    required this.createdAt,
    this.read = false,
    this.subject,
    this.space,
    this.actor,
  });

  /// Its global id.
  final String id;

  /// What happened. It names no object and no person.
  final String title;

  /// When it was written.
  final DateTime createdAt;

  /// Whether the person has read it.
  final bool read;

  /// What it is about; null for a notice about nothing that opens.
  final NoticeSubject? subject;

  /// Set when the subject is the whole space of somebody else, with the owner's name if the
  /// person may see it. The subject's title says the same in English.
  final ({String? owner})? space;

  /// Who did it; null when nobody in particular did.
  final NoticeActor? actor;

  /// This notice, read.
  Notice asRead() => Notice(
    id: id,
    title: title,
    createdAt: createdAt,
    read: true,
    subject: subject,
    space: space,
    actor: actor,
  );
}

/// The object a notice is about, by its name now.
typedef NoticeSubject = ({String id, String title});

/// Who a notice names; without [name] once they left the household.
typedef NoticeActor = ({String? name});

/// One page of the list, and how many notices are unread, at most 100.
typedef NoticePage = ({List<Notice> items, String? nextCursor, int unread});

/// A kind of notice the person can switch off, and whether its notices arrive in the list.
typedef NoticeCategory = ({String id, String title, bool inApp});

/// The server's notification list, for one account session. Every call throws a [StubeProblem]
/// when the server cannot answer.
abstract interface class NotificationsSource {
  /// A page, newest first.
  Future<NoticePage> list({String? cursor, int? limit});

  /// Marks one notice read; answers with how many stay unread.
  Future<int> markRead(String id);

  /// Deletes one notice. A `not-found` problem means it is already gone.
  Future<void> dismiss(String id);

  /// Marks every notice read; answers with how many stay unread.
  Future<int> markAllRead();

  /// The categories of notice this server sends, with the person's switches.
  Future<List<NoticeCategory>> categories();

  /// Switches one category on or off and leaves the others; answers with all of them.
  Future<List<NoticeCategory>> setCategory(String id, {required bool inApp});
}

/// Makes the list of [session]'s account. Nothing is sent once [isCurrent] says no, and a sign-in
/// the server no longer accepts goes to [onAuthenticationFailure].
typedef NotificationsSourceFactory = NotificationsSource Function(
  AccountSession session, {
  required bool Function() isCurrent,
  required Future<void> Function(AccountSession session)
  onAuthenticationFailure,
});
