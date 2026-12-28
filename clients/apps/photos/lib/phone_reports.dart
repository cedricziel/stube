import 'package:material_ui/material_ui.dart';
import 'package:stube_core/stube_core.dart';
import 'package:stube_ui/stube_ui.dart';

import 'backup/overdue_backup.dart';
import 'device_word.dart';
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
      if (result.connectionState != ConnectionState.done) {
        return const StubeLoading(label: 'Checking phone backups');
      }
      if (result.hasError) {
        final error = result.error;
        return StubeProblemView(
          problem: error is StubeProblem
              ? error
              : const StubeProblem(
                  type: 'urn:stube:problem:internal',
                  title: 'Could not check phone backups',
                  status: 500,
                ),
          onRetry: _refresh,
        );
      }
      final reports = result.requireData;
      if (reports.isEmpty) {
        return StubeEmptyState(
          title: 'No phone reports yet',
          description:
              'Open Backup in Stube Photos on your ${deviceWord()} and choose Back '
              'up now.',
          icon: 'photos',
          action: TextButton(onPressed: _refresh, child: const Text('Refresh')),
        );
      }
      final tokens = Theme.of(context).extension<StubeTokens>()!;
      final now = widget.now();
      return ListView(
        padding: EdgeInsets.all(tokens.space4),
        children: [
          Align(
            alignment: AlignmentDirectional.centerEnd,
            child: TextButton(
              onPressed: _refresh,
              child: const Text('Refresh'),
            ),
          ),
          for (final report in reports) ...[
            Text(
              '${report.deviceId == widget.localId ? "This ${deviceWord()}" : "Phone or tablet"} ${report.deviceId.substring((report.deviceId.length - 6).clamp(0, report.deviceId.length))} · ${whenWords(context, DateTime.fromMillisecondsSinceEpoch(report.observedMs), now)}',
              style: Theme.of(context).textTheme.titleMedium,
            ),
            if (!report.completed) const Text('The last check stopped early.'),
            Text(_scan(context, report, now)),
            Text(
              '${report.done} backed up · ${report.failed} failed · ${report.queued} waiting · ${report.skipped} skipped · ${report.unreadShared} unread in shared albums',
            ),
            SizedBox(height: tokens.space4),
          ],
          const Text(
            'Counts only what backup includes and may read. To review missed '
            'items or retry, open Backup on that phone or tablet.',
          ),
        ],
      );
    },
  );

  String _scan(BuildContext context, PhotosPhoneBackup report, DateTime now) {
    final ms = report.lastCompletedMs;
    if (ms == null) return 'Not checked all the way through yet.';
    final last = DateTime.fromMillisecondsSinceEpoch(ms);
    final when = whenWords(context, last, now);
    if (now.difference(last) >= overdueBackupAfter) {
      return 'Not fully checked in 24 hours. Last checked $when.';
    }
    return 'Last checked $when.';
  }
}
