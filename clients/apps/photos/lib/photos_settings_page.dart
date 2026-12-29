import 'package:flutter/foundation.dart' show ValueListenable;
import 'package:material_ui/material_ui.dart';
import 'package:package_info_plus/package_info_plus.dart';
import 'package:stube_core/stube_core.dart' show AccountSession;
import 'package:stube_ui/stube_ui.dart';

import 'backup_pill.dart';
import 'photos_library_navigation.dart' show PhotosAccountCircle;

/// Another saved account, as `buildAccountLabels` names it: `name on origin`.
typedef PhotosSettingsAccount = ({
  String label,
  String? explanation,
  VoidCallback? onTap,
});

/// An address as a person types it: without `https://`, which is the rule.
String _shortAddress(String origin) => origin.startsWith('https://')
    ? origin.substring('https://'.length)
    : origin;

/// The page behind the avatar: who is signed in, Backup, Account, About and Sign out.
/// It only shows; what a row does is the caller's.
class PhotosSettingsPage extends StatefulWidget {
  /// Creates the page.
  const PhotosSettingsPage({
    required this.name,
    required this.serverName,
    required this.serverAddress,
    required this.serverVersion,
    required this.now,
    required this.backupSummary,
    this.backupRunning,
    this.backupChanges,
    required this.onBackup,
    required this.imports,
    required this.onImports,
    required this.recovery,
    required this.recoveryFor,
    required this.onRecover,
    required this.accounts,
    required this.signOutOffered,
    required this.onSignOut,
    super.key,
  });

  /// The signed-in person's name; may be empty.
  final String name;

  /// What the server calls itself; may be empty.
  final String serverName;

  /// The server's origin.
  final String serverAddress;

  /// The version the server reported.
  final String serverVersion;

  /// The clock "ago" is measured against.
  final DateTime Function() now;

  /// Reads how the backup stands; null offers no state.
  final Future<BackupSummary?> Function()? backupSummary;

  /// Whether a run goes, so the state is read more often.
  final bool Function()? backupRunning;

  /// Tells when a run started or ended.
  final Listenable? backupChanges;

  /// Opens Backup; null leaves the row out.
  final VoidCallback? onBackup;

  /// Whether there is anything under Shared photos; null leaves the row out.
  final ValueListenable<bool>? imports;

  /// Opens Shared photos.
  final VoidCallback? onImports;

  /// The account whose unfinished imports may be removed.
  final ValueListenable<AccountSession?>? recovery;

  /// The account this page is for.
  final AccountSession recoveryFor;

  /// Asks to remove the unfinished imports.
  final VoidCallback? onRecover;

  /// The accounts to switch to.
  final List<PhotosSettingsAccount> accounts;

  /// Whether the app can sign out at all.
  final bool signOutOffered;

  /// Asks to sign out; null while it cannot.
  final VoidCallback? onSignOut;

  @override
  State<PhotosSettingsPage> createState() => _PhotosSettingsPageState();
}

class _PhotosSettingsPageState extends State<PhotosSettingsPage> {
  PackageInfo? _app;

  @override
  void initState() {
    super.initState();
    _readApp();
  }

  /// A version that cannot be read leaves the row out.
  Future<void> _readApp() async {
    try {
      final app = await PackageInfo.fromPlatform();
      if (mounted) setState(() => _app = app);
    } on Object {
      return;
    }
  }

  @override
  Widget build(BuildContext context) {
    final tokens = Theme.of(context).extension<StubeTokens>()!;
    return Scaffold(
      appBar: AppBar(title: const Text('Settings')),
      body: SafeArea(
        child: Align(
          alignment: Alignment.topCenter,
          child: ConstrainedBox(
            constraints: BoxConstraints(maxWidth: tokens.breakpointCompact),
            child: ListenableBuilder(
              listenable: Listenable.merge([widget.imports, widget.recovery]),
              builder: (context, _) => SingleChildScrollView(
                padding: EdgeInsets.all(tokens.space2),
                child: Column(
                  crossAxisAlignment: CrossAxisAlignment.stretch,
                  children: <Widget>[
                    _header(context, tokens),
                    ..._groups(context),
                  ],
                ),
              ),
            ),
          ),
        ),
      ),
    );
  }

  Widget _header(BuildContext context, StubeTokens tokens) {
    final text = Theme.of(context).textTheme;
    final name = widget.name.trim();
    final server = widget.serverName.trim();
    final large = MediaQuery.textScalerOf(context).scale(1) >= 1.5;
    final circle = ExcludeSemantics(
      child: PhotosAccountCircle(name: name, radius: tokens.space6),
    );
    final words = Column(
      crossAxisAlignment: large
          ? CrossAxisAlignment.center
          : CrossAxisAlignment.start,
      children: <Widget>[
        Semantics(
          header: true,
          child: Text(
            name.isEmpty ? 'Signed in' : name,
            style: text.titleLarge,
            textAlign: large ? TextAlign.center : null,
          ),
        ),
        if (server.isNotEmpty)
          Text(
            server,
            style: text.bodySmall,
            textAlign: large ? TextAlign.center : null,
          ),
      ],
    );
    return Padding(
      padding: EdgeInsets.all(tokens.space2),
      child: large
          ? Column(
              children: <Widget>[
                circle,
                SizedBox(height: tokens.space2),
                words,
              ],
            )
          : Row(
              children: <Widget>[
                circle,
                SizedBox(width: tokens.space4),
                Expanded(child: words),
              ],
            ),
    );
  }

  /// The backup's row, with how it stands as the Library's pill says it.
  Widget _backupRow() {
    Widget row(BuildContext context, BackupSummary? summary) => StubeValueTile(
      title: 'Photo backup',
      value: summary == null || summary.kind == BackupPillKind.unknown
          ? 'What is backed up, and when'
          : backupSummaryWords(context, summary, widget.now()),
      onTap: widget.onBackup,
    );
    final read = widget.backupSummary;
    if (read == null) return Builder(builder: (context) => row(context, null));
    return BackupWatch(
      read: read,
      running: widget.backupRunning,
      changes: widget.backupChanges,
      builder: row,
    );
  }

  List<Widget> _groups(BuildContext context) {
    final app = _app;
    final backup = <Widget>[
      if (widget.onBackup != null) _backupRow(),
      if (widget.imports?.value ?? false)
        StubeValueTile(
          title: 'Shared photos',
          value: 'Progress and what was left out',
          onTap: widget.onImports,
        ),
      if (identical(widget.recovery?.value, widget.recoveryFor))
        StubeValueTile(
          title: 'Remove unfinished imports',
          value: 'Stube Photos is holding copies it cannot use',
          onTap: widget.onRecover,
        ),
    ];
    final address = _shortAddress(widget.serverAddress);
    final server = widget.serverName.trim();
    return <Widget>[
      if (backup.isNotEmpty)
        StubeSettingsGroup(title: 'Backup', card: true, children: backup),
      if (widget.accounts.isNotEmpty)
        StubeSettingsGroup(
          title: 'Account',
          card: true,
          children: <Widget>[
            for (final account in widget.accounts) _account(account),
          ],
        ),
      StubeSettingsGroup(
        title: 'About',
        card: true,
        children: <Widget>[
          const StubeLicensesTile(appName: 'Stube Photos', icon: null),
          StubeValueTile(
            title: 'Server',
            value: [if (server.isNotEmpty) server, address].join('\n'),
          ),
          if (app != null)
            StubeValueTile(
              title: 'Version',
              value:
                  'App ${app.version} (${app.buildNumber})\n'
                  'Stube ${widget.serverVersion}',
            ),
        ],
      ),
      if (widget.signOutOffered)
        StubeSettingsGroup(
          card: true,
          children: <Widget>[
            StubeValueTile(
              title: 'Sign out',
              destructive: true,
              onTap: widget.onSignOut,
            ),
          ],
        ),
    ];
  }

  Widget _account(PhotosSettingsAccount account) {
    // The label's last " on " splits the person from the server.
    final at = account.label.lastIndexOf(' on ');
    final who = at < 0 ? account.label : account.label.substring(0, at);
    final where = at < 0
        ? null
        : _shortAddress(account.label.substring(at + ' on '.length));
    final value = [?where, ?account.explanation].join('\n');
    return StubeValueTile(
      key: ValueKey<String>('photos-account:${account.label}'),
      enabled: account.onTap != null,
      title: 'Switch to $who',
      value: value.isEmpty ? null : value,
      onTap: account.onTap,
    );
  }
}
