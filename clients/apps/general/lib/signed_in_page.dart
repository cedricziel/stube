import 'package:material_ui/material_ui.dart';
import 'package:stube_core/stube_core.dart';
import 'package:stube_module/kept_text.dart';
import 'package:stube_ui/stube_ui.dart';

import 'copy_address_button.dart';
import 'share_address_button.dart';
import 'texts/hub_texts.dart';

/// What General shows once an account is signed in, until its destinations arrive: who is signed
/// in to which server, and Sign out after a confirmation that can be cancelled.
///
/// It shows only what the session and the server returned: the saved display name, the server's
/// name and its canonical origin, never an account or household id.
class SignedInPage extends StatefulWidget {
  /// Creates the page for [session]; [onSignedOut] runs once the account is signed out.
  const SignedInPage({
    required this.session,
    required this.sessions,
    required this.onSignedOut,
    this.onSigningOutChanged,
    this.kept,
    this.onOpenNotes,
    this.intro,
    this.household,
    this.extra,
    super.key,
  });

  /// The signed-in account.
  final AccountSession session;

  /// Signs the account out.
  final AccountSessions sessions;

  /// Called once the account's secret is gone, with a quiet [notice] when something stayed behind.
  final void Function(Server server, String? notice) onSignedOut;

  /// Keeps shell navigation locked while sign-out is in progress.
  final ValueChanged<bool>? onSigningOutChanged;

  /// The text that only this device has; null where nothing keeps any.
  final KeptText? kept;

  /// Opens Notes, which sends that text; null when Hub does not show Notes.
  final VoidCallback? onOpenNotes;

  /// A sentence above the account, such as why the app has nothing else to show yet.
  final String? intro;

  /// The row that shows and changes the household, between the account and Sign out.
  final Widget? household;

  /// A row below the account, such as the way to Settings → Modules.
  final Widget? extra;

  @override
  State<SignedInPage> createState() => _SignedInPageState();
}

class _SignedInPageState extends State<SignedInPage> with AddressSharing {
  bool _busy = false;
  bool _asking = false;
  String? _notice;

  Future<_Answer?> _ask() async {
    final session = widget.session;
    final unsaved =
        await widget.kept?.count(
          session.record.accountId,
          session.tokens.household,
        ) ??
        const UnsavedNotes();
    if (!mounted) return null;
    return showStubeDialog<_Answer>(
      context: context,
      builder: (context) => _ConfirmSignOut(
        origin: canonicalOrigin(session.server.origin).toString(),
        unsaved: unsaved,
        maySave: unsaved.here > 0 && widget.onOpenNotes != null,
      ),
    );
  }

  Future<void> _signOut() async {
    if (_busy || _asking) return;
    _asking = true;
    final _Answer? answer;
    try {
      answer = await _ask();
    } finally {
      _asking = false;
    }
    if (answer == null || !mounted) return;
    if (answer == _Answer.saveFirst) {
      widget.onOpenNotes?.call();
      return;
    }
    setState(() {
      _busy = true;
      _notice = null;
    });
    widget.onSigningOutChanged?.call(true);
    String? said;
    var signedOut = false;
    try {
      switch (await widget.sessions.signOut(widget.session)) {
        case AccountSignedOut():
          signedOut = true;
        case AccountSignOutBlocked():
          said = HubTexts.of(context).signOutBusy;
        case AccountSignOutPartial(:final leftover):
          switch (leftover) {
            case SignOutLeftover.secret || SignOutLeftover.revokedSecret:
              said = HubTexts.of(context).signOutKeptSignIn;
            case SignOutLeftover.record || SignOutLeftover.cache:
              signedOut = true;
              said = HubTexts.signedOutOf(context).signedOutDataLeft;
          }
      }
    } on Object {
      if (mounted) said = HubTexts.of(context).signOutUnfinished;
    }
    // Only after the sign-out, so that one that fails costs nothing.
    if (signedOut &&
        answer == _Answer.signOutAndDelete &&
        await widget.kept?.forget(widget.session.record.accountId) == false &&
        mounted) {
      final left = HubTexts.signedOutOf(context).unsavedTextLeft;
      said = said == null ? left : '$said $left';
    }
    if (!mounted) return;
    widget.onSigningOutChanged?.call(false);
    if (signedOut) {
      widget.onSignedOut(widget.session.server, said);
      return;
    }
    setState(() {
      _busy = false;
      _notice = said;
    });
  }

  @override
  Widget build(BuildContext context) {
    final tokens = Theme.of(context).extension<StubeTokens>()!;
    final text = Theme.of(context).textTheme;
    final says = HubTexts.of(context);
    final session = widget.session;
    final name = session.record.name?.trim() ?? '';
    final address = canonicalOrigin(session.server.origin).toString();
    final serverName = session.server.info.name.trim();
    return StubeTranslated(
      child: Scaffold(
        body: StubeActionPage(
          divided: StubeScaffold.isWide(context),
          body: Column(
            crossAxisAlignment: CrossAxisAlignment.start,
            children: <Widget>[
              if (widget.intro case final intro?) ...<Widget>[
                StubeMessageBlock.info(message: intro),
                SizedBox(height: tokens.space4),
              ],
              Semantics(
                header: true,
                child: Text(
                  name.isEmpty ? says.signedInUnnamed : says.signedInAs(name),
                  style: text.titleLarge,
                ),
              ),
              SizedBox(height: tokens.space2),
              if (serverName.isNotEmpty)
                Text(serverName, style: text.bodyLarge),
              Row(
                children: [
                  Expanded(
                    child: AddressText(
                      shownAddress(session.server.origin),
                      style: text.bodyMedium,
                    ),
                  ),
                  CopyAddressButton(
                    key: ValueKey(widget.session),
                    address: address,
                    enabled: !_busy,
                  ),
                  shareAddressButton(
                    address,
                    key: ValueKey((widget.session, _busy)),
                    enabled: !_busy,
                  ),
                ],
              ),
              if (!_busy) ?shareError(address),
              if (widget.household case final household?
                  when !_busy) ...<Widget>[
                SizedBox(height: tokens.space4),
                household,
              ],
              if (widget.extra case final extra? when !_busy) ...<Widget>[
                SizedBox(height: tokens.space4),
                extra,
              ],
              if (_notice case final notice?) ...<Widget>[
                SizedBox(height: tokens.space4),
                Semantics(
                  liveRegion: true,
                  child: StubeMessageBlock.error(message: notice),
                ),
              ],
            ],
          ),
          actions: <Widget>[
            OutlinedButton(
              onPressed: _busy ? null : _signOut,
              child: Text(
                _busy ? says.signingOut : StubeTexts.of(context).signOut,
              ),
            ),
          ],
        ),
      ),
    );
  }
}

enum _Answer { signOut, signOutAndDelete, saveFirst }

class _ConfirmSignOut extends StatelessWidget {
  const _ConfirmSignOut({
    required this.origin,
    required this.unsaved,
    required this.maySave,
  });

  final String origin;
  final UnsavedNotes unsaved;
  final bool maySave;

  @override
  Widget build(BuildContext context) {
    final says = HubTexts.of(context);
    final colors = Theme.of(context).colorScheme;
    void answer(_Answer? answer) => Navigator.of(context).pop(answer);
    final deletes = unsaved.all > 0;
    return StubeTranslated(
      child: AlertDialog(
        title: Text(says.signOutOf(shownAddress(Uri.parse(origin)))),
        scrollable: true,
        content: Text(
          deletes
              ? [
                  says.unsavedNotes(unsaved.all),
                  if (unsaved.elsewhere > 0)
                    says.unsavedElsewhere(unsaved.elsewhere),
                ].join('\n\n')
              : says.signOutMeaning,
        ),
        actions: <Widget>[
          TextButton(
            autofocus: deletes,
            onPressed: () => answer(null),
            style: touchTarget(),
            child: Text(StubeTexts.of(context).cancel),
          ),
          if (deletes)
            TextButton(
              onPressed: () => answer(_Answer.signOutAndDelete),
              style: touchTarget().merge(
                TextButton.styleFrom(foregroundColor: colors.error),
              ),
              child: Text(says.signOutAndDelete),
            )
          else
            FilledButton(
              onPressed: () => answer(_Answer.signOut),
              style: touchTarget(),
              child: Text(StubeTexts.of(context).signOut),
            ),
          if (maySave)
            FilledButton(
              onPressed: () => answer(_Answer.saveFirst),
              style: touchTarget(),
              child: Text(says.saveFirst),
            ),
        ],
      ),
    );
  }
}
