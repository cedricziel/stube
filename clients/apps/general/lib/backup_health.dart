import 'dart:async';

import 'package:http/http.dart' as http;
import 'package:material_ui/material_ui.dart';
import 'package:stube_api/stube_api.dart';
import 'package:stube_core/stube_core.dart';
import 'package:stube_ui/stube_ui.dart';

/// The instance administrator's read-only backup report in Hub Settings.
class BackupHealth extends StatefulWidget {
  /// Reads through the same authenticated transport as the household settings.
  const BackupHealth({
    required this.session,
    required this.httpClient,
    required this.onAuthenticationFailure,
    super.key,
  });

  /// The signed-in account whose current administrator status is checked.
  final AccountSession session;

  /// The shell’s shared transport.
  final http.Client httpClient;

  /// Ends the current session after a confirmed authentication failure.
  final Future<void> Function(AccountSession) onAuthenticationFailure;

  @override
  State<BackupHealth> createState() => _BackupHealthState();
}

class _BackupHealthState extends State<BackupHealth> {
  late final AppLifecycleListener _lifecycle;
  BackupReport? _report;
  bool _failed = false;
  int _generation = 0;
  bool _guide = false;

  @override
  void initState() {
    super.initState();
    _lifecycle = AppLifecycleListener(onResume: _refresh);
    unawaited(_load());
  }

  @override
  void dispose() {
    _lifecycle.dispose();
    super.dispose();
  }

  void _refresh() => setState(() {
    _guide = false;
    _report = null;
    _failed = false;
    unawaited(_load());
  });

  Future<void> _load() async {
    final generation = ++_generation;
    bool current() => mounted && generation == _generation;
    final client = StubeClient(
      baseUrl: widget.session.server.origin,
      httpClient: widget.httpClient,
      auth: AccountSessionAuthHandler(
        widget.session,
        isCurrent: current,
        onAuthenticationFailure: widget.onAuthenticationFailure,
      ),
    );
    try {
      final me = await client.get<Object?>('/api/v1/me');
      if (!current() || me is! Map || me['instance_admin'] != true) return;
      final report = await CoreApi(client).getBackupStatus();
      if (current()) setState(() => _report = report);
    } on Object catch (error) {
      if (!current()) return;
      if (error is StubeProblem &&
          const {401, 403, 404}.contains(error.status)) {
        return;
      }
      setState(() => _failed = true);
    }
  }

  @override
  Widget build(BuildContext context) {
    if (_failed) {
      return TextButton(
        onPressed: _refresh,
        child: const Text('Retry server status'),
      );
    }
    final report = _report;
    if (report == null) return const SizedBox.shrink();
    final backup = report.backup;
    final last = backup?.lastSuccessAt?.toLocal();
    final locale = MaterialLocalizations.of(context);
    final tokens = Theme.of(context).extension<StubeTokens>()!;
    return Column(
      crossAxisAlignment: CrossAxisAlignment.start,
      children: [
        SizedBox(height: tokens.space4),
        Semantics(
          header: true,
          child: Text(
            'Backups',
            style: Theme.of(context).textTheme.titleMedium,
          ),
        ),
        SizedBox(height: tokens.space2),
        if (backup == null) ...[
          const Text('No backup recorded yet'),
          const Text(
            'Check that scheduled backups are enabled and separate storage is connected.',
          ),
        ] else ...[
          if (last == null)
            const Text('No successful backup recorded.')
          else
            Text(
              'Last good backup: ${locale.formatCompactDate(last)} ${locale.formatTimeOfDay(TimeOfDay.fromDateTime(last))}',
            ),
          if (backup.lastOutcome != BackupOutcome.ok ||
              report.alert == BackupAlert.stopped)
            SizedBox(height: tokens.space2),
          if (report.alert == BackupAlert.stopped)
            const Text(
              'Backups have stopped. Check the schedule and reconnect the original storage.',
            ),
          if (backup.lastOutcome == BackupOutcome.full)
            const Text(
              'The backup destination is full. Free space there or choose another destination.',
            ),
          if (backup.lastOutcome == BackupOutcome.failed)
            const Text(
              'The last attempt failed. Check the backup service log and reconnect the original storage before the next retry.',
            ),
        ],
        Wrap(
          children: [
            TextButton(onPressed: _refresh, child: const Text('Check again')),
            TextButton(
              onPressed: () => setState(() => _guide = !_guide),
              child: Text(_guide ? 'Hide recovery steps' : 'How to recover'),
            ),
          ],
        ),
        if (_guide)
          const Text(
            'A recorded success cannot confirm the copy still exists. Keep the old host offline. Have the operator run deep verification on a trusted copy on an empty replacement before restoring with the separately saved key. If either step fails, keep the replacement offline.\n\nLater changes will be lost. Reconnect external media separately. Review members, shares and sign-in methods. Revoke restored sessions and app passwords that should no longer work before reopening access.',
          ),
      ],
    );
  }
}
