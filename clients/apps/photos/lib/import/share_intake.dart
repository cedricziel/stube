import 'dart:async';
import 'dart:math';

import 'package:flutter/services.dart';

import 'import_queue.dart';
import 'share_eligibility.dart';
import 'staging_adoption.dart';
import 'staging_area.dart';

/// The channel the Android side answers on (photos-share-import 4.2b).
const String shareIntakeChannelName = 'dev.stube.photos/share_intake';

/// The share the platform holds as the active one. Nothing about its items is
/// known beyond how many there are: no URI was opened to say more.
final class NativeShare {
  /// The active share [shareId] with [itemCount] items it will copy,
  /// [leftOut] past the per-share cap and the [refused] ones the intent named
  /// but the platform does not take (`index`, `reason`).
  const NativeShare({
    required this.shareId,
    required this.itemCount,
    this.leftOut = 0,
    this.refused = const [],
  });

  /// The platform's id of the share, for the calls that follow.
  final int shareId;

  /// Items that can be copied.
  final int itemCount;

  /// Items past the cap.
  final int leftOut;

  /// Items the platform refused from the intent alone.
  final List<({int index, String reason})> refused;
}

/// What the provider says about one item; asked only once the share is
/// eligible.
final class NativeItemInfo {
  /// Item [index], shown as [displayName], of [mediaType], [size] bytes (a
  /// negative size is unknown).
  const NativeItemInfo({
    required this.index,
    required this.displayName,
    required this.mediaType,
    required this.size,
    this.leftOut,
  });

  /// Why the platform will not copy this item, or null when it will: `not_media` (it is not a
  /// photo or video) or `type_unknown` (the provider says nothing of its type, so nothing is
  /// claimed of it). The item is named to the person and never asked for.
  final String? leftOut;

  /// Position in the share.
  final int index;

  /// The name to show.
  final String displayName;

  /// `image/*` or `video/*`, as declared.
  final String mediaType;

  /// Declared size, negative when unknown.
  final int size;
}

/// What the platform answered for one item; a failed write is thrown as
/// [PlatformCopyFailed].
sealed class NativeCopy {
  const NativeCopy();
}

/// The file is at `<directory>/<name>`, [size] bytes.
final class NativeCopied extends NativeCopy {
  /// A finished copy.
  const NativeCopied(this.size);

  /// Bytes written.
  final int size;
}

/// The source could not be read; nothing of it is left.
final class NativeUnreadable extends NativeCopy {
  /// Unreadable for [cause] (`denied`, `missing`, `io`, or `busy` when too many
  /// opens are still blocked in the provider and a later try can work).
  const NativeUnreadable(this.cause);

  /// The cause.
  final String cause;
}

/// The real bytes did not fit the room given; nothing of it is left.
final class NativeBudgetStop extends NativeCopy {
  /// Stopped at [which] (`cap` or `no_space`).
  const NativeBudgetStop(this.which);

  /// The ledger that ran out.
  final String which;
}

/// The share ended while the item was copied; nothing of it is left.
final class NativeCancelled extends NativeCopy {
  /// The share ended.
  const NativeCancelled();
}

/// The platform did not take the request (a name or share it does not know):
/// a bug, not a bad file.
final class NativeRefused extends NativeCopy {
  /// Refused for [reason].
  const NativeRefused(this.reason);

  /// The platform's fixed reason.
  final String reason;
}

/// Something the platform tells Dart on its own.
sealed class ShareEvent {
  const ShareEvent();
}

/// A share arrived (a new intent) and is held: [share] is the active one.
final class ShareArrived extends ShareEvent {
  /// The active share after the arrival.
  const ShareArrived(this.share);

  /// The share.
  final NativeShare share;
}

/// An intent was not taken (nothing to share, too many shares or items).
final class ShareNotHeld extends ShareEvent {
  /// Refused for [reason].
  const ShareNotHeld(this.reason);

  /// The platform's fixed reason.
  final String reason;
}

/// [bytes] of item [index] of [shareId] are copied so far.
final class CopyProgress extends ShareEvent {
  /// Progress on one item.
  const CopyProgress(this.shareId, this.index, this.bytes);

  /// The share.
  final int shareId;

  /// The item.
  final int index;

  /// Bytes so far.
  final int bytes;
}

/// The platform side of the share intake. No call but [markEligible] gives the
/// platform the right to open the share's URIs, and no call carries a URI.
abstract interface class ShareIntakeBridge {
  /// What the platform tells on its own.
  Stream<ShareEvent> get events;

  /// The active share, or null; the platform opens nothing to say.
  Future<NativeShare?> activeShare();

  /// Says the share is eligible (the gate passed); returns how many items the
  /// platform may now open. Call it only after [ShareGate.check] passed.
  Future<int> markEligible(int shareId);

  /// The provider's view of each item; only after [markEligible].
  Future<List<NativeItemInfo>> describe(int shareId);

  /// Copies item [index] to `<directory>/<name>` within the room given.
  /// Throws [PlatformCopyFailed] when the device could not write it or remove
  /// a partial file.
  Future<NativeCopy> copyItem({
    required int shareId,
    required int index,
    required String directory,
    required String name,
    required int capRoom,
    required int spaceRoom,
    required int declaredSize,
  });

  /// Stops the copy of [shareId] without ending the share.
  Future<void> cancel(int shareId);

  /// Ends [shareId]: its permit is gone and the next waiting share is promoted.
  Future<void> finish(int shareId);

  /// Ends [shareId] like [finish], unless another engine is copying it: that share is the copier's
  /// to end. Says whether it ended it. A share whose copy was cancelled (its engine went away) is
  /// ended.
  Future<bool> release(int shareId);
}

/// [ShareIntakeBridge] over the platform channel.
final class MethodChannelShareIntake implements ShareIntakeBridge {
  /// The bridge on [channel] (the real one by default).
  MethodChannelShareIntake({MethodChannel? channel})
    : _channel = channel ?? const MethodChannel(shareIntakeChannelName) {
    _channel.setMethodCallHandler(_onCall);
  }

  final MethodChannel _channel;
  final StreamController<ShareEvent> _events = StreamController.broadcast();

  @override
  Stream<ShareEvent> get events => _events.stream;

  Future<Object?> _onCall(MethodCall call) async {
    final args = call.arguments is Map
        ? Map<Object?, Object?>.from(call.arguments as Map)
        : const <Object?, Object?>{};
    switch (call.method) {
      case 'shareArrived':
        _events.add(ShareArrived(_share(args)));
      case 'shareRefused':
        _events.add(ShareNotHeld(args['reason'] as String? ?? 'unknown'));
      case 'progress':
        _events.add(
          CopyProgress(
            (args['shareId'] as num).toInt(),
            (args['index'] as num).toInt(),
            (args['bytes'] as num).toInt(),
          ),
        );
    }
    return null;
  }

  static NativeShare _share(Map<Object?, Object?> map) => NativeShare(
    shareId: (map['shareId'] as num).toInt(),
    itemCount: (map['itemCount'] as num).toInt(),
    leftOut: (map['leftOut'] as num?)?.toInt() ?? 0,
    refused: [
      for (final r in (map['refused'] as List?) ?? const [])
        (
          index: ((r as Map)['index'] as num).toInt(),
          reason: r['reason'] as String,
        ),
    ],
  );

  @override
  Future<NativeShare?> activeShare() async {
    final map = await _channel.invokeMapMethod<Object?, Object?>('activeShare');
    return map == null ? null : _share(map);
  }

  @override
  Future<int> markEligible(int shareId) async =>
      (await _channel.invokeMethod<num>('markEligible', {
        'shareId': shareId,
      }))!.toInt();

  @override
  Future<List<NativeItemInfo>> describe(int shareId) async {
    final list = await _channel.invokeListMethod<Map<Object?, Object?>>(
      'describe',
      {'shareId': shareId},
    );
    return [
      for (final m in list ?? const <Map<Object?, Object?>>[])
        NativeItemInfo(
          index: (m['index'] as num).toInt(),
          displayName: m['displayName'] as String,
          mediaType: m['mediaType'] as String,
          size: (m['size'] as num).toInt(),
          leftOut: m['leftOut'] as String?,
        ),
    ];
  }

  @override
  Future<NativeCopy> copyItem({
    required int shareId,
    required int index,
    required String directory,
    required String name,
    required int capRoom,
    required int spaceRoom,
    required int declaredSize,
  }) async {
    final Map<Object?, Object?>? answer;
    try {
      answer = await _channel.invokeMapMethod<Object?, Object?>('copyItem', {
        'shareId': shareId,
        'index': index,
        'directory': directory,
        'name': name,
        'capRoom': capRoom,
        'spaceRoom': spaceRoom,
        'declaredSize': declaredSize,
      });
    } on PlatformException catch (e) {
      final details = e.details;
      final retained = details is Map ? details['retainedBytes'] : null;
      throw PlatformCopyFailed(
        e.code,
        retainedBytes: retained is num && retained.isFinite && retained > 0
            ? retained.toInt()
            : 0,
      );
    }
    switch (answer?['outcome']) {
      case 'copied':
        return NativeCopied((answer!['size'] as num).toInt());
      case 'unreadable':
        return NativeUnreadable(answer!['cause'] as String);
      case 'budget':
        return NativeBudgetStop(answer!['which'] as String);
      case 'cancelled':
        return const NativeCancelled();
      case 'refused':
        return NativeRefused(answer!['reason'] as String);
    }
    throw const PlatformCopyFailed('bad_answer');
  }

  @override
  Future<void> cancel(int shareId) =>
      _channel.invokeMethod<void>('cancel', {'shareId': shareId});

  @override
  Future<void> finish(int shareId) =>
      _channel.invokeMethod<void>('finish', {'shareId': shareId});

  @override
  Future<bool> release(int shareId) async =>
      await _channel.invokeMethod<bool>('release', {'shareId': shareId}) ??
      true;
}

/// What the person's decision came to.
final class IntakeDecision {
  /// [confirmed] says whether the batch was confirmed; [adoption] is what the
  /// app did with it when it was.
  const IntakeDecision(this.confirmed, this.adoption);

  /// The confirmation check's answer.
  final ConfirmOutcome confirmed;

  /// Adoption into the queue, or null when nothing was confirmed.
  final Adoption? adoption;
}

/// A share the platform holds, taken into staging and handed to the import
/// queue by the rules of D14: the gate decides first, the platform opens
/// nothing before it said yes, and Dart owns the batch, the manifest and every
/// byte count.
///
/// The sheet that asks the person is not hosted yet (4.3): this is the logic
/// behind it.
final class ShareIntake {
  /// An intake over [gate] and [bridge]; [newBatchId] makes a batch id.
  ShareIntake({
    required this.gate,
    required this.bridge,
    String Function()? newBatchId,
  }) : _newBatchId = newBatchId ?? _randomBatchId;

  /// The eligibility gate of this generation of the account.
  final ShareGate gate;

  /// The platform.
  final ShareIntakeBridge bridge;
  final String Function() _newBatchId;

  static String _randomBatchId() {
    final random = Random.secure();
    final bits = List.generate(
      8,
      (_) => random.nextInt(256).toRadixString(16).padLeft(2, '0'),
    ).join();
    return 'share-$bits';
  }

  /// Whether a share can be taken now: asks the gate and nothing else; no
  /// platform call is made.
  Future<Eligibility> check() => gate.check();

  /// Stages [share] for [account] at [generation] (what [check] answered and
  /// the person picked). The share is finished on the platform whatever
  /// happens, so a waiting one is promoted and no URI stays openable.
  ///
  /// The gate says yes before the platform is told the share is eligible; the
  /// provider's metadata is read after that; each item is copied one call at a
  /// time under the staging area's ledgers. A platform that fails is
  /// [Ineligible.unavailable] with nothing staged. [onProgress] is told how many of the items are
  /// ready, once the platform has named them and after each copy.
  Future<StageOutcome> stage(
    NativeShare share,
    EligibleAccount account,
    int generation, {
    void Function(int ready, int total)? onProgress,
  }) async {
    try {
      final eligibility = await gate.check();
      if (eligibility is NotEligible) return StageRefused(eligibility.reason);
      final StageOutcome? early = _unsuitable(
        eligibility as Eligible,
        account,
        generation,
      );
      if (early != null) return early;
      await bridge.markEligible(share.shareId);
      // The permit took time: the account may have signed out or the share
      // ended meanwhile, and then nothing more is asked of the platform.
      final stale = await gate.stillEligible(account, generation);
      if (stale != null) return stale;
      final infos = await bridge.describe(share.shareId);
      final items = [
        for (final info in infos)
          if (info.leftOut == null)
            PlatformItem(
              id: 's${info.index}',
              displayName: info.displayName,
              mediaType: info.mediaType,
              part: 'single',
              size: info.size,
            ),
      ];
      // The items whose provider went silent while they were copied (design D15).
      final slow = <String>{};
      var ready = 0;
      onProgress?.call(0, items.length);
      final staged = await gate.stageNative(
        _newBatchId(),
        account,
        generation,
        items,
        (call) async {
          final copied = await _copy(share.shareId, call, slow);
          onProgress?.call(++ready, items.length);
          return copied;
        },
      );
      if (staged is! Staged) return staged;
      final names = {for (final item in items) item.id: item.displayName};
      final named = {
        for (final info in infos)
          if (info.leftOut != null) info.index,
      };
      List<String> refusedFor(StagingRefusal reason) => [
        for (final e in staged.result.refused.entries)
          if (e.value == reason && !slow.contains(e.key))
            names[e.key] ?? _unnamed,
      ];
      // In the order of the share: the items copied too slowly are named, those whose name was
      // never answered are not.
      final tooSlow = <(int, String)>[
        for (final id in slow)
          (int.parse(id.substring(1)), names[id] ?? _unnamed),
        for (final info in infos)
          if (info.leftOut == 'timeout') (info.index, _unnamed),
      ]..sort((a, b) => a.$1.compareTo(b.$1));
      return Staged(
        staged.share,
        unsupported: _named(infos, 'not_media'),
        unidentified: _named(infos, 'type_unknown'),
        unreadable: [
          ...refusedFor(StagingRefusal.unreadable),
          // The intent alone refused these (no address, not a content address, no type). A
          // repeated item is the same item, not a loss, and one the provider named (a PDF the
          // sender declared as one) is already told by its name.
          for (final r in share.refused)
            if (r.reason != 'duplicate' && !named.contains(r.index)) _unnamed,
        ],
        tooSlow: [for (final t in tooSlow) t.$2],
        noSpace: refusedFor(StagingRefusal.noSpace),
        overSize: refusedFor(StagingRefusal.cap),
        pastCap: share.leftOut,
      );
    } on PlatformCopyFailed {
      return const StageRefused(Ineligible.unavailable);
    } on PlatformException catch (e) {
      return _platformRefusal(e.code);
    } on MissingPluginException {
      return const StageRefused(Ineligible.unavailable);
    } on Object {
      await _quietly(() => bridge.cancel(share.shareId));
      rethrow;
    } finally {
      await _quietly(() => bridge.finish(share.shareId));
    }
  }

  static const _unnamed = 'Unnamed item';

  // The names of the items the platform left out for [reason], in the order of the share.
  static List<String> _named(List<NativeItemInfo> infos, String reason) => [
    for (final info in infos)
      if (info.leftOut == reason) info.displayName,
  ];

  // A platform that says no is an outcome, not an exception: the share is gone
  // (cancelled, not active, unknown, no permit) or the platform cannot say now.
  static StageRefused _platformRefusal(String code) =>
      StageRefused(switch (code) {
        'cancelled' ||
        'not_active' ||
        'unknown_share' ||
        'not_eligible' => Ineligible.shareEnded,
        _ => Ineligible.unavailable,
      }, platformCode: code);

  StageOutcome? _unsuitable(
    Eligible ok,
    EligibleAccount account,
    int generation,
  ) {
    if (ok.generation != generation) {
      return const StageRefused(Ineligible.generationChanged);
    }
    if (!ok.accounts.contains(account)) {
      return const StageRefused(Ineligible.noAccount);
    }
    return null;
  }

  Future<PlatformCopy> _copy(
    int shareId,
    PlatformCall call,
    Set<String> slow,
  ) async {
    final index = int.parse(call.item.id.substring(1));
    final heartbeat = _Heartbeat(call.touchLease);
    final beats = bridge.events.listen((event) {
      if (event is CopyProgress && event.shareId == shareId) heartbeat.beat();
    });
    try {
      final answer = await bridge.copyItem(
        shareId: shareId,
        index: index,
        directory: call.directory.path,
        name: call.item.id,
        capRoom: call.capRoom,
        spaceRoom: call.spaceRoom,
        declaredSize: call.item.size,
      );
      switch (answer) {
        case NativeCopied(:final size):
          return PlatformCopied(size);
        case NativeUnreadable(:final cause):
          // No place free for the open is the same to the person as a provider that is slow.
          if (cause == 'timeout' || cause == 'busy') slow.add(call.item.id);
          return const PlatformSkipped(StagingRefusal.unreadable);
        case NativeBudgetStop(:final which):
          return PlatformSkipped(
            which == 'no_space' ? StagingRefusal.noSpace : StagingRefusal.cap,
          );
        case NativeCancelled():
          return const PlatformCancelled();
        case NativeRefused(:final reason):
          throw PlatformCopyFailed('refused_$reason');
      }
    } finally {
      // No new event, then the last lease write ended: nothing of this copy
      // writes once it returned or threw, so the final lease write, a
      // cancellation and the deletion of the batch never race one.
      await beats.cancel();
      await heartbeat.drain();
    }
  }

  /// Confirms the staged [share] and hands it to the queue (D12, D14): the
  /// gate checks again, confirms, and adopts into [ShareGate.queue].
  Future<IntakeDecision> confirm(
    StagedShare share, {
    ConfirmedChoices? choices,
  }) async {
    final confirmed = await gate.confirm(share, choices: choices);
    final queue = gate.queue;
    if (confirmed is! Confirmed || queue == null) {
      return IntakeDecision(confirmed, null);
    }
    return IntakeDecision(confirmed, await gate.adopt(share.batchId, queue));
  }

  /// Adopts what a restart found confirmed and not yet adopted into [queue]:
  /// a confirmed batch is on disk, so the hand-off survives the process.
  Future<Map<String, Adoption>> resume(ImportQueue queue) async {
    final result = <String, Adoption>{};
    for (final pending in await gate.area.pendingAdoption()) {
      result[pending.batchId] = await gate.adopt(pending.batchId, queue);
    }
    return result;
  }

  Future<void> _quietly(Future<void> Function() body) async {
    try {
      await body();
    } on Object {
      // Best effort: the share is over either way.
    }
  }
}

/// Keeps a batch's lease alive from a copy's progress events: at most one lease
/// write at a time, however fast the events come, and the events that arrive
/// while one runs are one follow-up (never a queue).
///
/// A failing lease write is dropped, as it always was: the heartbeat is best
/// effort, and the copy's own final lease write, which is awaited and not
/// dropped, still reports a batch that is gone. [drain] lets the write in
/// flight and the follow-up end and takes no more events; it never throws, so a
/// heartbeat can never mask the copy's own result or error.
final class _Heartbeat {
  _Heartbeat(this._touch);

  final Future<void> Function() _touch;
  bool _busy = false;
  bool _again = false;
  bool _stopped = false;
  Future<void> _running = Future<void>.value();

  void beat() {
    if (_stopped) return;
    if (_busy) {
      _again = true;
      return;
    }
    _busy = true;
    _running = _run();
  }

  Future<void> _run() async {
    try {
      do {
        _again = false;
        try {
          await _touch();
        } on Object {
          // Best effort: see the class.
        }
      } while (_again);
    } finally {
      _busy = false;
    }
  }

  Future<void> drain() {
    _stopped = true;
    return _running;
  }
}
