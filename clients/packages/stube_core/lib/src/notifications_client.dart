import 'package:http/http.dart' as http;
import 'package:stube_api/stube_api.dart';

import 'account_session_auth_handler.dart';
import 'account_sessions.dart';
import 'household_request.dart';
import 'notifications_source.dart';

/// The notification list of one account session, over `/api/v1/notifications`.
class NotificationsClient implements NotificationsSource {
  /// Creates the list of [session]'s account.
  const NotificationsClient({
    required this.session,
    required this.httpClient,
    required this.isCurrent,
    required this.onAuthenticationFailure,
    this.language,
  });

  /// The account and server whose notices are read.
  final AccountSession session;

  /// Shared HTTP transport.
  final http.Client httpClient;

  /// Whether this exact session, and the caller's view of it, is still active.
  final bool Function() isCurrent;

  /// Account-scoped session end after a refresh and replay both fail.
  final Future<void> Function(AccountSession session) onAuthenticationFailure;

  /// The tag of the language the app is shown in, asked for each request. The server says
  /// titles in it, unless the account chose a language.
  final String Function()? language;

  @override
  Future<NoticePage> list({String? cursor, int? limit}) async {
    final page = await _api.listNotifications(cursor: cursor, limit: limit);
    return (
      items: [for (final item in page.items) _notice(item)],
      nextCursor: page.nextCursor,
      unread: page.unreadCount,
    );
  }

  @override
  Future<int> markRead(String id) async =>
      (await _api.markNotificationsRead(body: MarkRead(ids: [id]))).unreadCount;

  @override
  Future<void> dismiss(String id) =>
      _api.dismissNotification(id: Uri.encodeComponent(id));

  @override
  Future<int> markAllRead() async =>
      (await _api.markNotificationsRead(body: const MarkRead(all: true)))
          .unreadCount;

  @override
  Future<List<NoticeCategory>> categories() async =>
      _categories(await _api.getNotificationPreferences());

  @override
  Future<List<NoticeCategory>> setCategory(
    String id, {
    required bool inApp,
  }) async => _categories(
    await _api.updateNotificationPreferences(
      body: {
        'categories': {
          id: {'in_app': inApp},
        },
      },
    ),
  );

  static List<NoticeCategory> _categories(Preferences preferences) => [
    for (final category in preferences.categories)
      (id: category.id, title: category.title, inApp: category.channels.inApp),
  ];

  static Notice _notice(NotificationItem item) => Notice(
    id: item.id,
    title: item.title,
    createdAt: DateTime.parse(item.createdAt),
    read: item.readAt != null,
    subject: switch (item.subject) {
      null => null,
      final subject => (id: subject.id, title: subject.title),
    },
    actor: switch (item.actor) {
      null => null,
      final actor => (name: actor.name),
    },
  );

  // The paths name no household, so nothing is sent once the caller's view is gone.
  CoreApi get _api => CoreApi(
    StubeClient(
      baseUrl: session.server.origin,
      httpClient: GuardedTransport(_InLanguage(httpClient, language), () {
        if (!isCurrent()) throw StateError('Session changed');
      }),
      auth: AccountSessionAuthHandler(
        session,
        isCurrent: isCurrent,
        onAuthenticationFailure: onAuthenticationFailure,
      ),
    ),
  );
}

/// Adds `Accept-Language` to what goes through [_inner].
final class _InLanguage extends http.BaseClient {
  _InLanguage(this._inner, this._language);

  final http.Client _inner;
  final String Function()? _language;

  @override
  Future<http.StreamedResponse> send(http.BaseRequest request) {
    if (_language?.call() case final tag?) {
      request.headers['accept-language'] = tag;
    }
    return _inner.send(request);
  }
}
