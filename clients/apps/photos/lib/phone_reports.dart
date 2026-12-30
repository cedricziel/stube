import 'package:material_ui/material_ui.dart';
import 'package:stube_core/stube_core.dart';
import 'package:stube_ui/stube_ui.dart';

import 'backup/overdue_backup.dart';
import 'device_word.dart';
import 'texts/photos_texts.dart';
import 'when_words.dart';

/// The signed-in household's latest phone reports, read afresh on each visit.
class PhoneReports extends StatefulWidget {
  /// Opens a report list for one signed-in account.
  const PhoneReports({
    required this.read,
    required this.now,
    required this.localId,
    super.key,
  });

  /// Reads the current account's reports without accessing the local library.
  final Future<List<PhotosPhoneBackup>> Function() read;

  /// Clock used to check the age of a completed scan.
  final DateTime Function() now;

  /// The local enrollment, if this phone has one.
  final String? localId;

  @override
  State<PhoneReports> createState() => _PhoneReportsState();
}

class _PhoneReportsState extends State<PhoneReports> {
  Future<List<PhotosPhoneBackup>>? _reports;

  void _refresh() => setState(() {
    _reports = null;
  });

  @override
  Widget build(BuildContext context) => FutureBuilder(
    future: _reports ??= widget.read(),
    builder: (context, result) {
      final texts = PhotosTexts.ofScreen(context);
      final says = texts.backupWords.reports;
      if (result.connectionState != ConnectionState.done) {
        return StubeLoading(label: says.checking);
      }
      if (result.hasError) {
        final error = result.error;
        return StubeProblemView(
          problem: error is StubeProblem
              ? error
              : const StubeProblem(
                  type: 'urn:stube:problem:unavailable',
                  title: 'Could not check phone backups',
                  status: 503,
                ),
          unanswered: says.notChecked,
          onRetry: _refresh,
        );
      }
      final reports = result.requireData;
      if (reports.isEmpty) {
        return StubeEmptyState(
          title: says.none,
          description: says.noneMeaning(deviceWord()),
          icon: 'photos',
          action: TextButton(onPressed: _refresh, child: Text(says.refresh)),
        );
      }
      final tokens = Theme.of(context).extension<StubeTokens>()!;
      final now = widget.now();
      return ListView(
        padding: EdgeInsets.all(tokens.space4),
        children: [
          Align(
            alignment: AlignmentDirectional.centerEnd,
            child: TextButton(onPressed: _refresh, child: Text(says.refresh)),
          ),
          for (final report in reports) ...[
            Text(
              '${report.deviceId == widget.localId ? says.thisDevice(deviceWord()) : says.otherDevice} ${report.deviceId.substring((report.deviceId.length - 6).clamp(0, report.deviceId.length))} · ${whenWords(context, DateTime.fromMillisecondsSinceEpoch(report.observedMs), now, texts)}',
              style: Theme.of(context).textTheme.titleMedium,
            ),
            if (!report.completed) Text(says.stoppedEarly),
            Text(_scan(context, texts, report, now)),
            Text(
              says.counts(
                done: report.done,
                failed: report.failed,
                queued: report.queued,
                skipped: report.skipped,
                unreadShared: report.unreadShared,
              ),
            ),
            SizedBox(height: tokens.space4),
          ],
          Text(says.scope),
        ],
      );
    },
  );

  String _scan(
    BuildContext context,
    PhotosTexts texts,
    PhotosPhoneBackup report,
    DateTime now,
  ) {
    final says = texts.backupWords.reports;
    final ms = report.lastCompletedMs;
    if (ms == null) return says.neverFinished;
    final last = DateTime.fromMillisecondsSinceEpoch(ms);
    final when = whenWords(context, last, now, texts);
    return says.lastChecked(
      when,
      overdue: now.difference(last) >= overdueBackupAfter,
    );
  }
}
