import 'dart:async';

import 'package:http/http.dart' as http;
import 'package:material_ui/material_ui.dart';
import 'package:stube_core/stube_core.dart';
import 'package:stube_ui/stube_ui.dart';

import 'texts/hub_texts.dart';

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
    try {
      final report = await readBackupHealth(
        session: widget.session,
        httpClient: widget.httpClient,
        isCurrent: current,
        onAuthenticationFailure: widget.onAuthenticationFailure,
      );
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
    final says = HubTexts.of(context);
    if (_failed) {
      return TextButton(
        onPressed: _refresh,
        child: Text(says.backupStatusAgain),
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
            says.backups,
            style: Theme.of(context).textTheme.titleMedium,
          ),
        ),
        SizedBox(height: tokens.space2),
        if (backup == null) ...[
          Text(says.noBackup),
          Text(says.noBackupAdvice),
        ] else ...[
          if (last == null)
            Text(says.noGoodBackup)
          else
            Text(
              says.lastGoodBackup(
                '${locale.formatCompactDate(last)} ${locale.formatTimeOfDay(TimeOfDay.fromDateTime(last))}',
              ),
            ),
          if (backup.lastOutcome != BackupOutcome.ok ||
              report.alert == BackupAlert.stopped)
            SizedBox(height: tokens.space2),
          if (report.alert == BackupAlert.stopped) Text(says.backupsStopped),
          if (backup.lastOutcome == BackupOutcome.full) Text(says.backupFull),
          if (backup.lastOutcome == BackupOutcome.failed)
            Text(says.backupFailed),
        ],
        Wrap(
          children: [
            TextButton(onPressed: _refresh, child: Text(says.checkAgain)),
            TextButton(
              onPressed: () => setState(() => _guide = !_guide),
              child: Text(_guide ? says.hideRecovery : says.howToRecover),
            ),
          ],
        ),
        if (_guide) Text(says.recoverySteps),
      ],
    );
  }
}
