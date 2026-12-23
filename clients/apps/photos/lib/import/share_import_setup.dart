import 'dart:io';

import 'package:flutter/foundation.dart' show TargetPlatform;
import 'package:stube_core/stube_core.dart' show AccountSession;

import '../backup/backup_policy.dart' show DeviceConditions;
import 'import_session.dart' show OpenImportWriter;
import 'inbox_takeover.dart' show ShareInboxOf, shareInboxOnDevice;
import 'share_intake.dart'
    show
        MethodChannelShareIntake,
        NativeCopy,
        NativeItemInfo,
        NativeShare,
        ShareEvent,
        ShareIntakeBridge;
import 'staging_area.dart' show StagingBounds;

/// What arms the share intake of the app (photos-share-import 4.2 and 4.3).
///
/// Without a setup nothing here is constructed, no platform channel is listened to and no queue
/// file or staging folder is made: that is how every test and every platform that is not armed
/// runs. The shipped app is armed by [shareImportFor].
final class ShareImportSetup {
  /// A setup over [bridge]; every other part defaults to the platform's own.
  const ShareImportSetup({
    required this.bridge,
    required this.photosModuleOn,
    this.inbox,
    this.conditions,
    this.freeSpace,
    this.openWriter,
    this.clock,
    this.bounds = const StagingBounds(),
    this.stopWait = const Duration(seconds: 5),
    this.watchEvery = const Duration(seconds: 1),
    this.newBatchId,
    this.holdEvery = const Duration(seconds: 3),
    this.holdRetries = 5,
    this.prepareAfter = const Duration(milliseconds: 500),
    this.settleAfterSwap = const Duration(milliseconds: 500),
    this.resumeEvery = const Duration(seconds: 5),
    this.resumeRetries = 12,
  });

  /// The platform's share intake.
  final ShareIntakeBridge bridge;

  /// Whether the Photos module is on for [AccountSession]'s server and
  /// household now. The share is refused when this says no, and there is no
  /// default: discovery carries no per-session module flag, and a module no
  /// one can vouch for is off.
  final bool Function(AccountSession session) photosModuleOn;

  /// Where the iPhone Share extension keeps what the person confirmed; null where there is none
  /// (task 5.4).
  final ShareInboxOf? inbox;

  /// The phone's network and battery now; the device channel when null.
  final Future<DeviceConditions> Function()? conditions;

  /// Free bytes on the volume of a directory; the staging-space channel when
  /// null.
  final Future<int> Function(Directory directory)? freeSpace;

  /// Opens the writable queue; the file-backed one when null.
  final OpenImportWriter? openWriter;

  /// A monotonic clock the age of a device reading is measured on; a
  /// stopwatch when null.
  final Duration Function()? clock;

  /// What one share may stage: items, bytes, free-space floor.
  final StagingBounds bounds;

  /// How long the end of a session waits for the runs that are going on before it closes the
  /// queue under them.
  final Duration stopWait;

  /// How often a run looks at its own state.
  final Duration watchEvery;

  /// Makes a batch id; random when null.
  final String Function()? newBatchId;

  /// How long a share waits between two looks while another engine owns its account, and how many
  /// times it is looked at again before it is ended (see `ShareFlow`).
  final Duration holdEvery;

  /// See [holdEvery].
  final int holdRetries;

  /// How long a share may be read from its providers before the preparing screen shows (design D15).
  final Duration prepareAfter;

  /// How long Add stays off on the sheet that replaced the preparing view.
  final Duration settleAfterSwap;

  /// How long the cold-start resume of confirmed work waits between two tries while another engine
  /// owns the account, and how many times it tries again before it gives up until the app next
  /// returns to the front.
  final Duration resumeEvery;

  /// See [resumeEvery].
  final int resumeRetries;
}

/// What the shipped app arms on [platform]: on Android the share intake over its platform channel,
/// on iOS the import over the App Group inbox of the Share extension (the extension does the
/// copying, so the app has no intake of its own), each with the Photos module on for a session
/// only when its server lists the module (an unknown or missing module is off, and the answer is
/// asked per session, so it follows the session that is shown). Every other platform is not armed.
ShareImportSetup? shareImportFor(TargetPlatform platform) => switch (platform) {
  TargetPlatform.android => ShareImportSetup(
    bridge: MethodChannelShareIntake(),
    photosModuleOn: (session) => session.server.info.hasModule('photos'),
  ),
  TargetPlatform.iOS => ShareImportSetup(
    bridge: const NoShareIntake(),
    photosModuleOn: (session) => session.server.info.hasModule('photos'),
    inbox: shareInboxOnDevice(),
  ),
  _ => null,
};

/// The intake of a platform whose shares are copied by someone else (the iPhone Share extension):
/// it holds no share and starts no copy.
final class NoShareIntake implements ShareIntakeBridge {
  /// The intake that holds nothing.
  const NoShareIntake();

  @override
  Stream<ShareEvent> get events => const Stream<ShareEvent>.empty();

  @override
  Future<NativeShare?> activeShare() async => null;

  @override
  Future<int> markEligible(int shareId) async => 0;

  @override
  Future<List<NativeItemInfo>> describe(int shareId) async => const [];

  @override
  Future<NativeCopy> copyItem({
    required int shareId,
    required int index,
    required String directory,
    required String name,
    required int capRoom,
    required int spaceRoom,
    required int declaredSize,
  }) => throw UnsupportedError('this platform holds no share to copy');

  @override
  Future<void> cancel(int shareId) async {}

  @override
  Future<void> finish(int shareId) async {}

  @override
  Future<bool> release(int shareId) async => true;
}
