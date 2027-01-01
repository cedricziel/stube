import 'dart:math' show max;

import 'package:flutter/foundation.dart'
    show TargetPlatform, defaultTargetPlatform, visibleForTesting;

import 'device_word.dart';
import 'texts/backup_words.dart';

/// The button a reason can tell the person to press.
enum PhotosBackupButton {
  /// "Back up now", at the bottom of the screen.
  backUpNow,

  /// "Try again", on the item's own row.
  tryAgain,

  /// Nothing to press where the reason is shown: it names no button.
  none,
}

String _naming(String reason, PhotosBackupButton button) =>
    button == PhotosBackupButton.tryAgain
    ? reason
          .replaceAll('Back up now', 'Try again')
          .replaceAll('Jetzt sichern', 'Noch einmal versuchen')
    : reason;

/// [text] with a capital first letter, unless it starts with a name: iCloud, iPhone or a file's.
@visibleForTesting
String sentenceStart(String text) =>
    text.startsWith(RegExp(r'[a-zäöü]+([\s,:]|$)'))
    ? '${text[0].toUpperCase()}${text.substring(1)}'
    : text;

/// Why the backup is not sending, or why one item is not backed up yet.
///
/// The words are the ones the person reads; the engine decides which hold applies, this file
/// only names them. Each hold has the [code] a run reports as its stop reason, so the caller
/// can look one up with [PhotosBackupHold.fromCode].
enum PhotosBackupHold {
  /// Only unmetered Wi-Fi may be used and the phone is not on one.
  waitingForWifi('waiting-for-wifi', 'Waiting for Wi-Fi', needsPerson: false),

  /// There is no network.
  offline('offline', 'Waiting for a connection', needsPerson: false),

  /// Mobile data while roaming, which never uploads.
  roaming(
    'roaming',
    'Paused while your {device} is roaming',
    needsPerson: false,
  ),

  /// Battery saver or Low Power Mode is on.
  batterySaver(
    'battery-saver',
    'Paused: Low Power Mode is on',
    needsPerson: false,
  ),

  /// The person asked to back up only while charging.
  waitingForCharger(
    'waiting-for-charger',
    'Waiting for the charger',
    needsPerson: false,
  ),

  /// The server asked the app to slow down (`Retry-After` on a 429 or 503), or could not be
  /// reached for now. The app asks again by itself.
  serverBusy(
    'server-busy',
    'Waiting: Stube is busy and will be tried again',
    needsPerson: false,
    shortMessage: 'Waiting for Stube',
  ),

  /// A run ended because the server kept asking it to wait. Nothing asks again by itself.
  serverStillBusy(
    'server-still-busy',
    'Stube is busy, so some items are not backed up yet. '
        'Press “Back up now” to try again later.',
    needsPerson: true,
    shortMessage: 'Stube is busy',
  ),

  /// The server gives no answer. The run waits for it and goes on by itself.
  serverUnreachable(
    'server-unreachable',
    'Waiting for Stube',
    needsPerson: false,
  ),

  /// The item has not had its turn and no run is going, so it gets none by itself.
  notStarted(
    'not-started',
    'Press “Back up now” to carry on',
    needsPerson: false,
  ),

  /// The server asked the app to wait and no run is going, so nothing asks again by itself.
  stillWaiting(
    'still-waiting',
    'Still waiting. “Back up now” continues.',
    needsPerson: true,
  ),

  /// The item has not had its turn yet. Not a reason to worry; it is what "not backed up"
  /// means for most of a new library.
  queued('queued', 'Waiting for its turn', needsPerson: false),

  /// The system took as many uploads as it takes at once: the run ended on purpose and the rest
  /// goes with the next run. The normal end of a scheduled run on a big library.
  systemFull(
    'system-full',
    'More items go with the next backup',
    needsPerson: false,
    shortMessage: 'Goes with the next backup',
  ),

  /// The item had a problem and is tried again by itself.
  retrying(
    'retrying',
    'Had a problem, will be tried again',
    needsPerson: false,
  ),

  /// The server refused the item as too large, so it is left out.
  tooLarge('payload-too-large', 'Too large for Stube', needsPerson: true),

  /// The backup left the item out for a reason it has no words for here.
  leftOut('left-out', 'Left out of the backup', needsPerson: true),

  /// The server said a storage level is full.
  storageFull(
    'storage-full',
    'Paused: Stube’s storage is full',
    needsPerson: true,
  ),

  /// The person's own storage on the server is full (507 with scope `account`).
  storageFullAccount(
    'storage-full-account',
    'Paused: your Stube storage is full',
    needsPerson: true,
  ),

  /// The household's storage is full (507 with scope `household`).
  storageFullHousehold(
    'storage-full-household',
    'Paused: your household’s Stube storage is full',
    needsPerson: true,
  ),

  /// The whole server's storage is full (507 with scope `instance`).
  storageFullInstance(
    'storage-full-instance',
    'Paused: Stube’s storage is full',
    needsPerson: true,
  ),

  /// The phone has too little free space to copy the next item, or cannot tell how much it has.
  waitingForSpace(
    'waiting-for-space',
    'Paused: your {device} is too full to send the next item. '
        'Free up space, then press “Back up now”.',
    needsPerson: true,
    shortMessage: 'Not enough free space on this {device}',
  ),

  /// The phone or iCloud could not hand out an item's bytes.
  waitingForOriginal(
    'waiting-for-original',
    'Some items could not be read from this {device} or iCloud, so they are not backed up yet. '
        'Press “Back up now” to try again.',
    needsPerson: true,
    shortMessage: 'Some items could not be read',
  ),

  /// Images are not read, because Android would hand them out without their location.
  waitingForLocation(
    'waiting-for-location',
    'Your photos wait until you allow access to their location: open '
        'Settings and allow Stube Photos to use your photos and their '
        'location. Then press “Back up now”.',
    needsPerson: true,
    shortMessage: 'Waits until you allow access to its location',
  ),

  /// One item's bytes were not handed out.
  unreadableOriginal(
    'unreadable-original',
    'Could not be read from this {device} or iCloud. Open it once in Photos, '
        'then press “Back up now”.',
    needsPerson: true,
  ),

  /// One item needs iCloud and there was no network.
  originalOffline(
    'original-offline',
    'It has to come from iCloud, and there was no connection. Connect to '
        'Wi-Fi, then press “Back up now”.',
    needsPerson: true,
  ),

  /// The phone had no room to prepare one item.
  originalPhoneFull(
    'original-phone-full',
    'Your {device} is too full to prepare it. Free up space, then press '
        '“Back up now”.',
    needsPerson: true,
  ),

  /// iCloud did not deliver one item.
  originalCloud(
    'original-icloud',
    'iCloud did not deliver it. Open it in Photos and wait until it has '
        'loaded, then press “Back up now”.',
    needsPerson: true,
  ),

  /// The edited version of one item was not handed out.
  originalEdit(
    'original-edit',
    'Its edited version could not be read. Check your internet connection, or '
        'open it in Photos and wait until it has loaded. Then press '
        '“Back up now”.',
    needsPerson: true,
  ),

  /// One item of a shared album could not be read; it is tried again after a wait.
  unreadableShared(
    'unreadable-shared',
    'Couldn’t be read from iCloud',
    needsPerson: false,
  ),

  /// The sign-in was rejected.
  signInRequired(
    'sign-in-required',
    'Sign in to continue backup',
    needsPerson: true,
  ),

  /// The server refused a freshly refreshed sign-in too. The next run tries again.
  signInRefused(
    'sign-in-refused',
    "The server didn't accept this {device}'s sign-in. Nothing is lost, and the "
        'next backup tries again. If this keeps happening, ask whoever runs your '
        'server to check its date and time. If those are right, sign out and '
        'sign in again.',
    needsPerson: true,
    shortMessage: "The server didn't accept this {device}'s sign-in",
  ),

  /// The phone no longer lets the app read the photo library.
  accessRequired(
    'no-library-access',
    'Allow access to your photos to continue backup',
    needsPerson: true,
  ),

  /// The folder the photos go to was deleted.
  folderMissing(
    'backup-folder-deleted',
    'The backup folder was deleted',
    needsPerson: true,
  ),

  /// The backup folder, or a folder above it, has a share or a public link. Nothing is sent
  /// into it. The words say what to do and make no promise about who can see what.
  folderShared(
    'backup-folder-shared',
    'Paused: the backup folder, or a folder above it, is shared. Remove the '
        'share in Files to continue. Nothing is sent until then.',
    needsPerson: true,
    shortMessage: 'Backup folder is shared',
  ),

  /// The app could not check whether the backup folder is shared, so it sends nothing.
  folderUnverified(
    'backup-folder-unverified',
    'Paused: Stube Photos could not check whether the backup folder is shared, so '
        'nothing is sent. It checks again on the next run. If this stays, '
        "check this account's access in Files.",
    needsPerson: true,
    shortMessage: 'Could not check the backup folder',
  ),

  /// A folder with the name of this phone's backup folder already exists, and the app never
  /// uses a folder it did not make.
  folderNameTaken(
    'folder-name-taken',
    "Paused: a folder with this {device}'s backup name already exists, and "
        'Stube Photos does not use a folder it did not make. Rename or move '
        'it in Files, then try again.',
    needsPerson: true,
    shortMessage: 'Backup folder name already exists',
  );

  const PhotosBackupHold(
    this.code,
    this._message, {
    required this.needsPerson,
    String? shortMessage,
  }) : _short = shortMessage;

  /// The stop reason a run reports for this hold.
  final String code;

  final String _message;
  final String? _short;

  /// What the person reads.
  String get message => messageOn(defaultTargetPlatform);

  /// [messageOn] without its "Paused:" or "Waiting:", for under a headline that says so.
  String reasonOn(
    TargetPlatform platform, {
    bool automatic = false,
    BackupWords words = const EnglishBackupWords(),
  }) {
    final said = messageOn(
      platform,
      automatic: automatic,
      words: words,
    ).replaceFirst(RegExp(r'^(Paused|Waiting|Angehalten|Wartet): '), '');
    return sentenceStart(said);
  }

  /// The short form for a row in the "Not backed up" list, where a long [message] repeated
  /// per item would bury the list. Most holds are short enough to be their own label.
  String get itemLabel => itemLabelOn(defaultTargetPlatform);

  /// [message] as [platform] reads it, with the device's name: only Apple's have an iCloud.
  /// With [automatic] the phone also backs up by itself, so a hold that a later run can end
  /// says so. [button] is what a reason tells the person to press.
  String messageOn(
    TargetPlatform platform, {
    bool automatic = false,
    BackupWords words = const EnglishBackupWords(),
    PhotosBackupButton button = PhotosBackupButton.backUpNow,
  }) => _naming(
    words.hold(
          this,
          device: deviceWord(platform),
          android: platform == TargetPlatform.android,
          automatic: automatic,
          press: button != PhotosBackupButton.none,
          short: false,
        ) ??
        _on(
          platform,
          (automatic ? _automatic : null) ??
              (button == PhotosBackupButton.none ? _unpressed : null) ??
              _message,
        ),
    button,
  );

  /// [itemLabel] as [platform] reads it; for [automatic] see [messageOn].
  String itemLabelOn(
    TargetPlatform platform, {
    bool automatic = false,
    BackupWords words = const EnglishBackupWords(),
    PhotosBackupButton button = PhotosBackupButton.backUpNow,
  }) => _naming(
    words.hold(
          this,
          device: deviceWord(platform),
          android: platform == TargetPlatform.android,
          automatic: automatic,
          press: button != PhotosBackupButton.none,
          short: true,
        ) ??
        _on(
          platform,
          _short ??
              (automatic ? _automatic : null) ??
              (button == PhotosBackupButton.none ? _unpressed : null) ??
              _message,
        ),
    button,
  );

  /// Whether it is a wait on one item itself, which "Try again" can be pressed for.
  bool get triesOneItem => const {
    originalCloud,
    originalEdit,
    originalOffline,
    unreadableOriginal,
    unreadableShared,
  }.contains(this);

  /// The words where there is no button to name; null where [message] names none.
  String? get _unpressed => switch (this) {
    serverStillBusy => 'Stube is busy, so some items are not backed up yet.',
    notStarted => 'Not backed up yet',
    stillWaiting => 'Still waiting',
    waitingForSpace =>
      'Paused: your {device} is too full to send the next item. '
          'Free up space.',
    waitingForOriginal => 'Some items could not be read from this {device} or iCloud, so they are not backed up yet.',
    waitingForLocation =>
      'Your photos wait until you allow access to their location: open '
          'Settings and allow Stube Photos to use your photos and their '
          'location.',
    unreadableOriginal =>
      'Could not be read from this {device} or iCloud. Open it once in Photos.',
    originalOffline =>
      'It has to come from iCloud, and there was no connection. Connect to '
          'Wi-Fi.',
    originalPhoneFull =>
      'Your {device} is too full to prepare it. Free up space.',
    originalCloud =>
      'iCloud did not deliver it. Open it in Photos and wait until it has '
          'loaded.',
    originalEdit =>
      'Its edited version could not be read. Check your internet connection, '
          'or open it in Photos and wait until it has loaded.',
    _ => null,
  };

  /// The words while the phone also backs up by itself; null where they are the same.
  String? get _automatic => switch (this) {
    notStarted => 'Goes with the next automatic backup',
    stillWaiting => 'Still waiting. The next automatic backup tries again.',
    serverStillBusy =>
      'Stube is busy, so some items are not backed up yet. '
          'The next automatic backup tries again.',
    waitingForOriginal =>
      'Some items could not be read from this {device} or iCloud, so they are not backed up yet. '
          'The next automatic backup tries again.',
    _ => null,
  };

  /// Whether the next automatic backup goes on with what this holds, without the person.
  bool get endsByItself => !needsPerson || _automatic != null;

  String _on(TargetPlatform platform, String words) {
    final named = words.replaceAll('{device}', deviceWord(platform));
    if (platform != TargetPlatform.android) return named;
    // Android has no iCloud, and calls its saving mode by another name.
    return this == batterySaver
        ? 'Paused: Battery Saver is on'
        : named
              .replaceFirst(' or iCloud', '')
              // On Android "Photos" could be read as ours.
              .replaceFirst(
                'Open it once in Photos',
                'Check that it opens on your ${deviceWord(platform)}',
              );
  }

  /// Whether nothing changes until the person does something. A hold that passes by itself
  /// (the network, the battery, the charger, a busy server) is only mentioned.
  final bool needsPerson;

  /// Whether this hold ends at a time the app knows (the server's wait, a full store's recheck),
  /// so the screen may say when it asks again.
  bool get hasNextTry => this == serverBusy || isStorageFull;

  /// Whether a storage level on the server is full.
  bool get isStorageFull =>
      this == storageFull ||
      this == storageFullAccount ||
      this == storageFullHousehold ||
      this == storageFullInstance;

  /// The hold for a run's stop reason [code], or null when the screen has no words for it.
  static PhotosBackupHold? fromCode(String code) {
    for (final hold in values) {
      if (hold.code == code) return hold;
    }
    return null;
  }
}

/// A press on "Back up now" that has not become a run yet, and why.
final class PhotosBackupStartWait {
  /// Waits for [hold], or with [ended] waited for it in vain.
  const PhotosBackupStartWait(this.hold, {this.ended = false});

  /// What the start waits for.
  final PhotosBackupHold hold;

  /// Whether the press is over, so that nothing starts by itself.
  final bool ended;
}

/// The one button the Backup screen puts first, if any.
enum PhotosBackupMainAction {
  /// "Back up now".
  backUp,

  /// The phone's settings, where the person allows what the backup waits for.
  allowInSettings,

  /// Signing in again, which only the person can do.
  signIn,

  /// Nothing: the app carries on by itself, or a press could not end the hold.
  none,
}

/// What the backup is doing.
enum PhotosBackupPhase {
  /// The backup has not finished looking at this phone's photos, so nothing is known about
  /// what is or is not backed up. Never "up to date".
  unknown,

  /// The backup's record could not be read. Nothing is known; the screen says so.
  unreadable,

  /// No run is going and no hold applies. That is not "up to date" by itself: failed or
  /// waiting items still count (see [PhotosBackupStatus.isClean]).
  idle,

  /// A run is sending items.
  backingUp,

  /// Items wait for a condition that passes by itself, named by the status's hold.
  waiting,

  /// The backup is stopped until something changes, named by the status's hold.
  paused,
}

/// How far the run in progress is.
final class PhotosBackupProgress {
  /// A run that has sent [doneItems] of [totalItems] ([totalItems] is null until the library was
  /// listed, so the total is not known). [doneBytes] of [totalBytes] are the
  /// sizes of the items made done and of all the run's items. [currentName] is the item under
  /// way and [currentBytesSent] of [currentBytesTotal] its bytes, when known.
  const PhotosBackupProgress({
    required this.doneItems,
    required this.totalItems,
    this.doneBytes = 0,
    this.totalBytes,
    this.currentName,
    this.currentId,
    this.nextIds = const [],
    this.savedIds = const [],
    this.startedAt,
    this.currentBytesSent,
    this.currentBytesTotal,
    this.endedItems = 0,
    this.failedItems = 0,
  });

  /// Those of [endedItems] that failed.
  final int failedItems;

  /// Items of this run that will not be sent in it: failed, unreadable, or never taken by the
  /// server.
  final int endedItems;

  /// Items still to go, or null while the total is not known.
  int? get leftItems => switch (totalItems) {
    final total? => max(0, total - doneItems - endedItems),
    null => null,
  };

  /// Items sent in this run, or found on the server already.
  final int doneItems;

  /// Items in this run, or null while the run has not listed the library yet or finds nothing to
  /// do.
  final int? totalItems;

  /// Bytes of the items made done in this run. An item under way adds nothing until it is done.
  final int doneBytes;

  /// Bytes of all items of this run, or null until the whole library has been read.
  final int? totalBytes;

  /// The file the run is sending now.
  final String? currentName;

  /// The library id of the current item, to ask the phone for its name.
  final String? currentId;

  /// The library ids of the items waiting next, newest first, at most four.
  final List<String> nextIds;

  /// The library ids of the items saved last, newest first, at most three.
  final List<String> savedIds;

  /// When the run started.
  final DateTime? startedAt;

  /// Bytes of the current item that are at the server.
  final int? currentBytesSent;

  /// Size of the current item.
  final int? currentBytesTotal;
}

/// An item that failed, with the reason the person reads.
final class PhotosBackupFailedItem {
  /// A failed item; [reason] is the problem's title.
  const PhotosBackupFailedItem({
    required this.id,
    required this.name,
    required this.reason,
  });

  /// A stable key for the row.
  final String id;

  /// The file's name.
  final String name;

  /// Why it failed, in words.
  final String reason;
}

/// A local item that is not backed up yet, and why.
final class PhotosBackupWaitingItem {
  /// An item waiting for [hold], until [retryAt] if that is known.
  const PhotosBackupWaitingItem({
    required this.id,
    required this.name,
    required this.hold,
    this.retryAt,
    this.detail,
    this.canLeaveOut = false,
    this.canUseOriginal = false,
  });

  /// Whether it failed often enough that the person may leave it out.
  final bool canLeaveOut;

  /// Whether they may also back up the original instead of the edit.
  final bool canUseOriginal;

  /// A stable key for the row.
  final String id;

  /// The file's name.
  final String name;

  /// What more there is to say of it, such as which half of a Live Photo is too large.
  final String? detail;

  /// What it waits for.
  final PhotosBackupHold hold;

  /// When the item may be sent again, for a wait the server asked for or the backoff set; null
  /// when it waits for nothing in time.
  final DateTime? retryAt;
}

/// Everything the backup screen shows, read once (mobile-apps 18.1).
///
/// A plain value: the caller builds it from the ledger, the run and the server and hands a new
/// one over whenever any of them change. It holds no business rule beyond what the screen needs
/// to stay honest.
final class PhotosBackupStatus {
  /// A status. [progress] is required while [phase] is backing up and [hold] while it is
  /// waiting or paused. [waitingCount] is how many items are not backed up; [waiting] is the
  /// part of them the caller lists, so a library of thousands is not listed whole.
  PhotosBackupStatus({
    required this.phase,
    this.progress,
    this.hold,
    this.holdEnded = false,
    this.lastRun,
    this.retryNotBefore,
    int? waitingCount,
    int? failedCount,
    this.waiting = const [],
    this.failed = const [],
    this.tooLargeCount = 0,
    this.tooLarge = const [],
    this.withoutEditCount = 0,
    this.withoutEdit = const [],
    this.leftOutCount = 0,
    this.leftOut = const [],
    this.retryingFailed = false,
    this.retryError = false,
    this.lastRunError = false,
    this.sentCount = 0,
    this.unreadSharedCount = 0,
    this.mixedUpCount = 0,
    this.savedCount,
    this.waitingPhotoCount,
    this.heldSince,
  }) : waitingCount = waitingCount ?? waiting.length,
       failedCount = failedCount ?? failed.length,
       assert(
         phase != PhotosBackupPhase.backingUp || progress != null,
         'a run in progress has progress',
       ),
       assert(
         (phase != PhotosBackupPhase.waiting &&
                 phase != PhotosBackupPhase.paused) ||
             hold != null,
         'a waiting or paused backup says why',
       ),
       assert(
         (waitingCount ?? waiting.length) >= waiting.length,
         'the listed items are part of the waiting ones',
       ),
       assert(
         (failedCount ?? failed.length) >= failed.length,
         'the listed failures are part of the failed ones',
       );

  /// What the backup is doing.
  final PhotosBackupPhase phase;

  /// The run in progress.
  final PhotosBackupProgress? progress;

  /// Why the backup waits or is paused.
  final PhotosBackupHold? hold;

  /// Whether the run that met [hold] has ended, so that nothing goes on by itself.
  final bool holdEnded;

  /// When the last run finished, or null if none has.
  final DateTime? lastRun;

  /// When the server's wait ends, for [PhotosBackupHold.serverBusy], from `Retry-After` or the
  /// backoff. Null when it is not known.
  final DateTime? retryNotBefore;

  /// Items that are not backed up yet.
  final int waitingCount;

  /// Items that failed; [failed] is the part of them the caller lists.
  final int failedCount;

  /// The waiting items the caller lists.
  final List<PhotosBackupWaitingItem> waiting;

  /// The failed items the caller lists.
  final List<PhotosBackupFailedItem> failed;

  /// Items whose original is backed up while the edit made on the phone is not.
  final int withoutEditCount;

  /// The newest of them.
  final List<({String id, String name})> withoutEdit;

  /// Items the server refused as too large. No retry sends them; they are among
  /// [waitingCount].
  final int tooLargeCount;

  /// The too-large items the caller lists; they are not in [waiting].
  final List<PhotosBackupWaitingItem> tooLarge;

  /// Items that will be backed up and are not yet: the ones to keep until they are.
  int get stillToSend => max(waitingCount - tooLargeCount - leftOutCount, 0);

  /// Items the person chose to leave out. They are among [waitingCount], as they are not
  /// backed up, and no run sends them.
  final int leftOutCount;

  /// The left-out items the caller lists; they are not in [waiting].
  final List<PhotosBackupWaitingItem> leftOut;

  /// Items whose bytes the system delivered and the app has not confirmed yet ("Sent,
  /// confirming"). They are not backed up: they stay in [waitingCount] until the offset and the
  /// Files link are confirmed.
  final int sentCount;

  /// Items of shared albums that could not be read from iCloud. They are not backed up and are
  /// among [waitingCount].
  final int unreadSharedCount;

  /// Those of [unreadSharedCount] for which the phone hands out another item's file; they are not
  /// in [waiting].
  final int mixedUpCount;

  /// Items the record holds as backed up; null when that is not known.
  final int? savedCount;

  /// The waiting items that are not videos; null when that is not known.
  final int? waitingPhotoCount;

  /// When the app saw the backup start to wait or pause; null when it did not see it.
  final DateTime? heldSince;

  /// Whether "Retry failed" was asked for and is being carried out.
  final bool retryingFailed;

  /// This status with the state of "Retry failed" replaced: [retrying] while it is carried out,
  /// [error] when it could not be.
  PhotosBackupStatus withRetryState({
    required bool retrying,
    bool error = false,
  }) => PhotosBackupStatus(
    phase: phase,
    progress: progress,
    hold: hold,
    holdEnded: holdEnded,
    lastRun: lastRun,
    retryNotBefore: retryNotBefore,
    waitingCount: waitingCount,
    failedCount: failedCount,
    waiting: waiting,
    failed: failed,
    withoutEditCount: withoutEditCount,
    withoutEdit: withoutEdit,
    tooLargeCount: tooLargeCount,
    tooLarge: tooLarge,
    leftOutCount: leftOutCount,
    leftOut: leftOut,
    retryingFailed: retrying,
    retryError: error,
    lastRunError: lastRunError,
    sentCount: sentCount,
    unreadSharedCount: unreadSharedCount,
    mixedUpCount: mixedUpCount,
    savedCount: savedCount,
    waitingPhotoCount: waitingPhotoCount,
    heldSince: heldSince,
  );

  /// This status as the run that is going, or that has just ended, makes it: [phase] with its
  /// [progress] or [hold], [waitingCount] if the run knows more waiting items than the ledger
  /// listed, and [lastRunError] when the run ended with an error. The rest is kept.
  PhotosBackupStatus withRun({
    required PhotosBackupPhase phase,
    PhotosBackupProgress? progress,
    PhotosBackupHold? hold,
    bool holdEnded = false,
    int? waitingCount,
    List<PhotosBackupWaitingItem>? waiting,
    bool lastRunError = false,
    DateTime? heldSince,
  }) => PhotosBackupStatus(
    phase: phase,
    progress: progress,
    hold: hold,
    holdEnded: holdEnded,
    lastRun: lastRun,
    retryNotBefore: phase == PhotosBackupPhase.paused ? retryNotBefore : null,
    waitingCount: waitingCount ?? this.waitingCount,
    failedCount: failedCount,
    waiting: waiting ?? this.waiting,
    failed: failed,
    withoutEditCount: withoutEditCount,
    withoutEdit: withoutEdit,
    tooLargeCount: tooLargeCount,
    tooLarge: tooLarge,
    leftOutCount: leftOutCount,
    leftOut: leftOut,
    retryingFailed: retryingFailed,
    retryError: retryError,
    lastRunError: lastRunError,
    sentCount: sentCount,
    unreadSharedCount: unreadSharedCount,
    mixedUpCount: mixedUpCount,
    savedCount: savedCount,
    waitingPhotoCount: waitingPhotoCount,
    heldSince: heldSince,
  );

  /// The button to put first, with [automatic] backup on or off.
  PhotosBackupMainAction mainAction({required bool automatic}) =>
      switch (hold) {
        PhotosBackupHold.accessRequired ||
        PhotosBackupHold.waitingForLocation =>
          PhotosBackupMainAction.allowInSettings,
        PhotosBackupHold.signInRequired => PhotosBackupMainAction.signIn,
        PhotosBackupHold.storageFull ||
        PhotosBackupHold.storageFullAccount ||
        PhotosBackupHold.storageFullHousehold ||
        PhotosBackupHold.storageFullInstance ||
        PhotosBackupHold.folderMissing ||
        PhotosBackupHold.folderShared ||
        PhotosBackupHold.folderNameTaken => PhotosBackupMainAction.none,
        final hold? when automatic && hold.endsByItself =>
          PhotosBackupMainAction.none,
        // Retry is the main button then, and no press sends what is too large.
        null
            when phase == PhotosBackupPhase.idle &&
                (failedCount > 0 ||
                    tooLargeCount + leftOutCount > 0 && stillToSend == 0) =>
          PhotosBackupMainAction.none,
        _ => PhotosBackupMainAction.backUp,
      };

  /// Whether the last run ended with an error of its own (not a hold the screen has words for).
  /// The ledger does not say so: it only knows the run did not finish.
  final bool lastRunError;

  /// Whether the last "Retry failed" could not be carried out.
  final bool retryError;

  /// Whether the backup can truthfully be called up to date: it is clean, and nothing is
  /// still to be confirmed or could not be read.
  bool get isAllConfirmed =>
      isClean && sentCount == 0 && unreadSharedCount == 0;

  /// Whether nothing is running or held, and no item failed or waits. See [isAllConfirmed]
  /// before calling anything backed up.
  bool get isClean =>
      phase == PhotosBackupPhase.idle &&
      failedCount == 0 &&
      waitingCount == 0 &&
      !lastRunError;
}

/// The app may not read the whole library, or cannot tell whether it may, so nothing may say
/// the phone is backed up. A screen is given none of these only for full access.
final class PhotosBackupSelection {
  /// A selection of [count] items, or of a number that could not be counted.
  const PhotosBackupSelection(this.count) : known = true;

  /// What may be read cannot be told, or nothing may.
  const PhotosBackupSelection.unknown() : count = null, known = false;

  /// How many items may be read, when counted.
  final int? count;

  /// Whether the person is known to have selected the items.
  final bool known;
}

/// What a set-up backup takes of the library.
final class PhotosBackupRange {
  /// Everything, unless said otherwise.
  const PhotosBackupRange({
    this.selectedAlbums = false,
    this.videosLeftOut = false,
  });

  /// Only the albums the person picked.
  final bool selectedAlbums;

  /// No videos.
  final bool videosLeftOut;
}
