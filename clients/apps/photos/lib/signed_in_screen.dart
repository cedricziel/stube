import 'package:material_ui/material_ui.dart';
import 'package:stube_core/stube_core.dart';
import 'package:stube_ui/stube_ui.dart';

/// Where a signed-in person lands.
class SignedInScreen extends StatelessWidget {
  /// Creates the screen for [session].
  const SignedInScreen({required this.session, super.key});

  /// The signed-in account.
  final AccountSession session;

  @override
  Widget build(BuildContext context) {
    final tokens = Theme.of(context).extension<StubeTokens>()!;
    final text = Theme.of(context).textTheme;
    final name = session.record.name?.trim();
    return Scaffold(
      body: SafeArea(
        child: Center(
          child: SingleChildScrollView(
            padding: EdgeInsets.all(tokens.space6),
            child: ConstrainedBox(
              constraints: BoxConstraints(maxWidth: tokens.breakpointCompact),
              child: Semantics(
                header: true,
                child: Text(
                  name == null || name.isEmpty
                      ? 'Signed in'
                      : 'Signed in as $name',
                  style: text.titleLarge,
                ),
              ),
            ),
          ),
        ),
      ),
    );
  }
}
