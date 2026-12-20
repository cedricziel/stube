import 'package:flutter/services.dart' show Clipboard, ClipboardData;
import 'package:material_ui/material_ui.dart';
import 'package:share_plus/share_plus.dart';
import 'package:stube_core/stube_core.dart';
import 'package:stube_ui/stube_ui.dart';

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

class _SignedInPageState extends State<SignedInPage> {
  bool _busy = false;
  String? _notice;

  bool _sharing = false;
  bool _shareFailed = false;

  Future<void> _shareAddress(BuildContext button, String address) async {
    if (_sharing || _busy) return;
    final box = button.findRenderObject() as RenderBox;
    final session = widget.session;
    setState(() {
      _sharing = true;
      _shareFailed = false;
    });
    var failed = false;
    try {
      await SharePlus.instance.share(
        ShareParams(
          text: address,
          sharePositionOrigin: box.localToGlobal(Offset.zero) & box.size,
          mailToFallbackEnabled: false,
          downloadFallbackEnabled: false,
        ),
      );
    } on Object {
      failed = true;
    }
    if (!mounted) return;
    setState(() {
      _sharing = false;
      _shareFailed = failed && !_busy && session == widget.session;
    });
  }

  Future<void> _copyAddress(String address) async {
    final session = widget.session;
    var copied = false;
    try {
      await Clipboard.setData(ClipboardData(text: address));
      copied = true;
    } on Object {
      // The platform may refuse clipboard access.
    }
    if (!mounted || _busy || widget.session != session) return;
    showStubeToast(
      ScaffoldMessenger.of(context),
      copied ? 'Server address copied' : "Couldn't copy the server address.",
      kind: copied ? StubeToastKind.success : StubeToastKind.error,
    );
  }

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
          said = "Signing out didn't happen because another task is using this account. You're still signed in. Try again.";
        case AccountSignOutPartial(:final leftover):
          switch (leftover) {
            case SignOutLeftover.secret || SignOutLeftover.revokedSecret:
              said = "Couldn't remove your sign-in from this phone. Try signing out again.";
            case SignOutLeftover.record || SignOutLeftover.cache:
              signedOut = true;
              said = "You're signed out, but some saved data couldn't be removed from this phone.";
          }
      }
    } on Object {
      said =
          "Signing out didn't finish. You may still be signed in. Try again.";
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
    final session = widget.session;
    final name = session.record.name?.trim() ?? '';
    final address = canonicalOrigin(session.server.origin).toString();
    final serverName = session.server.info.name.trim();
    return Scaffold(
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
                name.isEmpty ? "You're signed in" : 'Signed in as $name',
                style: text.titleLarge,
              ),
            ),
            SizedBox(height: tokens.space2),
            if (serverName.isNotEmpty) Text(serverName, style: text.bodyLarge),
            Row(
              children: [
                Expanded(child: Text(address, style: text.bodyMedium)),
                IconButton(
                  tooltip: 'Copy server address',
                  onPressed: _busy ? null : () => _copyAddress(address),
                  icon: const Icon(Icons.copy),
                ),
                Builder(
                  builder: (button) => IconButton(
                    tooltip: 'Share server address',
                    onPressed: _busy || _sharing
                        ? null
                        : () => _shareAddress(button, address),
                    icon: const Icon(Icons.share),
                  ),
                ),
              ],
            ),
            if (_shareFailed && !_busy)
              Semantics(
                liveRegion: true,
                child: StubeMessageBlock.error(
                  message: "Couldn't open the share sheet. Try again.",
                ),
              ),
            if (widget.household case final household? when !_busy) ...<Widget>[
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
            child: Text(_busy ? 'Signing out…' : 'Sign out'),
          ),
        ],
      ),
    );
  }
}

class _ConfirmSignOut extends StatelessWidget {
  const _ConfirmSignOut({required this.origin});

  final String origin;

  @override
  Widget build(BuildContext context) => AlertDialog(
    title: Text('Sign out of $origin?'),
    scrollable: true,
    content: const Text(
      'Stube Hub forgets your sign-in on this phone. Your data stays on the server.',
    ),
    actions: <Widget>[
      TextButton(
        onPressed: () => Navigator.of(context).pop(false),
        style: touchTarget(),
        child: const Text('Cancel'),
      ),
      FilledButton(
        onPressed: () => Navigator.of(context).pop(true),
        style: touchTarget(),
        child: const Text('Sign out'),
      ),
    ],
  );
}
