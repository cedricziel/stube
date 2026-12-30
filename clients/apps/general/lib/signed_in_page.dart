import 'package:material_ui/material_ui.dart';
import 'package:stube_core/stube_core.dart';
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
  String? _notice;

  Future<void> _signOut() async {
    if (_busy) return;
    final confirmed = await showDialog<bool>(
      context: context,
      builder: (context) => _ConfirmSignOut(
        origin: canonicalOrigin(widget.session.server.origin).toString(),
      ),
    );
    if (confirmed != true || !mounted) return;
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

class _ConfirmSignOut extends StatelessWidget {
  const _ConfirmSignOut({required this.origin});

  final String origin;

  @override
  Widget build(BuildContext context) => StubeTranslated(
    child: AlertDialog(
      title: Text(
        HubTexts.of(context).signOutOf(shownAddress(Uri.parse(origin))),
      ),
      scrollable: true,
      content: Text(HubTexts.of(context).signOutMeaning),
      actions: <Widget>[
        TextButton(
          onPressed: () => Navigator.of(context).pop(false),
          style: touchTarget(),
          child: Text(StubeTexts.of(context).cancel),
        ),
        FilledButton(
          onPressed: () => Navigator.of(context).pop(true),
          style: touchTarget(),
          child: Text(StubeTexts.of(context).signOut),
        ),
      ],
    ),
  );
}
