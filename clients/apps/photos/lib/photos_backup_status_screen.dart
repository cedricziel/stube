import 'dart:math' show max, min;

import 'package:flutter/foundation.dart'
    show ValueListenable, defaultTargetPlatform;
import 'package:material_ui/material_ui.dart';
import 'package:stube_ui/stube_ui.dart';

import 'backup/backup_start.dart';
import 'backup/restore_check.dart';
import 'byte_size.dart';
import 'photos_backup_status.dart';
import 'when_words.dart';

/// How many waiting items the "Not backed up" list shows before it says how many more there are
/// (the caller decides how many it passes; this is the most the screen lays out).
const photosBackupListLimit = 50;

/// The Photos app's backup screen (mobile-apps 18.1): what the backup is doing, and only what
/// the person can act on.
///
/// It reads [status] and calls [onRetryFailed]; it owns no ledger, run, schedule or route, so
/// the caller decides where it appears and what "Retry failed" does. A null status is the first
/// read still under way. When everything is backed up it says so in one quiet line: no banner,
/// no button, no list.
class PhotosBackupStatusScreen extends StatelessWidget {
  /// Creates the screen. [now] is the clock the "last backup" words are measured against.
  const PhotosBackupStatusScreen({
    required this.status,
    required this.onRetryFailed,
    this.onReload,
    this.actions,
    this.bottom,
    this.start = const BackupStartsAllTime(),
    this.selection,
    this.notRecorded = 0,
    this.counting = false,
    this.automatic = false,
    this.now = DateTime.now,
    this.restore,
    this.destination,
    this.rules,
    this.range = const PhotosBackupRange(),
    super.key,
  });

  /// Where the backup saves to and when it runs, below the lists; none by default.
  final Widget? rules;

  /// What the backup takes of the library; null when that cannot be told, which claims
  /// nothing.
  final PhotosBackupRange? range;

  /// The state to show; null while it is first read.
  final ValueListenable<PhotosBackupStatus?> status;

  /// The person asked to try the failed items again.
  final VoidCallback onRetryFailed;

  /// The person asked to read the backup state again; offered only when it could not be read.
  final VoidCallback? onReload;

  /// Account-wide actions available from Backup.
  final List<Widget>? actions;

  /// What the caller keeps under the list, such as the "Back up now" bar; none by default.
  final Widget? bottom;

  /// The current time.
  final DateTime Function() now;

  /// Where the backup starts.
  final BackupStart start;

  /// The selection the app is limited to; null when it may read the whole library.
  final PhotosBackupSelection? selection;

  /// Items on the phone the backup record does not hold as they are now; null while they are
  /// not counted or cannot be.
  final int? notRecorded;

  /// Whether they are being counted now.
  final bool counting;

  /// Whether the phone also backs up by itself.
  final bool automatic;

  /// What the check after a restore of the server says; null while there is nothing to say.
  final RestoreNotice? restore;

  /// Where a run sends to and over what, shown while it goes; null when nothing is known.
  final String? destination;

  @override
  Widget build(BuildContext context) => Scaffold(
    appBar: AppBar(title: const Text('Backup'), actions: actions),
    bottomNavigationBar: bottom,
    body: SafeArea(
      child: ValueListenableBuilder<PhotosBackupStatus?>(
        valueListenable: status,
        builder: (context, value, _) => value == null
            ? const StubeLoading(label: 'Reading the backup state')
            : _Body(
                status: value,
                onRetryFailed: onRetryFailed,
                onReload: onReload,
                now: now,
                start: start,
                selection: selection,
                notRecorded: notRecorded,
                counting: counting,
                restore: restore,
                rules: rules,
                destination: destination,
                range: range,
                // What only the person can end, the next automatic backup does not either.
                automatic: automatic && (value.hold?.endsByItself ?? true),
              ),
      ),
    ),
  );
}

class _Body extends StatelessWidget {
  const _Body({
    required this.status,
    required this.onRetryFailed,
    required this.onReload,
    required this.now,
    required this.start,
    required this.selection,
    required this.notRecorded,
    required this.counting,
    required this.automatic,
    required this.restore,
    required this.destination,
    required this.range,
    required this.rules,
  });

  final Widget? rules;

  final RestoreNotice? restore;
  final String? destination;
  final PhotosBackupRange? range;

  final PhotosBackupStatus status;
  final VoidCallback onRetryFailed;
  final VoidCallback? onReload;
  final DateTime Function() now;

  final BackupStart start;

  /// The selection the app is limited to; null when it may read the whole library.
  final PhotosBackupSelection? selection;

  /// Items on the phone the backup record does not hold as they are now; null while they are
  /// not counted or cannot be.
  final int? notRecorded;

  /// Whether they are being counted now.
  final bool counting;

  /// Whether the next automatic backup goes on without the person.
  final bool automatic;

  @override
  Widget build(BuildContext context) {
    final tokens = Theme.of(context).extension<StubeTokens>()!;
    final style = Theme.of(context).textTheme;
    final scheme = Theme.of(context).colorScheme;
    final shown = status.waiting.length > photosBackupListLimit
        ? status.waiting.sublist(0, photosBackupListLimit)
        : status.waiting;
    final more = status.waitingCount - shown.length;
    final failedShown = status.failed.length > photosBackupListLimit
        ? status.failed.sublist(0, photosBackupListLimit)
        : status.failed;
    final failedMore = status.failedCount - failedShown.length;
    return Center(
      child: ConstrainedBox(
        constraints: BoxConstraints(maxWidth: tokens.breakpointCompact),
        child: CustomScrollView(
          slivers: <Widget>[
            SliverPadding(
              padding: EdgeInsets.all(tokens.space4),
              sliver: SliverList.list(
                children: <Widget>[
                  if (restore case final restore?)
                    _Restored(restore: restore, limited: selection != null),
                  _StatusCard(
                    child: _Headline(
                      status: status,
                      destination: destination,
                      range: range,
                      now: now,
                      start: start,
                      selection: selection,
                      notRecorded: notRecorded,
                      counting: counting,
                      automatic: automatic,
                      // Nothing is called backed up until the restored server was checked.
                      unchecked: restore?.status.pending ?? false,
                    ),
                  ),
                  if (status.phase == PhotosBackupPhase.unreadable &&
                      onReload != null)
                    Align(
                      alignment: AlignmentDirectional.centerStart,
                      child: TextButton(
                        key: const ValueKey('photos-backup-reload'),
                        onPressed: onReload,
                        child: const Text('Try again'),
                      ),
                    ),
                  if (status.serverProcessing > 0) ...<Widget>[
                    SizedBox(height: tokens.space3),
                    StubeMessageBlock.info(
                      message:
                          'Processing on the server: '
                          '${_items(status.serverProcessing)}',
                    ),
                  ],
                ],
              ),
            ),
            if (status.failedCount > 0) ...<Widget>[
              SliverPadding(
                padding: EdgeInsets.symmetric(horizontal: tokens.space4),
                sliver: SliverToBoxAdapter(
                  child: _SectionHeader(
                    title: 'Failed (${status.failedCount})',
                    action: TextButton(
                      key: const ValueKey('photos-backup-retry-failed'),
                      onPressed: status.retryingFailed ? null : onRetryFailed,
                      child: Text(
                        status.retryingFailed ? 'Retrying…' : 'Retry failed',
                      ),
                    ),
                  ),
                ),
              ),
              if (status.retryError)
                SliverPadding(
                  padding: EdgeInsets.symmetric(horizontal: tokens.space4),
                  sliver: const SliverToBoxAdapter(
                    child: StubeMessageBlock.error(
                      message:
                          'The failed items could not be queued again. '
                          'Try again.',
                    ),
                  ),
                ),
              SliverList.builder(
                itemCount: failedShown.length,
                itemBuilder: (context, i) {
                  final item = failedShown[i];
                  return ListTile(
                    key: ValueKey('photos-backup-failed-${item.id}'),
                    title: Text(item.name),
                    subtitle: Text(
                      item.reason,
                      style: style.bodyMedium?.copyWith(color: scheme.error),
                    ),
                  );
                },
              ),
            ],
            if (failedMore > 0)
              SliverPadding(
                padding: EdgeInsets.symmetric(horizontal: tokens.space4),
                sliver: SliverToBoxAdapter(
                  child: Text(
                    'and ${_items(failedMore)} more',
                    key: const ValueKey('photos-backup-failed-more'),
                    style: style.bodyMedium?.copyWith(
                      color: scheme.onSurfaceVariant,
                    ),
                  ),
                ),
              ),
            if (status.waitingCount > 0) ...<Widget>[
              SliverPadding(
                padding: EdgeInsets.symmetric(horizontal: tokens.space4),
                sliver: SliverToBoxAdapter(
                  child: _SectionHeader(
                    title: 'Not backed up (${status.waitingCount})',
                  ),
                ),
              ),
              SliverList.builder(
                itemCount: shown.length,
                itemBuilder: (context, i) {
                  final item = shown[i];
                  return ListTile(
                    key: ValueKey('photos-backup-waiting-${item.id}'),
                    title: Text(item.name),
                    subtitle: Text(
                      item.retryAt == null
                          ? item.hold.itemLabelOn(
                              defaultTargetPlatform,
                              automatic: automatic,
                            )
                          : '${item.hold.itemLabelOn(defaultTargetPlatform, automatic: automatic)}'
                                ' · next try '
                                '${_at(context, item.retryAt!, now())}',
                    ),
                  );
                },
              ),
              if (more > 0)
                SliverPadding(
                  padding: EdgeInsets.all(tokens.space4),
                  sliver: SliverToBoxAdapter(
                    child: Text(
                      'and ${_items(more)} more',
                      key: const ValueKey('photos-backup-waiting-more'),
                      style: style.bodyMedium?.copyWith(
                        color: scheme.onSurfaceVariant,
                      ),
                    ),
                  ),
                ),
            ],
            if (rules case final rules?) SliverToBoxAdapter(child: rules),
            SliverPadding(padding: EdgeInsets.only(bottom: tokens.space6)),
          ],
        ),
      ),
    );
  }
}

class _Headline extends StatelessWidget {
  const _Headline({
    required this.status,
    required this.now,
    required this.start,
    required this.selection,
    required this.notRecorded,
    required this.counting,
    required this.automatic,
    required this.unchecked,
    required this.destination,
    required this.range,
  });

  final bool unchecked;
  final String? destination;
  final PhotosBackupRange? range;

  final PhotosBackupStatus status;
  final DateTime Function() now;
  final BackupStart start;

  /// The selection the app is limited to; null when it may read the whole library.
  final PhotosBackupSelection? selection;

  /// Items on the phone the backup record does not hold as they are now; null while they are
  /// not counted or cannot be.
  final int? notRecorded;

  /// Whether they are being counted now.
  final bool counting;

  /// Whether the next automatic backup goes on without the person.
  final bool automatic;

  /// The headline of a backup at rest that is not simply "All backed up".
  String _idleWords() {
    if (!status.isAllConfirmed) return _idleHeadline(status);
    const nothing = 'Nothing waiting to back up';
    // What the last backup took is not known to be what is chosen now, so nothing is said of
    // it until the count is in.
    if (counting) return _checking;
    if (selection != null && !selection!.known) return nothing;
    final unrecorded = notRecorded;
    if (unrecorded == null) return nothing;
    if (unrecorded > 0) {
      return _notRecorded(unrecorded, automatic: automatic);
    }
    final range = this.range;
    if (range == null) return nothing;
    final what = switch (range) {
      PhotosBackupRange(selectedAlbums: true, videosLeftOut: true) =>
        'Photos in your selected albums',
      PhotosBackupRange(selectedAlbums: true) => 'Your selected albums',
      PhotosBackupRange(videosLeftOut: true) => 'All photos',
      _ => null,
    };
    if (selection != null && start is! BackupStartUnknown) {
      return _selectionHeadline(selection!, start);
    }
    return switch (start) {
      BackupStartsAllTime() => switch (range) {
        PhotosBackupRange(selectedAlbums: true) => '$what are backed up',
        _ => '$what backed up',
      },
      BackupStartsOn(:final day) => 'Up to date from ${photosBackupDay(day)}',
      BackupStartUnknown() => nothing,
    };
  }

  @override
  Widget build(BuildContext context) {
    final tokens = Theme.of(context).extension<StubeTokens>()!;
    final style = Theme.of(context).textTheme;
    final scheme = Theme.of(context).colorScheme;
    final hold = status.hold;
    final lastRun = status.lastRun;
    final retryNotBefore = status.retryNotBefore;
    // The check mark: everything on the phone, confirmed, and counted.
    final allBackedUp =
        status.phase == PhotosBackupPhase.idle &&
        status.isAllConfirmed &&
        !counting &&
        notRecorded == 0 &&
        selection == null &&
        start is BackupStartsAllTime &&
        range != null &&
        !range!.selectedAlbums &&
        !range!.videosLeftOut;
    final claimsNothing =
        unchecked &&
        status.phase == PhotosBackupPhase.idle &&
        status.isAllConfirmed &&
        (notRecorded ?? 0) == 0;
    final Widget lead = switch (status.phase) {
      PhotosBackupPhase.unknown => Text(
        "Backup has not finished looking at this phone's photos yet",
        style: style.titleMedium,
      ),
      PhotosBackupPhase.unreadable => const StubeMessageBlock.error(
        message: 'The backup state could not be read.',
      ),
      PhotosBackupPhase.idle => Text(
        allBackedUp ? _allBackedUp : _idleWords(),
        style: style.titleMedium,
      ),
      PhotosBackupPhase.backingUp => Column(
        crossAxisAlignment: CrossAxisAlignment.stretch,
        children: <Widget>[
          Center(
            child: Semantics(
              container: true,
              child: _Ring(progress: status.progress!),
            ),
          ),
          SizedBox(height: tokens.space3),
          Text(_backingUp(status.progress!), style: style.titleMedium),
          if (destination case final destination?) ...<Widget>[
            SizedBox(height: tokens.space1),
            Text(
              destination,
              style: style.bodyMedium?.copyWith(color: scheme.onSurfaceVariant),
            ),
          ],
          if (_bytes(status.progress!) case final bytes?) ...<Widget>[
            SizedBox(height: tokens.space1),
            Text(
              bytes,
              style: style.bodySmall?.copyWith(color: scheme.onSurfaceVariant),
            ),
          ],
        ],
      ),
      PhotosBackupPhase.waiting || PhotosBackupPhase.paused =>
        hold!.needsPerson
            ? StubeMessageBlock.error(
                message: hold.messageOn(
                  defaultTargetPlatform,
                  automatic: automatic,
                ),
              )
            : Text(
                status.holdEnded
                    ? '${hold.messageOn(defaultTargetPlatform)}. '
                          '${automatic ? _carriesOn : 'Press “Back up now” to carry on.'}'
                    : hold.messageOn(defaultTargetPlatform),
                style: style.titleMedium,
              ),
    };
    final failed = status.lastRunError;
    final held =
        status.phase == PhotosBackupPhase.waiting ||
        status.phase == PhotosBackupPhase.paused;
    return Semantics(
      container: true,
      liveRegion: status.phase != PhotosBackupPhase.backingUp,
      // A running backup is centred under its ring.
      child: DefaultTextStyle.merge(
        textAlign: status.phase == PhotosBackupPhase.backingUp
            ? TextAlign.center
            : TextAlign.start,
        child: Column(
          crossAxisAlignment: status.phase == PhotosBackupPhase.backingUp
              ? CrossAxisAlignment.stretch
              : CrossAxisAlignment.start,
          children: <Widget>[
            if (!claimsNothing && allBackedUp)
              Row(
                children: <Widget>[
                  ExcludeSemantics(
                    child: Icon(
                      Icons.check_circle_outline,
                      color: scheme.primary,
                      size: tokens.space8,
                    ),
                  ),
                  SizedBox(width: tokens.space3),
                  Expanded(child: lead),
                ],
              )
            else if (!claimsNothing)
              lead,
            if (automatic &&
                status.phase == PhotosBackupPhase.idle &&
                (notRecorded ?? 0) == 0 &&
                status.waiting.any(
                  (item) => item.hold.endsByItself,
                )) ...<Widget>[
              SizedBox(height: tokens.space1),
              Text(_carriesOn, style: style.bodyMedium),
            ],
            // Below a headline about something else, else it is the headline above.
            if ((notRecorded ?? 0) > 0 &&
                status.phase != PhotosBackupPhase.backingUp &&
                !(status.phase == PhotosBackupPhase.idle &&
                    status.isClean &&
                    (selection?.known ?? true))) ...<Widget>[
              SizedBox(height: tokens.space1),
              Text(
                _notRecorded(notRecorded!, automatic: automatic),
                style: style.bodyMedium,
              ),
            ],
            if (status.unreadSharedCount > 0 &&
                status.phase != PhotosBackupPhase.backingUp) ...<Widget>[
              SizedBox(height: tokens.space1),
              Text(
                '${_items(status.unreadSharedCount)} couldn’t be read from '
                'iCloud. Stube tries again later.',
                style: style.bodyMedium,
              ),
            ],
            // Below a headline about something else, else it is the headline above.
            if (counting &&
                status.phase == PhotosBackupPhase.idle &&
                !status.isAllConfirmed) ...<Widget>[
              SizedBox(height: tokens.space1),
              Text(_checking, style: style.bodyMedium),
            ],
            if (selection?.known ?? false) ...<Widget>[
              SizedBox(height: tokens.space1),
              Text(
                'Your other photos are not backed up.',
                style: style.bodyMedium,
              ),
            ],
            if (status.phase == PhotosBackupPhase.idle &&
                status.isAllConfirmed) ...<Widget>[
              if (range?.selectedAlbums ?? false) ...<Widget>[
                SizedBox(height: tokens.space1),
                Text('Other photos aren’t included.', style: style.bodyMedium),
              ],
              if (range?.videosLeftOut ?? false) ...<Widget>[
                SizedBox(height: tokens.space1),
                Text('Videos are not backed up.', style: style.bodyMedium),
              ],
            ],
            if (start is BackupStartsOn &&
                status.phase == PhotosBackupPhase.idle &&
                status.isClean) ...<Widget>[
              SizedBox(height: tokens.space1),
              Text(
                'Older photos and videos on this phone are not backed up.',
                style: style.bodyMedium?.copyWith(
                  color: scheme.onSurfaceVariant,
                ),
              ),
            ],
            if (failed) ...<Widget>[
              SizedBox(height: tokens.space1),
              const StubeMessageBlock.error(
                message: 'The last backup stopped because of a problem.',
              ),
            ],
            if (held &&
                hold != null &&
                hold.hasNextTry &&
                retryNotBefore != null) ...<Widget>[
              SizedBox(height: tokens.space1),
              Text(
                'Next try: ${_at(context, retryNotBefore, now())}',
                style: style.bodyMedium?.copyWith(
                  color: scheme.onSurfaceVariant,
                ),
              ),
            ],
            if (status.sentCount > 0 &&
                status.phase != PhotosBackupPhase.backingUp) ...<Widget>[
              SizedBox(height: tokens.space1),
              Text(
                'Sent, confirming: ${_items(status.sentCount)}',
                key: const ValueKey('photos-backup-sent-confirming'),
                style: style.bodyMedium?.copyWith(
                  color: scheme.onSurfaceVariant,
                ),
              ),
            ],
            if (held && status.waitingCount > 0) ...<Widget>[
              SizedBox(height: tokens.space1),
              Text(
                '${_items(status.waitingCount)} waiting',
                style: style.bodyMedium?.copyWith(
                  color: scheme.onSurfaceVariant,
                ),
              ),
            ],
            if (lastRun != null &&
                hold != PhotosBackupHold.systemFull) ...<Widget>[
              SizedBox(height: tokens.space1),
              Text(
                'Last backup: ${whenWords(context, lastRun, now())}',
                style: style.bodySmall?.copyWith(
                  color: scheme.onSurfaceVariant,
                ),
              ),
            ],
          ],
        ),
      ),
    );
  }
}

/// What the check after a restore of the server says.
final class RestoreNotice {
  /// A notice of [status].
  const RestoreNotice({
    required this.status,
    required this.onDismiss,
    this.checking = false,
    this.heldUp = const [],
    this.off = false,
  });

  /// Where the check stands.
  final RestoreStatus status;

  /// Whether it is asking the server now.
  final bool checking;

  /// The names of the shared albums that keep it open, null for one without a name here.
  final List<String?> heldUp;

  /// Whether backup is off, so that nothing is on its way.
  final bool off;

  /// The person asked to put away what the finished check found.
  final VoidCallback onDismiss;
}

class _Restored extends StatelessWidget {
  const _Restored({required this.restore, required this.limited});

  final RestoreNotice restore;

  /// Whether the app may read only some of the photos.
  final bool limited;

  String? get _lead {
    final status = restore.status;
    final resent = status.resent;
    // True whether they wait, for Wi-Fi say, or are going out.
    final sending = resent == 0
        ? null
        : '${_items(resent)} ${resent == 1 ? 'was' : 'were'} missing and will '
              'be sent again${restore.off ? ' once backup is on' : ''}.';
    if (status.pending) {
      final held = restore.heldUp.firstOrNull;
      final why = restore.checking
          ? 'Checking that your photos are still there…'
          : restore.heldUp.isNotEmpty
          ? 'Stube can’t read '
                '${held == null ? 'a shared album you ticked' : 'the shared album “$held”'}'
                ', so the check stays open. Switch it off under '
                '“Albums on this iPhone” to finish.'
          : status.unanswered
          ? 'The server didn’t answer for some items. Stube checks again later.'
          : 'The check hasn’t finished. Stube checks again later.';
      return [
        'The server was restored from an older backup.',
        why,
        ?sending,
      ].join(' ');
    }
    if (!status.report) return null;
    final nothingLost =
        resent == 0 && status.notOnPhone == 0 && status.notCovered == 0;
    return [
      'The server was restored.',
      ?sending,
      if (nothingLost) 'Everything this phone sent since then is still there.',
    ].join(' ');
  }

  @override
  Widget build(BuildContext context) {
    final tokens = Theme.of(context).extension<StubeTokens>()!;
    final status = restore.status;
    final lost = status.notOnPhone;
    final left = status.notCovered;
    String gone(int n) =>
        '${_items(n)} ${n == 1 ? 'is' : 'are'} gone from the server';
    final lines = [
      ?_lead,
      if (lost > 0)
        limited
            ? '${gone(lost)}. Stube can’t see all your photos, so it can’t send '
                  '${lost == 1 ? 'it' : 'them'} again.'
            : '${gone(lost)} and Stube can’t find '
                  '${lost == 1 ? 'it' : 'them'} on this phone.',
      if (left > 0)
        '${gone(left)} and ${left == 1 ? 'is' : 'are'} not part of what is '
            'backed up now.',
    ];
    if (lines.isEmpty) return const SizedBox.shrink();
    return Padding(
      padding: EdgeInsets.only(bottom: tokens.space3),
      child: Semantics(
        container: true,
        liveRegion: true,
        child: Column(
          crossAxisAlignment: CrossAxisAlignment.start,
          children: <Widget>[
            for (final (i, line) in lines.indexed) ...<Widget>[
              if (i > 0) SizedBox(height: tokens.space1),
              Text(line, style: Theme.of(context).textTheme.bodyLarge),
            ],
            if (!status.pending)
              TextButton(
                key: const ValueKey('photos-backup-restore-dismiss'),
                onPressed: restore.onDismiss,
                child: const Text('Dismiss'),
              ),
          ],
        ),
      ),
    );
  }
}

/// The card that says where the backup stands.
class _StatusCard extends StatelessWidget {
  const _StatusCard({required this.child});

  final Widget child;

  @override
  Widget build(BuildContext context) {
    final tokens = Theme.of(context).extension<StubeTokens>()!;
    return Card.filled(
      margin: EdgeInsets.zero,
      child: Padding(padding: EdgeInsets.all(tokens.space4), child: child),
    );
  }
}

/// How far a run is; it turns without figures while the total is not known.
class _Ring extends StatelessWidget {
  const _Ring({required this.progress});

  final PhotosBackupProgress progress;

  @override
  Widget build(BuildContext context) {
    final tokens = Theme.of(context).extension<StubeTokens>()!;
    final style = Theme.of(context).textTheme;
    final total = progress.totalItems;
    final left = progress.leftItems;
    // Nothing left and the ring short of full: say where the rest went.
    final rest = left == 0 && progress.failedItems > 0
        ? '${progress.failedItems} failed'
        : '$left left';
    final done = total == null || total == 0
        ? null
        : progress.doneItems / total;
    // Rounded down: never 100% while something is left.
    final percent = done == null ? null : '${(done * 100).floor()}%';
    return SizedBox.square(
      // Grows with the text, but leaves room for the words below on a small phone.
      dimension: min(
        MediaQuery.textScalerOf(context).scale(tokens.space8 * 4),
        tokens.space8 * 6,
      ),
      child: AspectRatio(
        aspectRatio: 1,
        child: Stack(
          fit: StackFit.expand,
          children: <Widget>[
            CircularProgressIndicator(
              value: done,
              strokeWidth: tokens.space2,
              // The value must read as a number; what is left goes with the name.
              semanticsLabel: left == null
                  ? 'Backup progress'
                  : 'Backup progress, $rest',
              semanticsValue: percent,
            ),
            if (percent != null)
              ExcludeSemantics(
                child: Padding(
                  padding: EdgeInsets.all(tokens.space4),
                  child: FittedBox(
                    fit: BoxFit.scaleDown,
                    child: Column(
                      children: <Widget>[
                        Text(percent, style: style.headlineSmall),
                        Text(rest, style: style.bodyMedium),
                      ],
                    ),
                  ),
                ),
              ),
          ],
        ),
      ),
    );
  }
}

/// The bytes of a run, as far as they are known.
String? _bytes(PhotosBackupProgress progress) {
  final sent = progress.currentBytesSent;
  final total = progress.currentBytesTotal;
  final all = progress.totalBytes;
  final bytes = sent != null && total != null
      ? '${byteSize(sent)} of ${byteSize(total)}'
      : all != null
      ? '${byteSize(progress.doneBytes)} of ${byteSize(all)}'
      : progress.doneBytes > 0
      ? '${byteSize(progress.doneBytes)} so far'
      : null;
  final detail = [?progress.currentName, ?bytes].join(' · ');
  return detail.isEmpty ? null : detail;
}

class _SectionHeader extends StatelessWidget {
  const _SectionHeader({required this.title, this.action});

  final String title;
  final Widget? action;

  @override
  Widget build(BuildContext context) {
    final tokens = Theme.of(context).extension<StubeTokens>()!;
    return Padding(
      padding: EdgeInsets.only(top: tokens.space4),
      child: Wrap(
        alignment: WrapAlignment.spaceBetween,
        crossAxisAlignment: WrapCrossAlignment.center,
        children: <Widget>[
          Semantics(
            header: true,
            child: Text(title, style: Theme.of(context).textTheme.titleSmall),
          ),
          ?action,
        ],
      ),
    );
  }
}

/// The words for a clean backup of a library the app may read only in part. The headline
/// names the selection, never the phone: the rest of it is not backed up.
String _selectionHeadline(PhotosBackupSelection selection, BackupStart start) {
  final from = switch (start) {
    BackupStartsOn(:final day) => ' from ${photosBackupDay(day)} on',
    _ => '',
  };
  return switch (selection.count) {
    1 => 'The item you selected$from is backed up',
    null => 'The items you selected$from are backed up',
    final n => 'The $n items you selected$from are backed up',
  };
}

/// The words for a run that is not going and not held, and left something over. Every
/// combination says what is left, so a failure is never reported as success.
String _idleHeadline(PhotosBackupStatus status) {
  final failed = status.failedCount;
  final sent = status.sentCount;
  final unread = status.unreadSharedCount;
  // Both are among the waiting ones, where those are counted.
  final waiting = max(status.waitingCount, sent + unread);
  if (failed == 0 && unread > 0 && sent == 0 && waiting <= unread) {
    return 'Backed up, except ${_items(unread)}';
  }
  if (failed == 0 && sent > 0 && unread == 0 && waiting <= sent) {
    return 'Sent, waiting for confirmation';
  }
  if (failed > 0 && waiting > 0) {
    return '${_items(failed)} failed, ${_items(waiting)} not backed up';
  }
  if (failed > 0) return '${_items(failed)} failed to back up';
  return '${_items(waiting)} not backed up';
}

/// The headline of a run in progress; while the library is still being read there is no total to
/// say, so it says what is done so far and nothing about how much is left.
String _backingUp(PhotosBackupProgress progress) {
  final total = progress.totalItems;
  if (total != null) return 'Backing up ${_items(total)}';
  return progress.doneItems == 0
      ? 'Looking through your photos'
      : 'Backing up, ${progress.doneItems} done so far';
}

const _checking = 'Checking for photos that aren’t backed up yet…';
const _allBackedUp = 'All backed up';

const _carriesOn = 'The next automatic backup carries on.';

String _notRecorded(int n, {required bool automatic}) =>
    '${_items(n)} ${n == 1 ? 'is' : 'are'} not backed up yet. '
    '${automatic ? _carriesOn : 'Press “Back up now”.'}';

String _items(int n) => n == 1 ? '1 item' : '$n items';

/// A time in the future ("today at 14:05", "tomorrow at …" falls back to the date).
String _at(BuildContext context, DateTime at, DateTime now) {
  final l10n = MaterialLocalizations.of(context);
  if (!at.isAfter(now)) return 'now';
  final time = l10n.formatTimeOfDay(TimeOfDay.fromDateTime(at));
  final today = DateTime(now.year, now.month, now.day);
  final day = DateTime(at.year, at.month, at.day);
  return today == day
      ? 'today at $time'
      : '${l10n.formatMediumDate(at)} at $time';
}

/// A day as the backup screens write it.
String photosBackupDay(DateTime day) {
  const months = [
    'Jan', 'Feb', 'Mar', 'Apr', 'May', 'Jun', //
    'Jul', 'Aug', 'Sep', 'Oct', 'Nov', 'Dec', //
  ];
  final local = day.toLocal();
  return '${local.day} ${months[local.month - 1]} ${local.year}';
}
