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
    this.you = const [],
    this.home = const [],
    this.app = const [],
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

  /// The rows about the person, below the account.
  final List<Widget> you;

  /// The rows about the household and its server, below the server's address.
  final List<Widget> home;

  /// The rows about the app on this device. The first one always shows.
  final List<Widget> app;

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

  /// The server's name and address, with the ways to pass the address on.
  Widget _server(BuildContext context) {
    final theme = Theme.of(context);
    final tokens = theme.extension<StubeTokens>()!;
    final server = widget.session.server;
    final address = canonicalOrigin(server.origin).toString();
    final name = server.info.name.trim();
    final large = stubeLargeText(context);
    final host = AddressText(
      shownAddress(server.origin),
      style: name.isEmpty
          ? null
          : theme.textTheme.bodySmall?.copyWith(
              color: theme.colorScheme.onSurfaceVariant,
            ),
    );
    final buttons = Row(
      mainAxisSize: MainAxisSize.min,
      children: [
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
    );
    final failed = _busy ? null : shareError(address);
    return Column(
      crossAxisAlignment: CrossAxisAlignment.start,
      children: [
        ListTile(
          contentPadding: EdgeInsetsDirectional.only(
            start: tokens.space4,
            end: tokens.space1,
          ),
          leading: const StubeIcon('cloud'),
          title: name.isEmpty ? host : Text(name),
          subtitle: name.isEmpty ? null : host,
          trailing: large ? null : buttons,
        ),
        // At large text the words need the room of the buttons.
        if (large)
          Padding(
            padding: EdgeInsets.symmetric(horizontal: tokens.space1),
            child: buttons,
          ),
        if (failed != null)
          Padding(
            padding: EdgeInsets.only(
              left: tokens.space4,
              right: tokens.space4,
              bottom: tokens.space3,
            ),
            child: failed,
          ),
      ],
    );
  }

  @override
  Widget build(BuildContext context) {
    final tokens = Theme.of(context).extension<StubeTokens>()!;
    final says = HubTexts.of(context);
    final name = widget.session.record.name?.trim() ?? '';
    // Where the words of the cards start.
    final beside = EdgeInsets.only(
      left: tokens.space6,
      top: tokens.space4,
      right: tokens.space6,
    );
    return StubeTranslated(
      child: Scaffold(
        body: StubeActionPage(
          divided: StubeScaffold.isWide(context),
          inset: false,
          body: Column(
            crossAxisAlignment: CrossAxisAlignment.stretch,
            children: <Widget>[
              if (widget.intro case final intro?)
                Padding(
                  padding: beside,
                  child: StubeMessageBlock.info(message: intro),
                ),
              StubeSettingsGroup(
                title: says.settingsOfYou,
                card: true,
                children: <Widget>[
                  StubeValueTile(
                    icon: 'user',
                    title: name.isEmpty
                        ? says.signedInUnnamed
                        : says.signedInAs(name),
                  ),
                  if (!_busy) ...widget.you,
                ],
              ),
              StubeSettingsGroup(
                title: says.settingsOfHome,
                card: true,
                children: <Widget>[
                  _server(context),
                  if (!_busy) ...widget.home,
                ],
              ),
              if (!_busy && widget.app.isNotEmpty)
                StubeSettingsGroup(
                  title: says.settingsOfApp,
                  card: true,
                  children: widget.app,
                ),
              if (_notice case final notice?)
                Padding(
                  padding: beside,
                  child: Semantics(
                    liveRegion: true,
                    child: StubeMessageBlock.error(message: notice),
                  ),
                ),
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
