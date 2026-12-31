import 'dart:async';
import 'dart:io';
import 'dart:math' as math;

import 'package:material_ui/material_ui.dart';
import 'package:stube_ui/stube_ui.dart';

import 'backup/automatic_backup.dart';
import 'backup/backup_enrollment.dart';
import 'backup/backup_ledger.dart';
import 'backup/backup_registration.dart';
import 'backup/backup_status_reader.dart';
import 'backup/overdue_backup.dart';
import 'backup/restore_attention.dart';
import 'photos_backup_status.dart';
import 'photos_backup_status_controller.dart';
import 'texts/photos_texts.dart';
import 'when_words.dart';

/// What the pill says about the backup.
enum BackupPillKind {
  /// No backup was set up on this phone.
  notSetUp,

  /// Nothing can be told, so nothing is claimed.
  unknown,

  /// The backup's record cannot be read.
  unreadable,

  /// A run goes.
  backingUp,

  /// The backup stands until the person does something.
  needsYou,

  /// Items failed.
  failed,

  /// The server was restored and is not checked yet.
  check,

  /// Automatic backup has not succeeded for a day.
  overdue,

  /// Items are not backed up yet.
  waiting,

  /// The phone was looked through and nothing on it is left to send.
  backedUp,
}

/// The backup in one line.
@immutable
final class BackupSummary {
  /// A summary; [count] is of items and [at] of the last finished run.
  const BackupSummary(this.kind, {this.count = 0, this.at});

  /// What is said.
  final BackupPillKind kind;

  /// The items the words count.
  final int count;

  /// When the last run finished.
  final DateTime? at;

  @override
  bool operator ==(Object other) =>
      other is BackupSummary &&
      other.kind == kind &&
      other.count == count &&
      other.at == at;

  @override
  int get hashCode => Object.hash(kind, count, at);
}

/// How many items the phone holds that [ledger] does not, or null when that cannot be told.
/// [record] differs once the ledger changed in a way that can change the answer.
typedef CountUnrecorded = Future<int?> Function(
  BackupLedger ledger,
  String deviceId, {
  required Object record,
});

/// The one thing to say of [status]. It says "backed up" only when nothing else is known to be
/// open: no run, no stop that waits for the person, no item failed or waiting, neither an
/// [overdue] automatic backup nor a restored server still to be checked, and no item on the
/// phone that no run has seen. [unrecorded] counts those; null when the phone was not looked
/// through.
BackupSummary summarizeBackup(
  PhotosBackupStatus status, {
  int? unrecorded,
  bool running = false,
  String? stopReason,
  bool automatic = false,
  bool overdue = false,
  bool restorePending = false,
}) {
  if (status.phase == PhotosBackupPhase.unreadable) {
    return const BackupSummary(BackupPillKind.unreadable);
  }
  if (running) {
    return BackupSummary(BackupPillKind.backingUp, count: status.waitingCount);
  }
  final hold =
      status.hold ??
      (stopReason == null ? null : PhotosBackupHold.fromCode(stopReason));
  if (hold != null && (automatic ? !hold.endsByItself : hold.needsPerson)) {
    return const BackupSummary(BackupPillKind.needsYou);
  }
  if (status.failedCount > 0) {
    return BackupSummary(BackupPillKind.failed, count: status.failedCount);
  }
  if (restorePending) return const BackupSummary(BackupPillKind.check);
  if (overdue) return const BackupSummary(BackupPillKind.overdue);
  // What the person left out is no work that waits.
  final waiting = status.waitingCount - status.leftOutCount + (unrecorded ?? 0);
  if (waiting > 0) {
    return BackupSummary(BackupPillKind.waiting, count: waiting);
  }
  final at = status.lastRun;
  return at == null ||
          unrecorded == null ||
          status.phase == PhotosBackupPhase.unknown
      ? const BackupSummary(BackupPillKind.unknown)
      : BackupSummary(BackupPillKind.backedUp, at: at);
}

/// Reads the account's backup from its files in [durable]. It registers nothing and creates
/// nothing. [countUnrecorded] looks through the phone, and only where the answer can change
/// what is said; without it nothing is ever called backed up.
Future<BackupSummary> readBackupSummary({
  required Directory durable,
  required AccountScope scope,
  required OpenBackupLedger openLedger,
  required DateTime now,
  required bool running,
  CountUnrecorded? countUnrecorded,
}) async {
  const unknown = BackupSummary(BackupPillKind.unknown);
  try {
    final overdue = await readOverdueBackup(
      durable: durable,
      scope: scope,
      openLedger: openLedger,
      now: now,
    );
    final restore = await readRestoreAttention(
      durable: durable,
      scope: scope,
      openLedger: openLedger,
    );
    final automatic =
        await AutomaticBackupSwitch(durable, scope).onSince() != null;
    final enrollment = await resolveBackupEnrollment(
      durable: durable,
      scope: scope,
      openLedger: openLedger,
    );
    if (enrollment is BackupNotEnrolled) {
      return const BackupSummary(BackupPillKind.notSetUp);
    }
    if (enrollment is! BackupEnrolled) return unknown;
    final controller = PhotosBackupStatusController(
      ledger: enrollment.ledger,
      deviceId: enrollment.deviceId,
      listLimit: 1,
      now: () => now,
      includeVideos: () => backupIncludesVideos(durable, scope),
    );
    try {
      await controller.refresh();
      final status = controller.status.value;
      if (status == null) return unknown;
      final outcome = await enrollment.ledger.lastOutcome(
        since: DateTime.fromMillisecondsSinceEpoch(0),
      );
      BackupSummary summarize(int? unrecorded) => summarizeBackup(
        status,
        unrecorded: unrecorded,
        running: running,
        stopReason: outcome.stopReason,
        automatic: automatic,
        // Only a wait for the phone itself is not worth saying.
        overdue: overdue != null && !overdue.waitsForPhone,
        restorePending: restore != null,
      );
      final known = summarize(null);
      // Everything else says more than any count would.
      if (countUnrecorded == null ||
          known.kind != BackupPillKind.unknown &&
              known.kind != BackupPillKind.waiting) {
        return known;
      }
      return summarize(
        await countUnrecorded(
          enrollment.ledger,
          enrollment.deviceId,
          record: _recordOf(status),
        ),
      );
    } finally {
      controller.dispose();
      await enrollment.ledger.close();
    }
  } on Object {
    return unknown;
  }
}

/// Reads how the backup stands and keeps it fresh: when it appears, when its page is in front
/// again, when the app comes back, and every few seconds while a run goes. The pill and Settings
/// both say what it reads.
class BackupWatch extends StatefulWidget {
  /// Creates the watch.
  const BackupWatch({
    required this.read,
    required this.builder,
    this.running,
    this.changes,
    super.key,
  });

  /// How the backup stands now.
  final Future<BackupSummary?> Function() read;

  /// Builds from the last reading, which is null before the first.
  final Widget Function(BuildContext context, BackupSummary? summary) builder;

  /// Whether a run goes, which is read more often.
  final bool Function()? running;

  /// Tells when a run started or ended, to read again at once.
  final Listenable? changes;

  @override
  State<BackupWatch> createState() => _BackupWatchState();
}

class _BackupWatchState extends State<BackupWatch> with WidgetsBindingObserver {
  static const _while = Duration(seconds: 5);
  static const _otherwise = Duration(seconds: 30);

  BackupSummary? _summary;
  Timer? _next;
  var _inFront = false;
  var _reading = false;
  var _again = false;

  @override
  void initState() {
    super.initState();
    WidgetsBinding.instance.addObserver(this);
    widget.changes?.addListener(_changed);
  }

  @override
  void didUpdateWidget(BackupWatch old) {
    super.didUpdateWidget(old);
    if (identical(old.changes, widget.changes)) return;
    old.changes?.removeListener(_changed);
    widget.changes?.addListener(_changed);
  }

  void _changed() {
    if (!_inFront) return;
    // A read that is under way may have looked before the change.
    _again = _reading;
    unawaited(_read());
  }

  @override
  void didChangeDependencies() {
    super.didChangeDependencies();
    final inFront = ModalRoute.isCurrentOf(context) ?? true;
    if (inFront && !_inFront) {
      _inFront = true;
      unawaited(_read());
    } else if (!inFront) {
      _inFront = false;
      _next?.cancel();
    }
  }

  @override
  void didChangeAppLifecycleState(AppLifecycleState state) {
    if (state != AppLifecycleState.resumed) {
      _next?.cancel();
    } else if (_inFront) {
      unawaited(_read());
    }
  }

  Future<void> _read() async {
    if (_reading) return;
    _reading = true;
    _next?.cancel();
    final summary = await widget.read();
    _reading = false;
    if (!mounted) return;
    setState(() => _summary = summary);
    if (_again) {
      _again = false;
      unawaited(_read());
      return;
    }
    if (_inFront) {
      _next = Timer(
        (widget.running?.call() ?? false) ? _while : _otherwise,
        _read,
      );
    }
  }

  @override
  void dispose() {
    widget.changes?.removeListener(_changed);
    _next?.cancel();
    WidgetsBinding.instance.removeObserver(this);
    super.dispose();
  }

  @override
  Widget build(BuildContext context) => widget.builder(context, _summary);
}

/// A line of its own for a [BackupPill], which says all its words there.
class BackupPillLine extends InheritedWidget {
  /// Creates the line.
  const BackupPillLine({required super.child, super.key});

  static bool _holds(BuildContext context) =>
      context.dependOnInheritedWidgetOfExactType<BackupPillLine>() != null;

  @override
  bool updateShouldNotify(BackupPillLine oldWidget) => false;
}

/// The small pill of the Library's header.
class BackupPill extends StatelessWidget {
  /// Creates the pill; a null answer of [read] shows nothing.
  const BackupPill({
    required this.read,
    required this.running,
    required this.onOpen,
    this.changes,
    this.now = DateTime.now,
    super.key,
  });

  /// How the backup stands now.
  final Future<BackupSummary?> Function() read;

  /// Whether a run goes, which is read more often.
  final bool Function() running;

  /// Tells when a run started or ended, to read again at once.
  final Listenable? changes;

  /// Opens the Backup screen.
  final VoidCallback onOpen;

  /// The clock "ago" is measured against.
  final DateTime Function() now;

  /// Whether a header has no room for the words, so its host gives the pill a
  /// [BackupPillLine] of its own.
  static bool takesALine(BuildContext context) =>
      stubeLargeText(context) && MediaQuery.sizeOf(context).width < 400;

  @override
  Widget build(BuildContext context) => BackupWatch(
    read: read,
    running: running,
    changes: changes,
    builder: _pill,
  );

  Widget _pill(BuildContext context, BackupSummary? summary) {
    if (summary == null) return const SizedBox.shrink();
    final theme = Theme.of(context);
    final tokens = theme.extension<StubeTokens>()!;
    final says = PhotosTexts.ofScreen(context);
    final label = backupSummaryWords(context, summary, now(), says);
    final (ink, soft, icon) = switch (summary.kind) {
      BackupPillKind.backedUp || BackupPillKind.backingUp => (
        Color(tokens.colors.success),
        Color(tokens.colors.successSoft),
        'cloud',
      ),
      BackupPillKind.needsYou ||
      BackupPillKind.failed ||
      BackupPillKind.check ||
      BackupPillKind.overdue ||
      BackupPillKind.unreadable => (
        Color(tokens.colors.warning),
        Color(tokens.colors.warningSoft),
        'warning',
      ),
      _ => (
        theme.colorScheme.onSurfaceVariant,
        theme.colorScheme.surfaceContainerLow,
        'cloud',
      ),
    };
    final style = theme.textTheme.bodySmall!.copyWith(color: ink);
    final line = BackupPillLine._holds(context);
    final words = line
        ? label
        : [label, ?_shortWords(summary, says)]
              .where((text) => _fits(context, says.library, text, style))
              .firstOrNull;
    // One height for words and icon alike, at any text size.
    final height = math.max(
      tokens.space8,
      MediaQuery.textScalerOf(context).scale(style.fontSize!) *
              (style.height ?? 1) +
          2 * tokens.space1,
    );
    final text = words == null
        ? null
        : ExcludeSemantics(child: Text(words, style: style));
    final pill = Semantics(
      button: true,
      label: label,
      child: Tooltip(
        message: words == null ? label : '',
        excludeFromSemantics: true,
        child: InkWell(
          onTap: onOpen,
          customBorder: const StadiumBorder(),
          child: ConstrainedBox(
            constraints: const BoxConstraints(
              minWidth: kMinInteractiveDimension,
              minHeight: kMinInteractiveDimension,
            ),
            child: Center(
              widthFactor: 1,
              child: DecoratedBox(
                decoration: ShapeDecoration(
                  color: soft,
                  shape: const StadiumBorder(),
                ),
                child: Container(
                  height: line ? null : height,
                  constraints: line ? BoxConstraints(minHeight: height) : null,
                  padding:
                      EdgeInsets.symmetric(horizontal: tokens.space3) +
                      (line
                          ? EdgeInsets.symmetric(vertical: tokens.space1)
                          : EdgeInsets.zero),
                  child: Row(
                    mainAxisSize: MainAxisSize.min,
                    children: <Widget>[
                      StubeIcon(icon, size: tokens.space5, color: ink),
                      if (text != null) ...<Widget>[
                        SizedBox(width: tokens.space2),
                        if (line) Flexible(child: text) else text,
                      ],
                    ],
                  ),
                ),
              ),
            ),
          ),
        ),
      ),
    );
    return line
        ? Padding(
            padding: EdgeInsets.symmetric(horizontal: tokens.space5),
            child: Align(
              alignment: AlignmentDirectional.centerStart,
              child: pill,
            ),
          )
        : pill;
  }

  /// What is said where the full words do not fit, or null for only the icon. An old backup
  /// says its age, so that it never looks fresh.
  String? _shortWords(BackupSummary summary, PhotosTexts says) =>
      switch (summary.kind) {
        BackupPillKind.needsYou => says.needsYouShort,
        BackupPillKind.unreadable => says.problemShort,
        BackupPillKind.backedUp => switch (now().difference(summary.at!)) {
          < const Duration(days: 1) => says.backedUpShort,
          final age => says.backedUpDaysAgo(age.inDays),
        },
        _ => null,
      };

  /// Whether the words fit beside the large [title], the account and Go to month.
  bool _fits(
    BuildContext context,
    String title,
    String label,
    TextStyle style,
  ) {
    final theme = Theme.of(context);
    final tokens = theme.extension<StubeTokens>()!;
    double widthOf(String text, TextStyle? style) {
      final painter = TextPainter(
        text: TextSpan(text: text, style: style),
        textDirection: Directionality.of(context),
        textScaler: MediaQuery.textScalerOf(context),
      )..layout();
      final width = painter.width;
      painter.dispose();
      return width;
    }

    final others =
        widthOf(title, theme.textTheme.displaySmall) +
        2 * kMinInteractiveDimension +
        tokens.space2 +
        2 * tokens.space4;
    final pill =
        widthOf(label, style) +
        tokens.space5 +
        tokens.space2 +
        2 * tokens.space3;
    return others + pill <= MediaQuery.sizeOf(context).width;
  }
}

// Differs once the record changed in a way that can change what no run has seen.
Object _recordOf(PhotosBackupStatus status) => (
  status.savedCount,
  status.waitingCount,
  status.failedCount,
  status.lastRun,
);

/// How the backup stands in words, as the pill and Settings say it, in [says].
String backupSummaryWords(
  BuildContext context,
  BackupSummary summary,
  DateTime now,
  PhotosTexts says,
) => switch (summary.kind) {
  BackupPillKind.notSetUp => says.setUpBackup,
  BackupPillKind.unknown => says.backup,
  BackupPillKind.unreadable => says.backupProblem,
  BackupPillKind.backingUp => says.backingUp(summary.count),
  BackupPillKind.needsYou => says.backupNeedsYou,
  BackupPillKind.failed => says.backupFailed(summary.count),
  BackupPillKind.check => says.checkBackup,
  BackupPillKind.overdue => says.backupOverdue,
  BackupPillKind.waiting => says.toBackUp(summary.count),
  BackupPillKind.backedUp => says.backedUp(
    whenWords(context, summary.at!, now, says),
  ),
};

/// Whether a backup is set up, and how many items it has not backed up yet: null when that
/// cannot be told.
typedef WaitingToBackUp = ({bool setUp, int? items, bool atLeast});

/// How many items are not backed up yet, for the sign-out question: waiting and failed ones,
/// and those on the phone that no run has seen ([countUnrecorded]). The items are null when the
/// phone cannot be looked through, and the whole when not even the set-up can be told; it never
/// guesses zero.
Future<WaitingToBackUp?> readWaitingToBackUp({
  required Directory durable,
  required AccountScope scope,
  required OpenBackupLedger openLedger,
  required DateTime now,
  required CountUnrecorded countUnrecorded,
}) async {
  try {
    final enrollment = await resolveBackupEnrollment(
      durable: durable,
      scope: scope,
      openLedger: openLedger,
    );
    if (enrollment is BackupNotEnrolled) {
      return (setUp: false, items: 0, atLeast: false);
    }
    if (enrollment is! BackupEnrolled) return null;
    final controller = PhotosBackupStatusController(
      ledger: enrollment.ledger,
      deviceId: enrollment.deviceId,
      listLimit: 1,
      now: () => now,
      includeVideos: () => backupIncludesVideos(durable, scope),
    );
    try {
      await controller.refresh();
      final before = controller.status.value;
      if (before == null || before.phase == PhotosBackupPhase.unreadable) {
        return (setUp: true, items: null, atLeast: false);
      }
      final unrecorded = await countUnrecorded(
        enrollment.ledger,
        enrollment.deviceId,
        record: _recordOf(before),
      );
      // Counting also drops what waits and was deleted from the phone.
      await controller.refresh();
      final status = controller.status.value;
      if (status == null || status.phase == PhotosBackupPhase.unreadable) {
        return (setUp: true, items: null, atLeast: false);
      }
      final recorded = status.waitingCount + status.failedCount;
      if (unrecorded != null) {
        return (setUp: true, items: recorded + unrecorded, atLeast: false);
      }
      // The phone could not be looked through: only what the record knows is certain.
      return recorded == 0
          ? (setUp: true, items: null, atLeast: false)
          : (setUp: true, items: recorded, atLeast: true);
    } finally {
      controller.dispose();
      await enrollment.ledger.close();
    }
  } on Object {
    return null;
  }
}
