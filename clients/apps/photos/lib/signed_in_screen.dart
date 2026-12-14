import 'package:http/http.dart' as http;
import 'package:material_ui/material_ui.dart';
import 'package:stube_core/stube_core.dart';
import 'package:stube_ui/stube_ui.dart';

import 'owner_albums_section.dart';
import 'photos_library_navigation.dart';
import 'touch_target.dart';

/// A saved account offered by the signed-in account picker.
typedef SignedInAccountChoice = ({
  String accountKey,
  String label,
  String? explanation,
  VoidCallback? onSelected,
});

/// Where a signed-in person lands.
class SignedInScreen extends StatelessWidget {
  /// Creates the screen for [session].
  const SignedInScreen({
    required this.session,
    this.httpClient,
    this.isSessionActive,
    this.onAuthenticationFailure,
    this.now,
    this.retryDeadline,
    this.onRetryAfter,
    this.onSignOut,
    this.notice,
    this.accountChoices = const [],
    this.libraryContentBuilder,
    this.busy = false,
    super.key,
  });

  /// The signed-in account.
  final AccountSession session;

  /// The app's shared client for authenticated Photos requests.
  final http.Client? httpClient;

  /// Confirms requests and auth callbacks still belong to the active app session.
  final bool Function(AccountSession session)? isSessionActive;

  /// Routes an expired account through account-scoped sign-out and recovery.
  final Future<void> Function(AccountSession session)? onAuthenticationFailure;

  /// Clock used by album retry countdowns, with wall time as the default.
  final DateTime Function()? now;

  /// Latest session-scoped owner album retry deadline.
  final DateTime? Function(AccountSession session)? retryDeadline;

  /// Records a server retry deadline for this account and server.
  final void Function(AccountSession session, DateTime deadline)? onRetryAfter;

  /// Confirms and signs out this active session only.
  final Future<void> Function(AccountSession session)? onSignOut;

  /// Said quietly under the greeting, for example that a choice could not be saved.
  final String? notice;

  /// Accounts available from the saved account restore.
  final List<SignedInAccountChoice> accountChoices;

  /// Optional signed-in Library content. Unset until a real content loader is available.
  final Widget Function(AccountSession session)? libraryContentBuilder;

  /// Whether an account action is already running.
  final bool busy;

  @override
  Widget build(BuildContext context) {
    final tokens = Theme.of(context).extension<StubeTokens>()!;
    final text = Theme.of(context).textTheme;
    final name = session.record.name?.trim();
    final serverName = session.server.info.name.trim();
    final albums =
        httpClient == null ||
            isSessionActive == null ||
            onAuthenticationFailure == null
        ? null
        : OwnerAlbumsSection(
            key: ObjectKey(session),
            session: session,
            httpClient: httpClient!,
            isSessionActive: isSessionActive!,
            onAuthenticationFailure: onAuthenticationFailure!,
            retryDeadline: retryDeadline ?? (_) => null,
            onRetryAfter: onRetryAfter ?? (_, _) {},
            now: now,
          );
    if (libraryContentBuilder case final buildLibrary?) {
      if (albums case final ownerAlbums?) {
        return PhotosLibraryNavigation(
          key: ObjectKey(session),
          library: buildLibrary(session),
          albums: SingleChildScrollView(
            key: const ValueKey<String>('owner-albums-scroll'),
            child: ownerAlbums,
          ),
          accountName: name ?? '',
          onAccount: () => _pickAccount(context),
          notice: notice,
        );
      }
    }
    return Scaffold(
      appBar: AppBar(title: const Text('Photos')),
      body: SafeArea(
        child: Center(
          child: ConstrainedBox(
            constraints: BoxConstraints(maxWidth: tokens.breakpointCompact),
            child: ListView(
              padding: EdgeInsets.all(tokens.space4),
              children: <Widget>[
                Semantics(
                  header: true,
                  child: Text(
                    name == null || name.isEmpty
                        ? 'Signed in'
                        : 'Signed in as $name',
                    style: text.titleLarge,
                  ),
                ),
                SizedBox(height: tokens.space4),
                if (accountChoices.isNotEmpty) ...<Widget>[
                  TextButton(
                    onPressed: busy ? null : () => _pickAccount(context),
                    style: touchTarget(),
                    child: const Text('Switch account'),
                  ),
                  SizedBox(height: tokens.space2),
                ],
                TextButton(
                  onPressed: busy || onSignOut == null
                      ? null
                      : () => _confirmSignOut(context),
                  style: touchTarget(),
                  child: const Text('Sign out'),
                ),
                StubeSettingsGroup(
                  title: 'Account details',
                  children: <Widget>[
                    StubeValueTile(
                      title: 'Server',
                      value: [
                        if (serverName.isNotEmpty) serverName,
                        canonicalOrigin(session.record.server).toString(),
                      ].join('\n'),
                      icon: 'info',
                    ),
                  ],
                ),
                if (albums case final ownerAlbums?)
                  StubeSettingsGroup(
                    title: 'Albums',
                    children: <Widget>[ownerAlbums],
                  ),
                StubeSettingsGroup(
                  title: 'Backup',
                  children: const <Widget>[
                    StubeValueTile(
                      title: 'Photo backup',
                      value: 'Not available yet',
                      icon: 'photos',
                    ),
                  ],
                ),
                if (notice case final said?) ...<Widget>[
                  SizedBox(height: tokens.space4),
                  Semantics(
                    liveRegion: true,
                    child: Text(said, style: text.bodyMedium),
                  ),
                ],
              ],
            ),
          ),
        ),
      ),
    );
  }

  Future<void> _confirmSignOut(BuildContext context) async {
    final confirmed = await showDialog<bool>(
      context: context,
      builder: (context) => AlertDialog(
        scrollable: true,
        title: const Text('Sign out of Photos?'),
        content: const Text(
          'Photos will end this phone’s session and ask the server to revoke it '
          'when reachable. This removes the sign-in and cached media from this '
          'phone. Your backup history stays, so signing in again will not '
          'upload the same photos again.',
        ),
        actions: [
          TextButton(
            onPressed: () => Navigator.pop(context, false),
            child: const Text('Cancel'),
          ),
          FilledButton(
            onPressed: () => Navigator.pop(context, true),
            child: const Text('Sign out'),
          ),
        ],
      ),
    );
    if (confirmed == true && context.mounted) {
      await onSignOut?.call(session);
    }
  }

  void _pickAccount(BuildContext screenContext) => showModalBottomSheet<void>(
    context: screenContext,
    isScrollControlled: true,
    useSafeArea: true,
    builder: (sheetContext) {
      final tokens = Theme.of(sheetContext).extension<StubeTokens>()!;
      final topInset = MediaQuery.viewPaddingOf(sheetContext).top;
      final bottomInset = MediaQuery.viewPaddingOf(sheetContext).bottom;
      return Padding(
        padding: EdgeInsets.only(top: topInset, bottom: bottomInset),
        child: ConstrainedBox(
          constraints: BoxConstraints(
            maxHeight: MediaQuery.sizeOf(sheetContext).height * 0.9,
          ),
          child: Padding(
            padding: EdgeInsets.all(tokens.space4),
            child: Column(
              mainAxisSize: MainAxisSize.min,
              children: [
                Flexible(
                  child: ListView(
                    primary: false,
                    shrinkWrap: true,
                    padding: EdgeInsets.zero,
                    children: [
                      for (final choice in accountChoices)
                        ListTile(
                          title: Text(choice.label),
                          subtitle: choice.explanation == null
                              ? null
                              : Text(choice.explanation!),
                          enabled: choice.onSelected != null && !busy,
                          onTap: choice.onSelected == null || busy
                              ? null
                              : () {
                                  Navigator.pop(sheetContext);
                                  choice.onSelected!();
                                },
                        ),
                    ],
                  ),
                ),
                if (onSignOut != null)
                  TextButton(
                    onPressed: busy
                        ? null
                        : () {
                            Navigator.pop(sheetContext);
                            _confirmSignOut(screenContext);
                          },
                    style: touchTarget(),
                    child: const Text('Sign out'),
                  ),
                TextButton(
                  onPressed: () => Navigator.pop(sheetContext),
                  child: const Text('Cancel'),
                ),
              ],
            ),
          ),
        ),
      );
    },
  );
}
