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

  /// The last report read, which a refused sign-in brings back.
  BackupReport? _held;
  bool _stale = false;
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
    _stale = false;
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
      if (current()) setState(() => _report = _held = report);
    } on Object catch (error) {
      if (!current()) return;
      if (error is StubeProblem &&
          error.status == 401 &&
          !widget.session.tokens.serverConfirmedRevocation) {
        // The sign-in has not ended, so what was read stays, as possibly out of date.
        setState(() {
          _report = _held;
          _stale = _held != null;
        });
        return;
      }
      _held = null;
      if (error is StubeProblem && const {403, 404}.contains(error.status)) {
        return;
      }
      setState(() => _failed = true);
    }
  }

  String _when(MaterialLocalizations locale, DateTime at) {
    final local = at.toLocal();
    return '${locale.formatCompactDate(local)} ${locale.formatTimeOfDay(TimeOfDay.fromDateTime(local))}';
  }

  String _updateLine(HubTexts says, LastUpdate update, String when) =>
      switch (update.outcome) {
        UpdateOutcome.copied => says.lastUpdateCopied(when),
        UpdateOutcome.noDestination => says.lastUpdateNoDestination(when),
        UpdateOutcome.noStep => says.lastUpdateNoStep(when),
        UpdateOutcome.withoutCopy => says.lastUpdateWithoutCopy(
          when,
          update.reason,
        ),
      };

  @override
  Widget build(BuildContext context) {
    final says = HubTexts.of(context);
    if (_failed) {
      return StubeValueTile(
        icon: 'archive',
        title: says.backupStatusFailed,
        value: says.backupStatusAgain,
        onTap: _refresh,
      );
    }
    final report = _report;
    if (report == null) return const SizedBox.shrink();
    final backup = report.backup;
    final update = report.lastUpdate;
    final locale = MaterialLocalizations.of(context);
    final theme = Theme.of(context);
    final tokens = theme.extension<StubeTokens>()!;
    final quiet = theme.textTheme.bodySmall?.copyWith(
      color: theme.colorScheme.onSurfaceVariant,
    );
    // The words of the row above start here.
    final start = tokens.space4 + tokens.iconMd + tokens.space4;
    return Column(
      crossAxisAlignment: CrossAxisAlignment.start,
      children: [
        if (_stale)
          Padding(
            padding: EdgeInsets.symmetric(horizontal: tokens.space4),
            child: StubeStaleNotice(onRetry: _refresh),
          ),
        StubeValueTile(
          heading: true,
          icon: 'archive',
          title: says.backups,
          value: [
            if (backup == null) ...[
              says.noBackup,
              says.noBackupAdvice,
            ] else ...[
              if (backup.lastSuccessAt case final at?)
                says.lastGoodBackup(_when(locale, at))
              else
                says.noGoodBackup,
              if (report.alert == BackupAlert.stopped) says.backupsStopped,
              if (backup.lastOutcome == BackupOutcome.full) says.backupFull,
              if (backup.lastOutcome == BackupOutcome.failed) says.backupFailed,
            ],
          ].join('\n'),
        ),
        Padding(
          padding: EdgeInsetsDirectional.only(start: start, end: tokens.space4),
          child: Column(
            crossAxisAlignment: CrossAxisAlignment.start,
            children: [
              if (update != null)
                Text(
                  _updateLine(says, update, _when(locale, update.at)),
                  style: update.outcome == UpdateOutcome.withoutCopy
                      ? quiet?.copyWith(color: theme.colorScheme.error)
                      : quiet,
                ),
              Wrap(
                children: [
                  TextButton(onPressed: _refresh, child: Text(says.checkAgain)),
                  TextButton(
                    onPressed: () => setState(() => _guide = !_guide),
                    child: Text(_guide ? says.hideRecovery : says.howToRecover),
                  ),
                ],
              ),
              if (_guide) Text(says.recoverySteps, style: quiet),
            ],
          ),
        ),
      ],
    );
  }
}
