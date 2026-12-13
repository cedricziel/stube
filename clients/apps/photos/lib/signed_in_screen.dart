import 'package:material_ui/material_ui.dart';
import 'package:stube_core/stube_core.dart';
import 'package:stube_ui/stube_ui.dart';

/// Where a signed-in person lands.
class SignedInScreen extends StatelessWidget {
  /// Creates the screen for [session].
  const SignedInScreen({required this.session, this.notice, super.key});

  /// The signed-in account.
  final AccountSession session;

  /// Said quietly under the greeting, for example that a choice could not be saved.
  final String? notice;

  @override
  Widget build(BuildContext context) {
    final tokens = Theme.of(context).extension<StubeTokens>()!;
    final text = Theme.of(context).textTheme;
    final name = session.record.name?.trim();
    final serverName = session.server.info.name.trim();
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
}
