import 'package:material_ui/material_ui.dart';
import 'package:stube_core/stube_core.dart';

import '../layout/touch_target.dart';
import '../texts/stube_texts.dart';
import '../theme/tokens.dart';

/// The server asked to be reached at another public address; the person decides. It pops `true`
/// for the new address and `false` for the other choice.
///
/// Nothing has been sent to the new address when this opens; the caller contacts it only after
/// `true`.
class ServerSwitchDialog extends StatelessWidget {
  /// Creates the prompt for [proposal].
  const ServerSwitchDialog({
    required this.proposal,
    this.enteredLabel,
    this.advertisedLabel,
    this.keepLabel,
    this.claim,
    this.note,
    super.key,
  });

  /// The address the server asked to be reached at, and the one it was reached through.
  final ServerSwitchRequired proposal;

  /// What the first address is called: typed by the person, or saved on the phone.
  final String? enteredLabel;

  /// What the second address is called; a saved server's is a claim, not a fact.
  final String? advertisedLabel;

  /// The label of the choice that changes nothing.
  final String? keepLabel;

  /// A line that says the new address is only claimed, shown first.
  final String? claim;

  /// One more line of explanation, when the choice has consequences the person should know.
  final String? note;

  @override
  Widget build(BuildContext context) {
    final tokens = Theme.of(context).extension<StubeTokens>()!;
    final entered = canonicalOrigin(proposal.enteredOrigin);
    final public = canonicalOrigin(proposal.publicUrl);
    final note = this.note;
    final claim = this.claim;
    final says = StubeTexts.of(context);
    return AlertDialog(
      title: Text(says.usePublicAddress),
      scrollable: true,
      // The choices live in the scrolling content: at large text sizes a long origin makes the
      // "Use" label taller than the screen, and fixed actions could not scroll.
      content: Column(
        mainAxisSize: MainAxisSize.min,
        crossAxisAlignment: CrossAxisAlignment.stretch,
        children: <Widget>[
          if (claim != null) ...<Widget>[
            Text(claim, style: Theme.of(context).textTheme.bodyLarge),
            SizedBox(height: tokens.space3),
          ],
          Text(
            enteredLabel ?? says.youEntered,
            style: Theme.of(context).textTheme.bodySmall,
          ),
          Text('$entered'),
          SizedBox(height: tokens.space3),
          Text(
            advertisedLabel ?? says.serverSaysPublic,
            style: Theme.of(context).textTheme.bodySmall,
          ),
          Text('$public'),
          if (note != null) ...<Widget>[
            SizedBox(height: tokens.space3),
            Text(note),
          ],
          SizedBox(height: tokens.space6),
          FilledButton(
            onPressed: () => Navigator.of(context).pop(true),
            style: touchTarget(),
            child: Text(says.use('$public')),
          ),
          SizedBox(height: tokens.space2),
          TextButton(
            onPressed: () => Navigator.of(context).pop(false),
            style: touchTarget(),
            child: Text(keepLabel ?? says.cancel),
          ),
        ],
      ),
    );
  }
}
