import 'dart:async';
import 'dart:math' show max, min;
import 'dart:typed_data';

import 'package:flutter/foundation.dart'
    show TargetPlatform, ValueListenable, defaultTargetPlatform;
import 'package:material_ui/material_ui.dart';
import 'package:stube_ui/stube_ui.dart';

import 'backup/backup_start.dart';
import 'backup/icloud_download.dart';
import 'backup/item_picture.dart';
import 'backup/restore_check.dart';
import 'device_word.dart';
import 'photos_backup_run_card.dart';
import 'photos_backup_status.dart';
import 'texts/backup_headline_words.dart';
import 'texts/backup_list_words.dart';
import 'texts/backup_words.dart';
import 'texts/photos_texts.dart';
import 'when_words.dart';

/// How many waiting items the "Not backed up" list shows before it says how many more there are
/// (the caller decides how many it passes; this is the most the screen lays out).
const photosBackupListLimit = 50;

/// The Photos app's backup screen (mobile-apps 18.1): what the backup is doing, and only what
/// the person can act on.
///
/// It reads [status] and calls [onRetryFailed]; it owns no ledger, run, schedule or route, so
/// the caller decides where it appears and what a retry does. A null status is the first
/// read still under way. When everything is backed up it says so in one quiet line: no banner,
/// no button, no list.
class PhotosBackupStatusScreen extends StatelessWidget {
  /// Creates the screen. [now] is the clock the "last backup" words are measured against.
  const PhotosBackupStatusScreen({
    required this.status,
    required this.onRetryFailed,
    this.onLeaveOut,
    this.onTakeBack,
    this.onUseOriginal,
    this.onTryAgain,
    this.downloading,
    this.onReload,
    this.onUseMobileData,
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
    this.footer,
    this.pictures,
    this.range = const PhotosBackupRange(),
    super.key,
  });

  /// Pictures of the listed items; without it the rows carry their mark alone.
  final BackupItemPictures? pictures;

  /// Where the backup saves to and when it runs, below the lists; none by default.
  final Widget? rules;

  /// What ends the page, after [rules].
  final Widget? footer;

  /// What the backup takes of the library; null when that cannot be told, which claims
  /// nothing.
  final PhotosBackupRange? range;

  /// The state to show; null while it is first read.
  final ValueListenable<PhotosBackupStatus?> status;

  /// The person asked to try the failed items again.
  final VoidCallback onRetryFailed;

  /// Leaves the item of a row out of the backup.
  final ValueChanged<String>? onLeaveOut;

  /// Takes a left-out item in again.
  final ValueChanged<String>? onTakeBack;

  /// Backs up the original of a row's item instead of its edit.
  final ValueChanged<String>? onUseOriginal;

  /// Fetches the item of a waiting row once more.
  final ValueChanged<String>? onTryAgain;

  /// The iCloud download under way, shown on its item's row.
  final ValueListenable<ICloudDownload?>? downloading;

  /// The person asked to read the backup state again; offered only when it could not be read.
  final VoidCallback? onReload;

  /// The person asked to let photos go over mobile data, with how many items wait and how
  /// many of them are photos, where that is known. Offered while the backup waits for Wi-Fi
  /// and photos may be among them; null where mobile data is allowed already or cannot be
  /// changed.
  final void Function(int items, int? photos)? onUseMobileData;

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
    backgroundColor: Theme.of(context).colorScheme.surfaceContainerLow,
    appBar: AppBar(
      title: Text(PhotosTexts.of(context).backupWords.headline.title),
      actions: actions,
      backgroundColor: Theme.of(context).colorScheme.surfaceContainerLow,
    ),
    bottomNavigationBar: bottom,
    body: SafeArea(
      child: ValueListenableBuilder<PhotosBackupStatus?>(
        valueListenable: status,
        builder: (context, value, _) => value == null
            ? StubeLoading(
                label: PhotosTexts.of(context).backupWords.headline.reading,
              )
            : _Body(
                status: value,
                onRetryFailed: onRetryFailed,
                onLeaveOut: onLeaveOut,
                onTakeBack: onTakeBack,
                onUseOriginal: onUseOriginal,
                onTryAgain: onTryAgain,
                downloading: downloading,
                onReload: onReload,
                onUseMobileData: onUseMobileData,
                now: now,
                start: start,
                selection: selection,
                notRecorded: notRecorded,
                counting: counting,
                restore: restore,
                rules: rules,
                footer: footer,
                pictures: pictures,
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
    required this.onLeaveOut,
    required this.onTakeBack,
    required this.onUseOriginal,
    required this.onTryAgain,
    required this.downloading,
    required this.onReload,
    required this.onUseMobileData,
    required this.now,
    required this.start,
    required this.selection,
    required this.notRecorded,
    required this.counting,
    required this.automatic,
    required this.restore,
    required this.destination,
    required this.range,
    required this.pictures,
    required this.rules,
    required this.footer,
  });

  final BackupItemPictures? pictures;
  final Widget? rules;
  final Widget? footer;

  final RestoreNotice? restore;
  final String? destination;
  final PhotosBackupRange? range;

  final PhotosBackupStatus status;
  final VoidCallback onRetryFailed;
  final ValueChanged<String>? onLeaveOut;
  final ValueChanged<String>? onTakeBack;
  final ValueChanged<String>? onUseOriginal;
  final ValueChanged<String>? onTryAgain;
  final ValueListenable<ICloudDownload?>? downloading;
  final VoidCallback? onReload;
  final void Function(int items, int? photos)? onUseMobileData;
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

  /// Whether a row's words would only repeat, or contradict, a full storage's headline.
  bool _saidAbove(PhotosBackupWaitingItem item) =>
      status.hold?.isStorageFull == true &&
      (item.hold.isStorageFull ||
          const {
            PhotosBackupHold.queued,
            PhotosBackupHold.notStarted,
            PhotosBackupHold.serverBusy,
            PhotosBackupHold.stillWaiting,
          }.contains(item.hold));

  /// What a waiting row says under its name; nothing when the headline already says it.
  String? _about(BuildContext context, PhotosBackupWaitingItem item) {
    if (item.hold == status.hold &&
        item.retryAt == null &&
        _isHeadline(item.hold)) {
      return null;
    }
    final words = PhotosTexts.of(context).backupWords;
    final label = item.hold.itemLabelOn(
      defaultTargetPlatform,
      automatic: automatic,
      words: words,
      // A run under way has no button to press, and a row with "Try again" means that one.
      button: status.phase != PhotosBackupPhase.idle
          ? PhotosBackupButton.none
          : item.hold.triesOneItem && onTryAgain != null
          ? PhotosBackupButton.tryAgain
          : PhotosBackupButton.backUpNow,
    );
    return item.retryAt == null
        ? label
        : '$label · ${words.headline.nextTry(_at(context, words.headline, item.retryAt!, now()))}';
  }

  /// What a waiting row that is stuck offers.
  List<(String, VoidCallback)> _offered(BackupListWords words, String id) {
    final item = status.waiting.firstWhere((item) => item.id == id);
    // Trying again is for a wait on the item itself, and not while a run is at it anyway.
    return [
      if (item.hold.triesOneItem && status.phase == PhotosBackupPhase.idle)
        if (onTryAgain case final again?) (words.tryAgain, () => again(id)),
      if (item.canUseOriginal)
        if (onUseOriginal case final use?)
          (words.backUpOriginal, () => use(id)),
      if (item.canLeaveOut)
        if (onLeaveOut case final leave?) (words.leaveOut, () => leave(id)),
    ];
  }

  /// A titled card of items: at most [photosBackupListLimit] [rows] of [count].
  List<Widget> _group(
    BuildContext context, {
    required String title,
    required IconData icon,
    required Color color,
    required int count,
    required List<(String, String, String?, String?, String, List<String>)>
    rows,
    required String moreKey,
    String? note,
    List<(String, VoidCallback)> Function(String id)? actions,
  }) {
    final tokens = Theme.of(context).extension<StubeTokens>()!;
    final style = Theme.of(context).textTheme;
    final words = PhotosTexts.of(context).backupWords.lists;
    final shown = rows.take(photosBackupListLimit).toList();
    return <Widget>[
      _SectionHeader(title: title),
      if (note != null) Text(note, style: style.bodyLarge),
      SizedBox(height: tokens.space2),
      Card.filled(
        color: Theme.of(context).colorScheme.surfaceContainerLowest,
        margin: EdgeInsets.zero,
        child: Column(
          crossAxisAlignment: CrossAxisAlignment.stretch,
          children: <Widget>[
            for (final (key, name, about, small, id, why) in shown)
              ListTile(
                key: ValueKey('photos-backup-$key'),
                leading: ExcludeSemantics(
                  child: _Leading(
                    pictures: pictures,
                    localId: _localId(id),
                    mark: Icon(icon, color: color),
                  ),
                ),
                onTap: pictures == null
                    ? null
                    : () => _openItem(
                        context,
                        pictures!,
                        id,
                        why: why,
                        code: small,
                      ),
                title: Text(name, style: style.titleMedium),
                subtitle:
                    about == null &&
                        small == null &&
                        (actions?.call(id) ?? const []).isEmpty
                    ? null
                    : _RowBody(
                        downloading: downloading,
                        localId: _localId(id),
                        words: words,
                        about: about,
                        code: small,
                        offered: actions?.call(id) ?? const [],
                      ),
              ),
            if (count > shown.length)
              ListTile(
                title: Text(
                  words.more(count - shown.length),
                  key: ValueKey('photos-backup-$moreKey-more'),
                ),
              ),
          ],
        ),
      ),
    ];
  }

  @override
  Widget build(BuildContext context) {
    final tokens = Theme.of(context).extension<StubeTokens>()!;
    final scheme = Theme.of(context).colorScheme;
    final othersCount = max(
      status.stillToSend - status.mixedUpCount,
      status.waiting.length,
    );
    final words = PhotosTexts.of(context).backupWords.lists;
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
                      onRetryFailed: onRetryFailed,
                      onUseMobileData: onUseMobileData,
                      status: status,
                      destination: destination,
                      pictures: pictures,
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
                  if (status.phase == PhotosBackupPhase.backingUp)
                    BackupRunStrips(
                      progress: status.progress!,
                      pictures: pictures,
                    ),
                  if (status.phase == PhotosBackupPhase.unreadable &&
                      onReload != null)
                    Align(
                      alignment: AlignmentDirectional.centerStart,
                      child: TextButton(
                        key: const ValueKey('photos-backup-reload'),
                        onPressed: onReload,
                        child: Text(PhotosTexts.of(context).tryAgain),
                      ),
                    ),
                ],
              ),
            ),
            SliverPadding(
              padding: EdgeInsets.symmetric(horizontal: tokens.space4),
              sliver: SliverList.list(
                children: <Widget>[
                  if (status.failedCount > 0)
                    ..._group(
                      context,
                      title: words.couldNot(status.failedCount),
                      icon: Icons.error_outline,
                      color: scheme.error,
                      count: status.failedCount,
                      rows: [
                        for (final item in status.failed)
                          (
                            'failed-${item.id}',
                            item.name,
                            item.reason,
                            null,
                            item.id,
                            [item.reason],
                          ),
                      ],
                      moreKey: 'failed',
                    ),
                  if (status.withoutEditCount > 0)
                    ..._group(
                      context,
                      title: words.withoutEditTitle(status.withoutEditCount),
                      note: words.withoutEditNote(
                        status.withoutEditCount,
                        deviceWord(),
                      ),
                      icon: Icons.info_outline,
                      color: scheme.onSurfaceVariant,
                      count: status.withoutEditCount,
                      rows: [
                        for (final item in status.withoutEdit)
                          (
                            'original-${item.id}',
                            item.name,
                            null,
                            null,
                            item.id,
                            [words.withoutEditNote(1, deviceWord())],
                          ),
                      ],
                      moreKey: 'without-edit',
                    ),
                  if (status.tooLargeCount > 0)
                    ..._group(
                      context,
                      title: words.tooLargeTitle(status.tooLargeCount),
                      note: words.tooLargeNote(
                        status.tooLargeCount,
                        deviceWord(),
                      ),
                      icon: Icons.phone_android,
                      color: scheme.onSurfaceVariant,
                      count: status.tooLargeCount,
                      rows: [
                        for (final item in status.tooLarge)
                          (
                            'waiting-${item.id}',
                            item.name,
                            item.detail,
                            null,
                            item.id,
                            [
                              item.hold.messageOn(
                                defaultTargetPlatform,
                                words: PhotosTexts.of(context).backupWords,
                              ),
                            ],
                          ),
                      ],
                      moreKey: 'too-large',
                    ),
                  if (status.mixedUpCount > 0) ...<Widget>[
                    _SectionHeader(title: words.mixedUpTitle(deviceWord())),
                    SizedBox(height: tokens.space2),
                    StubeMessageBlock.info(
                      message: words.mixedUpNote(
                        status.mixedUpCount,
                        deviceWord(),
                      ),
                    ),
                  ],
                  if (othersCount > 0)
                    ..._group(
                      context,
                      // Nothing of these is still to be sent, so no row says it is.
                      title: _onlyUnconfirmed(status)
                          ? words.notConfirmed(othersCount)
                          : words.waitingTitle(othersCount),
                      icon: Icons.schedule,
                      color: scheme.onSurfaceVariant,
                      count: othersCount,
                      rows: [
                        for (final item in status.waiting)
                          (
                            'waiting-${item.id}',
                            item.name,
                            _onlyUnconfirmed(status) || _saidAbove(item)
                                ? null
                                : _about(context, item),
                            item.detail,
                            item.id,
                            [
                              if (!_onlyUnconfirmed(status))
                                item.hold.messageOn(
                                  defaultTargetPlatform,
                                  words: PhotosTexts.of(context).backupWords,
                                  automatic: automatic,
                                  // The large view has no button under it.
                                  button: PhotosBackupButton.none,
                                ),
                            ],
                          ),
                      ],
                      moreKey: 'waiting',
                      actions: (id) => _offered(words, id),
                    ),
                  if (status.leftOutCount > 0)
                    ..._group(
                      context,
                      title: words.leftOutTitle(status.leftOutCount),
                      note: words.leftOutNote(
                        status.leftOutCount,
                        deviceWord(),
                      ),
                      icon: Icons.remove_circle_outline,
                      color: scheme.onSurfaceVariant,
                      count: status.leftOutCount,
                      rows: [
                        for (final item in status.leftOut)
                          (
                            'left-${item.id}',
                            item.name,
                            null,
                            null,
                            item.id,
                            [words.leftOutNote(1, deviceWord())],
                          ),
                      ],
                      moreKey: 'left-out',
                      actions: (id) => [
                        if (onTakeBack case final back?)
                          (words.takeBack, () => back(id)),
                      ],
                    ),
                ],
              ),
            ),
            if (rules case final rules?) SliverToBoxAdapter(child: rules),
            if (footer case final footer?)
              SliverPadding(
                padding: EdgeInsets.symmetric(horizontal: tokens.space4),
                sliver: SliverToBoxAdapter(child: footer),
              ),
            SliverPadding(padding: EdgeInsets.only(bottom: tokens.space6)),
          ],
        ),
      ),
    );
  }
}

class _Headline extends StatelessWidget {
  const _Headline({
    required this.onRetryFailed,
    required this.onUseMobileData,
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
    required this.pictures,
  });

  final BackupItemPictures? pictures;
  final VoidCallback onRetryFailed;
  final void Function(int items, int? photos)? onUseMobileData;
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

  // Nothing is open but what the person left out themselves.
  bool get _onlyLeftOut =>
      !unchecked &&
      (notRecorded ?? 0) == 0 &&
      status.leftOutCount > 0 &&
      status.failedCount == 0 &&
      status.tooLargeCount == 0 &&
      status.sentCount == 0 &&
      status.unreadSharedCount == 0 &&
      !status.lastRunError &&
      status.stillToSend == 0;

  /// The headline of a backup at rest that is not simply "All backed up".
  String _idleWords(BackupHeadlineWords words) {
    if (!status.isAllConfirmed) {
      return _onlyLeftOut
          ? words.backedUpLeftOut(status.leftOutCount)
          : _idleHeadline(status, words);
    }
    final nothing = words.nothingWaiting;
    // What the last backup took is not known to be what is chosen now, so nothing is said of
    // it until the count is in.
    if (counting) return words.checking;
    // An item without its edit: nothing is left to send, and "all" would claim too much.
    if (status.withoutEditCount > 0 && notRecorded == 0) return words.backedUp;
    if (selection != null && !selection!.known) return nothing;
    final unrecorded = notRecorded;
    if (unrecorded == null) return nothing;
    if (unrecorded > 0) {
      return words.notRecorded(unrecorded, automatic: automatic);
    }
    final range = this.range;
    if (range == null) return nothing;
    final from = switch (start) {
      BackupStartsOn(:final day) => day,
      _ => null,
    };
    if (selection != null && start is! BackupStartUnknown) {
      return words.selectionBackedUp(
        selection!.count,
        from,
        videos: !range.videosLeftOut,
      );
    }
    return switch (start) {
      BackupStartsAllTime() => words.rangeBackedUp(
        selectedAlbums: range.selectedAlbums,
        videosLeftOut: range.videosLeftOut,
      ),
      BackupStartsOn(:final day) => words.upToDateFrom(day),
      BackupStartUnknown() => nothing,
    };
  }

  @override
  Widget build(BuildContext context) {
    final says = PhotosTexts.of(context);
    final words = says.backupWords.headline;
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
        status.withoutEditCount == 0 &&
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
    final progress = status.progress;
    final held =
        status.phase == PhotosBackupPhase.waiting ||
        status.phase == PhotosBackupPhase.paused;
    final running = status.phase == PhotosBackupPhase.backingUp;
    final muted = style.bodyMedium?.copyWith(color: scheme.onSurfaceVariant);
    final Widget lead = switch (status.phase) {
      PhotosBackupPhase.unknown => Text(
        words.stillLooking(deviceWord()),
        style: style.titleMedium,
      ),
      PhotosBackupPhase.unreadable => StubeMessageBlock.error(
        message: words.unreadable,
      ),
      PhotosBackupPhase.idle when status.failedCount > 0 => Text(
        words.couldNotBeBackedUp(status.failedCount),
        style: style.titleMedium,
      ),
      PhotosBackupPhase.idle => Text(
        allBackedUp ? words.allBackedUp : _idleWords(words),
        style: style.titleMedium,
      ),
      PhotosBackupPhase.backingUp => BackupRunHeader(
        progress: progress!,
        network: destination,
      ),
      PhotosBackupPhase.waiting || PhotosBackupPhase.paused => Column(
        crossAxisAlignment: CrossAxisAlignment.start,
        children: _held(
          hold!,
          PhotosTexts.of(context).backupWords,
          style.titleMedium,
          muted,
          switch (status.heldSince) {
            final since? => Text(
              words.pausedAt(clockWords(context, since)),
              style: muted,
            ),
            null => null,
          },
        ),
      ),
    };
    // What is saved and what is only on the phone, of the whole library; nothing while the
    // library is not counted, or before a restored server was checked.
    final saved = status.savedCount;
    final open =
        status.stillToSend +
        status.failedCount +
        (progress == null ? notRecorded ?? 0 : 0);
    final library =
        held &&
            !counting &&
            !unchecked &&
            saved != null &&
            open > 0 &&
            (progress != null || notRecorded != null)
        ? (saved: saved, waiting: open)
        : null;
    // What mobile data would be for. What the record does not hold yet is not known to be a
    // photo or a video.
    final mobileItems =
        status.stillToSend + (progress == null ? notRecorded ?? 0 : 0);
    final mobilePhotos = progress != null || notRecorded == 0
        ? status.waitingPhotoCount
        : null;
    final failed = status.lastRunError;
    final failedAtRest =
        status.phase == PhotosBackupPhase.idle && status.failedCount > 0;
    final onlyUnconfirmed = _onlyUnconfirmed(status);
    return Semantics(
      container: true,
      liveRegion: status.phase != PhotosBackupPhase.backingUp,
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.start,
        children: <Widget>[
          if (!claimsNothing) ...<Widget>[
            if (running)
              lead
            else if (held) ...<Widget>[
              _Mark(
                phase: status.phase,
                done: false,
                failed: false,
                offline: _withoutNetwork(hold!),
              ),
              SizedBox(height: tokens.space3),
              lead,
            ] else
              Row(
                children: <Widget>[
                  _Mark(
                    phase: status.phase,
                    done: allBackedUp,
                    failed: failedAtRest,
                  ),
                  SizedBox(width: tokens.space3),
                  Expanded(child: lead),
                ],
              ),
            SizedBox(height: tokens.space2),
          ],
          if (automatic &&
              status.phase == PhotosBackupPhase.idle &&
              (notRecorded ?? 0) == 0 &&
              status.waiting.any((item) => item.hold.endsByItself)) ...<Widget>[
            SizedBox(height: tokens.space1),
            Text(words.carriesOn, style: style.bodyMedium),
          ],
          // Below a headline about something else, else it is the headline above.
          if ((notRecorded ?? 0) > 0 &&
              // The library's numbers below hold them already.
              !(library != null && progress == null) &&
              status.phase != PhotosBackupPhase.backingUp &&
              !(status.phase == PhotosBackupPhase.idle &&
                  status.isClean &&
                  (selection?.known ?? true))) ...<Widget>[
            SizedBox(height: tokens.space1),
            Text(
              words.notRecorded(notRecorded!, automatic: automatic),
              style: style.bodyMedium,
            ),
          ],
          if (status.unreadSharedCount > status.mixedUpCount &&
              status.phase != PhotosBackupPhase.backingUp) ...<Widget>[
            SizedBox(height: tokens.space1),
            Text(
              words.unreadShared(
                status.unreadSharedCount - status.mixedUpCount,
              ),
              style: style.bodyMedium,
            ),
          ],
          // Below a headline about something else, else it is the headline above.
          if (counting &&
              status.phase == PhotosBackupPhase.idle &&
              !status.isAllConfirmed) ...<Widget>[
            SizedBox(height: tokens.space1),
            Text(words.checking, style: style.bodyMedium),
          ],
          if (selection?.known ?? false) ...<Widget>[
            SizedBox(height: tokens.space1),
            Text(words.otherPhotosNotBackedUp, style: style.bodyMedium),
          ],
          if (status.phase == PhotosBackupPhase.idle &&
              status.isAllConfirmed &&
              (range?.selectedAlbums ?? false)) ...<Widget>[
            SizedBox(height: tokens.space1),
            Text(words.otherPhotosNotIncluded, style: style.bodyMedium),
          ],
          // With every headline that says something is backed up.
          if (status.phase == PhotosBackupPhase.idle &&
              (status.isAllConfirmed ||
                  _onlyLeftOut ||
                  _idleHeadline(status, words).startsWith(words.backedUp)) &&
              (range?.videosLeftOut ?? false)) ...<Widget>[
            SizedBox(height: tokens.space1),
            Text(
              words.videosLeftOut(
                deviceWord(),
                livePhotos: defaultTargetPlatform == TargetPlatform.iOS,
              ),
              style: style.bodyMedium,
            ),
          ],
          if (start is BackupStartsOn &&
              status.phase == PhotosBackupPhase.idle &&
              status.isClean) ...<Widget>[
            SizedBox(height: tokens.space1),
            Text(
              words.olderNotIncluded(deviceWord()),
              style: style.bodyMedium?.copyWith(color: scheme.onSurfaceVariant),
            ),
          ],
          if (failed) ...<Widget>[
            SizedBox(height: tokens.space1),
            StubeMessageBlock.error(message: words.lastRunFailed),
          ],
          if (held &&
              hold != null &&
              hold.hasNextTry &&
              retryNotBefore != null) ...<Widget>[
            SizedBox(height: tokens.space1),
            Text(
              words.nextTry(_at(context, words, retryNotBefore, now())),
              style: style.bodyMedium?.copyWith(color: scheme.onSurfaceVariant),
            ),
          ],
          if (failedAtRest) ...<Widget>[
            SizedBox(height: tokens.space2),
            Text(
              words.keepThem(
                status.failedCount +
                    max(
                      status.stillToSend,
                      status.sentCount + status.unreadSharedCount,
                    ),
                deviceWord(),
              ),
              style: style.bodyMedium,
            ),
          ],
          if (onlyUnconfirmed) ...<Widget>[
            SizedBox(height: tokens.space2),
            Text(
              words.keepUnconfirmed(status.sentCount, deviceWord()),
              style: style.bodyMedium,
            ),
          ] else if (status.sentCount > 0 &&
              status.phase != PhotosBackupPhase.backingUp) ...<Widget>[
            SizedBox(height: tokens.space1),
            Text(
              words.sentConfirming(status.sentCount),
              key: const ValueKey('photos-backup-sent-confirming'),
              style: style.bodyMedium?.copyWith(color: scheme.onSurfaceVariant),
            ),
          ],
          if (library case (:final saved, :final waiting)) ...<Widget>[
            SizedBox(height: tokens.space2),
            Text(
              words.savedOnStube(saved, saved + waiting, waiting, deviceWord()),
              style: style.bodyMedium,
            ),
            SizedBox(height: tokens.space3),
            _SavedBar(value: saved / (saved + waiting)),
            SizedBox(height: tokens.space1),
            _BarEnds(words.saved(saved), words.waiting(waiting)),
            SizedBox(height: tokens.space3),
            StubeMessageBlock.info(message: words.skippedWhenContinued),
          ] else if (held &&
              status.stillToSend + status.failedCount > 0) ...<Widget>[
            SizedBox(height: tokens.space2),
            Text(
              words.keepThem(
                status.stillToSend + status.failedCount,
                deviceWord(),
              ),
              style: style.bodyMedium,
            ),
            if (progress?.totalItems case final total?) ...<Widget>[
              SizedBox(height: tokens.space3),
              _SavedBar(value: progress!.doneItems / total),
              SizedBox(height: tokens.space1),
              // Of the same run as what was sent, which may still be among the waiting ones
              // until the server confirms it.
              _BarEnds(
                words.sent(progress.doneItems),
                words.waiting(progress.leftItems!),
              ),
            ],
            SizedBox(height: tokens.space3),
            StubeMessageBlock.info(message: words.skippedWhenContinued),
          ],
          if (lastRun != null &&
              hold != PhotosBackupHold.systemFull) ...<Widget>[
            SizedBox(height: hold == null ? tokens.space1 : tokens.space3),
            Text(
              words.lastBackup(whenWords(context, lastRun, now(), says)),
              style: running ? style.bodyMedium : muted,
            ),
          ],
          if (running) BackupRunItem(progress: progress!, pictures: pictures),
          // Also where nothing goes on by itself: a press on mobile data ends at once.
          if (hold == PhotosBackupHold.waitingForWifi &&
              mobileItems > 0 &&
              mobilePhotos != 0)
            if (onUseMobileData case final use?) ...<Widget>[
              SizedBox(height: tokens.space3),
              SizedBox(
                width: double.infinity,
                child: OutlinedButton(
                  key: const ValueKey('photos-backup-use-mobile-data'),
                  onPressed: () => use(mobileItems, mobilePhotos),
                  child: Text(words.useMobileData),
                ),
              ),
            ],
          if (status.failedCount > 0) ...<Widget>[
            if (status.retryError) ...<Widget>[
              SizedBox(height: tokens.space3),
              StubeMessageBlock.error(message: words.retryFailed),
            ],
            SizedBox(height: tokens.space3),
            SizedBox(
              width: double.infinity,
              child: _retry(words, failedAtRest),
            ),
          ],
        ],
      ),
    );
  }

  /// The main button at rest; beside a run or a pause it is the quiet one.
  Widget _retry(BackupHeadlineWords words, bool main) {
    const key = ValueKey('photos-backup-retry-failed');
    final onPressed = status.retryingFailed ? null : onRetryFailed;
    final label = Text(
      status.retryingFailed ? words.retrying : words.retry(status.failedCount),
    );
    return main
        ? FilledButton(key: key, onPressed: onPressed, child: label)
        : TextButton(key: key, onPressed: onPressed, child: label);
  }

  /// The headline of a held backup and the line under it. A reason that says what is waited
  /// for is the headline itself, followed by what happens next.
  List<Widget> _held(
    PhotosBackupHold hold,
    BackupWords all,
    TextStyle? headline,
    TextStyle? muted,
    Widget? since,
  ) {
    final words = all.headline;
    if (_fullStorage(hold, words) case (final whose, final help)) {
      return <Widget>[Text(whose, style: headline), ?since, Text(help)];
    }
    final reason = hold.reasonOn(defaultTargetPlatform, words: all);
    if (_isHeadline(hold)) {
      return <Widget>[
        // As `onWifi` does: large text does not break "Wi-Fi" at its hyphen.
        Text(reason.replaceAll('Wi-Fi', 'Wi-\u2060Fi'), style: headline),
        ?since,
        Text(
          !(automatic || !status.holdEnded)
              ? words.pressToCarryOn
              : hold == PhotosBackupHold.waitingForWifi
              ? words.goesOnByItselfOnWifi
              : words.goesOnByItself,
          style: muted,
        ),
      ];
    }
    return <Widget>[
      Text(
        hold.needsPerson ? words.paused : words.waitingHeadline,
        style: headline,
      ),
      ?since,
      Text(_reason(hold, all), style: hold.needsPerson ? null : muted),
    ];
  }

  /// Why the backup is held, and whether anything carries on by itself.
  String _reason(PhotosBackupHold hold, BackupWords words) {
    if (hold.needsPerson) {
      return hold.reasonOn(
        defaultTargetPlatform,
        automatic: automatic,
        words: words,
      );
    }
    final reason = hold.reasonOn(defaultTargetPlatform, words: words);
    if (!status.holdEnded) return reason;
    return '$reason. '
        '${automatic ? words.headline.carriesOn : '${words.headline.pressToCarryOn}.'}';
  }
}

/// Whether everything left to do is on the server and only its word is missing.
bool _onlyUnconfirmed(PhotosBackupStatus status) =>
    status.phase == PhotosBackupPhase.idle &&
    status.failedCount == 0 &&
    status.unreadSharedCount == 0 &&
    status.sentCount > 0 &&
    status.stillToSend <= status.sentCount;

/// The headline of a full storage, naming whose, and who can end it; null for another hold.
(String, String)? _fullStorage(
  PhotosBackupHold hold,
  BackupHeadlineWords words,
) => switch (hold) {
  PhotosBackupHold.storageFullAccount => words.accountFull(),
  PhotosBackupHold.storageFullHousehold => words.householdFull(),
  PhotosBackupHold.storageFullInstance => words.serverFull(),
  PhotosBackupHold.storageFull => words.storageFull(),
  _ => null,
};

/// Whether the words of [hold] say what is waited for, so they are the headline themselves.
bool _isHeadline(PhotosBackupHold hold) =>
    !hold.needsPerson &&
    hold.reasonOn(defaultTargetPlatform).startsWith('Waiting for');

// A row's id is the item's local id and the resource, apart at the last bar.
String _localId(String id) {
  final bar = id.lastIndexOf('|');
  return bar < 0 ? id : id.substring(0, bar);
}

/// The item's picture, and its list's mark while there is none.
class _Leading extends StatefulWidget {
  const _Leading({
    required this.pictures,
    required this.localId,
    required this.mark,
  });

  final BackupItemPictures? pictures;
  final String localId;
  final Widget mark;

  @override
  State<_Leading> createState() => _LeadingState();
}

class _LeadingState extends State<_Leading> {
  late Future<Uint8List?>? _picture = widget.pictures?.thumbnail(
    widget.localId,
  );

  @override
  void didUpdateWidget(_Leading old) {
    super.didUpdateWidget(old);
    if (old.localId != widget.localId) {
      _picture = widget.pictures?.thumbnail(widget.localId);
    }
  }

  @override
  Widget build(BuildContext context) {
    final tokens = Theme.of(context).extension<StubeTokens>()!;
    return FutureBuilder<Uint8List?>(
      future: _picture,
      builder: (_, read) => switch (read.data) {
        final bytes? => ClipRRect(
          borderRadius: BorderRadius.circular(tokens.space2),
          child: Image.memory(
            bytes,
            width: tokens.space6 * 2,
            height: tokens.space6 * 2,
            fit: BoxFit.cover,
            gaplessPlayback: true,
          ),
        ),
        null => widget.mark,
      },
    );
  }
}

void _openItem(
  BuildContext context,
  BackupItemPictures pictures,
  String id, {
  required List<String> why,
  required String? code,
}) {
  final localId = _localId(id);
  // Read here: the dialog is above what sets the screen's language.
  final words = PhotosTexts.of(context).backupWords;
  final view = _ItemView(
    words: words,
    // A row's id ends in the part it is about.
    title: words.lists.itemTitle(video: id.endsWith('|video')),
    small: pictures.thumbnail(localId),
    large: pictures
        .large(localId)
        .timeout(const Duration(seconds: 10), onTimeout: () => null),
    details: pictures.details(localId),
    why: why,
    code: code,
  );
  unawaited(
    showStubeDialog<void>(
      context: context,
      builder: (_) => Dialog.fullscreen(child: view),
    ),
  );
}

/// One item large, with what the phone tells of it and why it is listed. The facts and the
/// small picture do not wait for the large one.
class _ItemView extends StatelessWidget {
  const _ItemView({
    required this.words,
    required this.title,
    required this.small,
    required this.large,
    required this.details,
    required this.why,
    required this.code,
  });

  final BackupWords words;
  final String title;
  final Future<Uint8List?> small;
  final Future<Uint8List?> large;
  final Future<BackupItemDetails?> details;
  final List<String> why;
  final String? code;

  @override
  Widget build(BuildContext context) {
    final tokens = Theme.of(context).extension<StubeTokens>()!;
    final style = Theme.of(context).textTheme;
    return Scaffold(
      appBar: AppBar(leading: const CloseButton(), title: Text(title)),
      body: SafeArea(
        child: ListView(
          padding: EdgeInsets.all(tokens.space4),
          children: <Widget>[
            FutureBuilder<Uint8List?>(
              future: large,
              builder: (_, big) => FutureBuilder<Uint8List?>(
                future: small,
                builder: (_, little) {
                  final picture = big.data ?? little.data;
                  if (picture != null) {
                    // A held box, so nothing below jumps as pictures arrive,
                    // and the facts stay on screen under it.
                    final screen = MediaQuery.sizeOf(context);
                    return SizedBox(
                      height: min(screen.width, screen.height / 2),
                      child: Image.memory(
                        picture,
                        fit: BoxFit.contain,
                        gaplessPlayback: true,
                      ),
                    );
                  }
                  final asked =
                      big.connectionState == ConnectionState.done &&
                      little.connectionState == ConnectionState.done;
                  return asked
                      ? Text(words.lists.noPicture, style: style.bodyLarge)
                      : const SizedBox.shrink();
                },
              ),
            ),
            SizedBox(height: tokens.space3),
            FutureBuilder<BackupItemDetails?>(
              future: details,
              builder: (context, read) {
                final line = _facts(context, read.data);
                return line.isEmpty
                    ? const SizedBox.shrink()
                    : Text(line, style: style.titleMedium);
              },
            ),
            for (final text in why) ...<Widget>[
              SizedBox(height: tokens.space3),
              Text(text, style: style.bodyLarge),
            ],
            if (code case final code?) ...<Widget>[
              SizedBox(height: tokens.space1),
              Text(code, style: style.bodySmall),
            ],
          ],
        ),
      ),
    );
  }

  /// The day and time, to find the item by in Photos, with its length and size.
  String _facts(BuildContext context, BackupItemDetails? item) {
    final taken = item?.taken?.toLocal();
    final time = taken == null
        ? null
        : MaterialLocalizations.of(context).formatTimeOfDay(
            TimeOfDay.fromDateTime(taken),
            alwaysUse24HourFormat: MediaQuery.alwaysUse24HourFormatOf(context),
          );
    return [
      if (taken != null) '${words.headline.day(taken)}, $time',
      if (item?.length case final length?) _length(length),
      // A size does not break between its number and its unit.
      if (item?.bytes case final bytes?)
        words.lists.size(bytes).replaceAll(' ', '\u00a0'),
    ].join(' · ');
  }
}

String _length(Duration length) =>
    '${length.inMinutes}:${(length.inSeconds % 60).toString().padLeft(2, '0')}';

/// The state as a picture. The words beside it say the same.
class _Mark extends StatelessWidget {
  const _Mark({
    required this.phase,
    required this.done,
    required this.failed,
    this.offline = false,
  });

  /// Whether the backup is held because the server cannot be reached as things are.
  final bool offline;

  /// Whether items failed and nothing goes on.
  final bool failed;

  final PhotosBackupPhase phase;

  /// Whether everything on the phone is backed up.
  final bool done;

  @override
  Widget build(BuildContext context) {
    final tokens = Theme.of(context).extension<StubeTokens>()!;
    final scheme = Theme.of(context).colorScheme;
    final (icon, fill, ink) = switch (phase) {
      PhotosBackupPhase.waiting || PhotosBackupPhase.paused => (
        Icons.pause_circle_outline,
        Color(tokens.colors.warningSoft),
        Color(tokens.colors.warning),
      ),
      PhotosBackupPhase.idle when failed => (
        Icons.error_outline,
        scheme.errorContainer,
        scheme.onErrorContainer,
      ),
      PhotosBackupPhase.unreadable => (
        Icons.error_outline,
        scheme.errorContainer,
        scheme.onErrorContainer,
      ),
      _ => (
        done
            ? Icons.check_circle_outline
            : phase == PhotosBackupPhase.backingUp
            ? Icons.cloud_upload_outlined
            : Icons.cloud_queue,
        scheme.primaryContainer,
        scheme.onPrimaryContainer,
      ),
    };
    final held =
        phase == PhotosBackupPhase.waiting || phase == PhotosBackupPhase.paused;
    final corner = Radius.circular(tokens.radiusMd);
    return ExcludeSemantics(
      child: Container(
        width: tokens.space12,
        height: tokens.space12,
        alignment: Alignment.center,
        decoration: BoxDecoration(
          color: fill,
          // A held backup's mark is an arch.
          borderRadius: BorderRadius.vertical(
            top: held ? Radius.circular(tokens.space12 / 2) : corner,
            bottom: corner,
          ),
        ),
        child: offline
            ? StubeIcon('cloud-off', color: ink)
            : Icon(icon, color: ink),
      ),
    );
  }
}

bool _withoutNetwork(PhotosBackupHold hold) => const {
  PhotosBackupHold.waitingForWifi,
  PhotosBackupHold.offline,
  PhotosBackupHold.roaming,
  PhotosBackupHold.serverUnreachable,
}.contains(hold);

/// How much of it is saved; the words around it say the same.
class _SavedBar extends StatelessWidget {
  const _SavedBar({required this.value});

  final double value;

  @override
  Widget build(BuildContext context) => ExcludeSemantics(
    child: LinearProgressIndicator(
      value: value,
      // The default track is the glow's soft tint, which reads as a second part.
      backgroundColor: Theme.of(context).colorScheme.outlineVariant,
    ),
  );
}

/// The words at the two ends of a [_SavedBar].
class _BarEnds extends StatelessWidget {
  const _BarEnds(this.start, this.end);

  final String start;
  final String end;

  @override
  Widget build(BuildContext context) {
    final style = Theme.of(context).textTheme.bodySmall;
    return Row(
      mainAxisAlignment: MainAxisAlignment.spaceBetween,
      children: <Widget>[
        Flexible(child: Text(start, style: style)),
        Flexible(child: Text(end, style: style)),
      ],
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

  String? _lead(BackupListWords words) {
    final status = restore.status;
    final resent = status.resent;
    // True whether they wait, for Wi-Fi say, or are going out.
    final sending = resent == 0 ? null : words.resent(resent, off: restore.off);
    if (status.pending) {
      final held = restore.heldUp.firstOrNull;
      final why = restore.checking
          ? words.checkingAfterRestore
          : restore.heldUp.isNotEmpty
          ? words.heldUp(
              held,
              deviceWord(),
              android: defaultTargetPlatform == TargetPlatform.android,
            )
          : status.unanswered
          ? words.unanswered
          : words.unfinished;
      return [words.restoredOlder, why, ?sending].join(' ');
    }
    if (!status.report) return null;
    final nothingLost =
        resent == 0 && status.notOnPhone == 0 && status.notCovered == 0;
    return [
      words.restored,
      ?sending,
      if (nothingLost) words.allStillThere(deviceWord()),
    ].join(' ');
  }

  @override
  Widget build(BuildContext context) {
    final tokens = Theme.of(context).extension<StubeTokens>()!;
    final status = restore.status;
    final lost = status.notOnPhone;
    final left = status.notCovered;
    final words = PhotosTexts.of(context).backupWords.lists;
    final lines = [
      ?_lead(words),
      if (lost > 0)
        limited
            ? words.goneUnseen(lost)
            : words.goneMissing(lost, deviceWord()),
      if (left > 0) words.goneNotCovered(left),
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
                child: Text(words.dismiss),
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
      color: Theme.of(context).colorScheme.surfaceContainerLowest,
      margin: EdgeInsets.zero,
      child: Padding(padding: EdgeInsets.all(tokens.space4), child: child),
    );
  }
}

class _SectionHeader extends StatelessWidget {
  const _SectionHeader({required this.title});

  final String title;

  @override
  Widget build(BuildContext context) {
    final tokens = Theme.of(context).extension<StubeTokens>()!;
    return Padding(
      padding: EdgeInsets.only(top: tokens.space4),
      child: Semantics(
        header: true,
        child: Text(title, style: Theme.of(context).textTheme.titleMedium),
      ),
    );
  }
}

/// The words for a run that is not going and not held, and left something over. Every
/// combination says what is left, so a failure is never reported as success.
String _idleHeadline(PhotosBackupStatus status, BackupHeadlineWords words) {
  final failed = status.failedCount;
  final sent = status.sentCount;
  final unread = status.unreadSharedCount;
  // Both are among the waiting ones, where those are counted.
  final waiting = max(status.waitingCount, sent + unread);
  if (failed == 0 && unread > 0 && sent == 0 && waiting <= unread) {
    return words.backedUpExcept(unread);
  }
  // What is too large will never be sent, so it does not keep this from being said.
  if (failed == 0 && sent > 0 && unread == 0 && status.stillToSend <= sent) {
    return words.sentWaiting;
  }
  if (failed > 0 && waiting > 0) {
    return words.failedAndWaiting(failed, waiting);
  }
  if (failed > 0) return words.failedToBackUp(failed);
  return words.notBackedUp(waiting);
}

/// A time in the future ("today at 14:05", "tomorrow at …" falls back to the date).
String _at(
  BuildContext context,
  BackupHeadlineWords words,
  DateTime at,
  DateTime now,
) {
  final l10n = MaterialLocalizations.of(context);
  if (!at.isAfter(now)) return words.now;
  final time = clockWords(context, at);
  final today = DateTime(now.year, now.month, now.day);
  final day = DateTime(at.year, at.month, at.day);
  return today == day
      ? words.todayAt(time)
      : words.dateAt(l10n.formatMediumDate(at), time);
}

/// A day as the backup screens write it, in English.
String photosBackupDay(DateTime day) =>
    const EnglishBackupHeadlineWords().day(day);

/// Why a row waits and what it offers, or how far its download is while there is one.
class _RowBody extends StatelessWidget {
  const _RowBody({
    required this.downloading,
    required this.localId,
    required this.words,
    required this.about,
    required this.code,
    required this.offered,
  });

  final ValueListenable<ICloudDownload?>? downloading;
  final String localId;
  final BackupListWords words;
  final String? about;
  final String? code;
  final List<(String, VoidCallback)> offered;

  Widget _waits(BuildContext context, StubeTokens tokens) {
    final theme = Theme.of(context);
    return Column(
      crossAxisAlignment: CrossAxisAlignment.start,
      children: <Widget>[
        if (about case final about?)
          Text(
            about,
            style: theme.textTheme.bodyLarge?.copyWith(
              color: theme.colorScheme.onSurfaceVariant,
            ),
          ),
        if (code case final code?) Text(code, style: theme.textTheme.bodySmall),
        if (offered.isNotEmpty)
          Wrap(
            spacing: tokens.space5,
            children: [
              for (final (label, act) in offered)
                TextButton(
                  // In line with the text above.
                  style: TextButton.styleFrom(
                    padding: EdgeInsets.zero,
                    alignment: AlignmentDirectional.centerStart,
                  ),
                  onPressed: act,
                  child: Text(label),
                ),
            ],
          ),
      ],
    );
  }

  @override
  Widget build(BuildContext context) {
    final tokens = Theme.of(context).extension<StubeTokens>()!;
    final downloading = this.downloading;
    if (downloading == null) return _waits(context, tokens);
    return ValueListenableBuilder(
      valueListenable: downloading,
      builder: (context, now, _) {
        if (now == null || now.localId != localId) {
          return _waits(context, tokens);
        }
        return Padding(
          padding: EdgeInsets.only(top: tokens.space2),
          child: Column(
            crossAxisAlignment: CrossAxisAlignment.stretch,
            spacing: tokens.space2,
            children: [
              Text(words.loadingFromCloud((now.fraction * 100).round())),
              LinearProgressIndicator(value: now.fraction),
            ],
          ),
        );
      },
    );
  }
}
