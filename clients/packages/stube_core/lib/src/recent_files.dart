import 'package:http/http.dart' as http;
import 'package:stube_api/stube_api.dart';

import 'account_session_auth_handler.dart';
import 'account_sessions.dart';

/// A file the person may view, as search lists it when asked without words.
final class RecentFile {
  /// Creates the row for the file [id].
  const RecentFile({
    required this.id,
    required this.name,
    required this.icon,
    required this.changedAt,
    this.folder,
    this.inOwnFiles = false,
    this.inSharedSpace = false,
    this.spaceOwner,
  });

  /// The file's global id.
  final String id;

  /// The file's name.
  final String name;

  /// The icon name the server chose.
  final String icon;

  /// When the file's content last changed, as far as its writer's clock knew.
  final DateTime changedAt;

  /// The folder it lies in, when the server says.
  final String? folder;

  /// Whether it lies directly in the person's own space, which the server calls "Home" in
  /// every language.
  final bool inOwnFiles;

  /// Whether it lies directly in the own space of somebody else, [spaceOwner].
  final bool inSharedSpace;

  /// Whose space it is, when the person may see the name.
  final String? spaceOwner;
}

/// The files of the current household changed last, newest first: documents and text files
/// kept by Stube. Pictures, videos and music are left out, so a phone's backup does not fill
/// the list, and so are mounted libraries. The server checks access.
Future<List<RecentFile>> recentFiles({
  required AccountSession session,
  required http.Client httpClient,
  required bool Function() isCurrent,
  required Future<void> Function(AccountSession) onAuthenticationFailure,
  int limit = 4,
}) async {
  final found =
      await CoreApi(
        StubeClient(
          baseUrl: session.server.origin,
          httpClient: httpClient,
          auth: AccountSessionAuthHandler(
            session,
            isCurrent: isCurrent,
            onAuthenticationFailure: onAuthenticationFailure,
          ),
        ),
      ).search(
        type: 'files/file',
        facet: {
          'origin': ['managed'],
          'media': ['application', 'text'],
        },
        limit: '$limit',
      );
  return [
    for (final item in found.items.take(limit))
      if (DateTime.tryParse(item.updatedAt) case final changedAt?
          when item.type_ == 'files/file')
        RecentFile(
          id: item.id,
          name: item.title,
          icon: item.icon,
          changedAt: changedAt.toLocal(),
          folder:
              item.sharedSpace?.folders.lastOrNull ??
              item.subtitle?.split(' › ').last,
          inOwnFiles:
              (item.inOwnSpace ?? false) &&
              !(item.subtitle ?? '').contains(' › '),
          inSharedSpace: item.sharedSpace?.folders.isEmpty ?? false,
          spaceOwner: item.sharedSpace?.ownerName,
        ),
  ];
}
