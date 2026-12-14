import 'package:material_ui/material_ui.dart';
import 'package:stube_core/stube_core.dart';
import 'package:stube_ui/stube_ui.dart';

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
    this.notice,
    this.accountChoices = const [],
    this.busy = false,
    super.key,
  });

  /// The signed-in account.
  final AccountSession session;

  /// Said quietly under the greeting, for example that a choice could not be saved.
  final String? notice;

  /// Accounts available from the saved account restore.
  final List<SignedInAccountChoice> accountChoices;

  /// Whether an account action is already running.
  final bool busy;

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
                if (accountChoices.isNotEmpty) ...<Widget>[
                  TextButton(
                    onPressed: busy ? null : () => _pickAccount(context),
                    style: touchTarget(),
                    child: const Text('Switch account'),
                  ),
                  SizedBox(height: tokens.space2),
                ],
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

  void _pickAccount(BuildContext context) => showModalBottomSheet<void>(
    context: context,
    isScrollControlled: true,
    useSafeArea: true,
    builder: (context) {
      final tokens = Theme.of(context).extension<StubeTokens>()!;
      final bottomInset = MediaQuery.viewPaddingOf(context).bottom;
      return SafeArea(
        child: Padding(
          padding: EdgeInsets.only(bottom: bottomInset),
          child: ConstrainedBox(
            constraints: BoxConstraints(
              maxHeight: MediaQuery.sizeOf(context).height * 0.9,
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
                                    Navigator.pop(context);
                                    choice.onSelected!();
                                  },
                          ),
                      ],
                    ),
                  ),
                  TextButton(
                    onPressed: () => Navigator.pop(context),
                    child: const Text('Cancel'),
                  ),
                ],
              ),
            ),
          ),
        ),
      );
    },
  );
}
