/// Why the backup is not sending, or why one item is not backed up yet.
///
/// The words are the ones the person reads; the engine decides which hold applies, this file
/// only names them.
enum PhotosBackupHold {
  /// Only unmetered Wi-Fi may be used and the phone is not on one.
  waitingForWifi('Waiting for Wi-Fi', needsPerson: false),

  /// There is no network.
  offline('Waiting for a network connection', needsPerson: false),

  /// Mobile data while roaming, which never uploads.
  roaming('Paused while roaming', needsPerson: false),

  /// Battery saver or Low Power Mode is on.
  batterySaver('Paused: battery saver', needsPerson: false),

  /// The person asked to back up only while charging.
  waitingForCharger('Waiting for the charger', needsPerson: false),

  /// The server said a storage level is full.
  storageFull('Paused: the storage on the server is full', needsPerson: true),

  /// The sign-in was rejected.
  signInRequired('Sign in to continue backup', needsPerson: true),

  /// The phone no longer lets the app read the photo library.
  accessRequired(
    'Allow access to your photos to continue backup',
    needsPerson: true,
  ),

  /// The folder the photos go to was deleted.
  folderMissing('The backup folder was deleted', needsPerson: true);

  const PhotosBackupHold(this.message, {required this.needsPerson});

  /// What the person reads.
  final String message;

  /// Whether nothing changes until the person does something. A hold that passes by itself
  /// (the network, the battery, the charger) is only mentioned.
  final bool needsPerson;
}

/// What the backup is doing.
enum PhotosBackupPhase {
  /// Everything that should be backed up is.
  upToDate,

  /// A run is sending items.
  backingUp,

  /// Items wait for a condition that passes by itself, named by the status's hold.
  waiting,

  /// The backup is stopped until something changes, named by the status's hold.
  paused,
}

/// How far the run in progress is.
final class PhotosBackupProgress {
  /// A run that has sent [doneItems] of [totalItems]. [currentName] is the item under way and
  /// [currentBytesSent] of [currentBytesTotal] its bytes, when known.
  const PhotosBackupProgress({
    required this.doneItems,
    required this.totalItems,
    this.currentName,
    this.currentBytesSent,
    this.currentBytesTotal,
  });

  /// Items sent in this run.
  final int doneItems;

  /// Items in this run.
  final int totalItems;

  /// The file the run is sending now.
  final String? currentName;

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
  /// An item waiting for [hold].
  const PhotosBackupWaitingItem({
    required this.id,
    required this.name,
    required this.hold,
  });

  /// A stable key for the row.
  final String id;

  /// The file's name.
  final String name;

  /// What it waits for.
  final PhotosBackupHold hold;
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
    this.lastRun,
    int? waitingCount,
    this.waiting = const [],
    this.failed = const [],
    this.serverProcessing = 0,
    this.retryingFailed = false,
  }) : waitingCount = waitingCount ?? waiting.length,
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
       );

  /// What the backup is doing.
  final PhotosBackupPhase phase;

  /// The run in progress.
  final PhotosBackupProgress? progress;

  /// Why the backup waits or is paused.
  final PhotosBackupHold? hold;

  /// When the last run finished, or null if none has.
  final DateTime? lastRun;

  /// Items that are not backed up yet.
  final int waitingCount;

  /// The waiting items the caller lists.
  final List<PhotosBackupWaitingItem> waiting;

  /// Items that failed.
  final List<PhotosBackupFailedItem> failed;

  /// Items the server has and is still processing (`GET /api/photos/v1/status`).
  final int serverProcessing;

  /// Whether "Retry failed" was asked for and is being carried out.
  final bool retryingFailed;
}
