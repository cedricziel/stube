/// The one way backup counts: an item is one photo or video of the library (the ledger's
/// `localId`). A Live Photo's still and video, and a RAW+JPEG pair, are parts of one item, and
/// the item stands as its worst part does.
library;

import 'package:drift/drift.dart';

import 'ledger_database.dart';

/// Where a part, and so an item, stands; a later value is worse.
enum PartState {
  /// On Stube.
  backedUp,

  /// Left out for a reason other than its size.
  leftOut,

  /// Larger than Stube takes.
  tooLarge,

  /// Still to be sent or confirmed.
  waiting,

  /// Failed until the person retries.
  failed,
}

/// Where [row] stands. With videos off a Live Photo's video that was not sent is left out by
/// the person's choice, and says nothing against its photo.
PartState partState(AssetRow row, {required bool includeVideos}) {
  if (row.status == 'done' ||
      !includeVideos && row.resource == 'paired_video') {
    return PartState.backedUp;
  }
  return switch (row.status) {
    'failed' => PartState.failed,
    'skipped' =>
      row.lastProblem == 'payload-too-large'
          ? PartState.tooLarge
          : PartState.leftOut,
    _ => PartState.waiting,
  };
}

// What was left out and is gone from the library counts nowhere.
const _present = "last_problem IS NOT 'left-out-away'";

/// [partState] of the row in SQL: the state's index.
String _rank(bool includeVideos) =>
    'CASE WHEN status = \'done\' '
    '${includeVideos ? '' : 'OR resource = \'paired_video\' '}'
    'THEN 0 '
    'WHEN status = \'failed\' THEN ${PartState.failed.index} '
    'WHEN status <> \'skipped\' THEN ${PartState.waiting.index} '
    'WHEN last_problem = \'payload-too-large\' THEN ${PartState.tooLarge.index} '
    'ELSE ${PartState.leftOut.index} END';

/// Reads of the items of one device.
extension LibraryItems on LedgerDatabase {
  /// How many items of [deviceId] stand in each state.
  Future<Map<PartState, int>> countItems(
    String deviceId, {
    required bool includeVideos,
  }) async {
    final rows = await customSelect(
      'SELECT worst, COUNT(*) AS n FROM ('
      'SELECT MAX(${_rank(includeVideos)}) AS worst FROM asset '
      'WHERE device_id = ?1 AND $_present GROUP BY local_id) GROUP BY worst',
      variables: [Variable.withString(deviceId)],
    ).get();
    return {
      for (final row in rows)
        PartState.values[row.read<int>('worst')]: row.read<int>('n'),
    };
  }

  /// How many of the waiting items are videos; a Live Photo counts as its photo.
  Future<int> countWaitingVideos(
    String deviceId, {
    required bool includeVideos,
  }) async {
    final row = await customSelect(
      'SELECT COUNT(*) AS n FROM ('
      'SELECT local_id FROM asset WHERE device_id = ?1 AND $_present '
      'GROUP BY local_id HAVING MAX(${_rank(includeVideos)}) = '
      '${PartState.waiting.index} AND MAX(resource = \'video\') = 1)',
      variables: [Variable.withString(deviceId)],
    ).getSingle();
    return row.read<int>('n');
  }

  /// The newest [limit] items of [deviceId] that stand in one of [states], by library id.
  Future<List<String>> newestItems(
    String deviceId,
    Set<PartState> states, {
    required int limit,
    required bool includeVideos,
  }) async {
    final rows = await customSelect(
      'SELECT local_id FROM asset WHERE device_id = ?1 AND $_present '
      'GROUP BY local_id '
      'HAVING MAX(${_rank(includeVideos)}) IN '
      '(${states.map((s) => s.index).join(', ')}) '
      'ORDER BY MAX(COALESCE(taken_at, modified_at)) DESC, local_id LIMIT ?2',
      variables: [Variable.withString(deviceId), Variable.withInt(limit)],
    ).get();
    return [for (final row in rows) row.read<String>('local_id')];
  }

  /// Every part of the items [localIds] of [deviceId], by library id, the still first.
  Future<Map<String, List<AssetRow>>> itemParts(
    String deviceId,
    Iterable<String> localIds,
  ) async {
    const order = ['photo', 'video', 'paired_video', 'alternate'];
    final ids = localIds.toList();
    final parts = <String, List<AssetRow>>{};
    // A statement takes a limited number of values.
    for (var from = 0; from < ids.length; from += 500) {
      final chunk = ids.skip(from).take(500);
      final rows =
          await (select(assets)..where(
                (a) => a.deviceId.equals(deviceId) & a.localId.isIn(chunk),
              ))
              .get();
      for (final row in rows) {
        (parts[row.localId] ??= []).add(row);
      }
    }
    for (final rows in parts.values) {
      rows.sort(
        (a, b) =>
            order.indexOf(a.resource).compareTo(order.indexOf(b.resource)),
      );
    }
    return parts;
  }

  /// The items of [deviceId] that only wait to be confirmed: every part that is not backed up
  /// is among the [delivered] ones.
  Future<int> countDelivered(
    String deviceId,
    Set<({String localId, String resource})> delivered, {
    required bool includeVideos,
  }) async {
    final parts = await itemParts(deviceId, {
      for (final key in delivered) key.localId,
    });
    return parts.values.where((rows) {
      final open = [
        for (final row in rows)
          if (partState(row, includeVideos: includeVideos) case final state
              when state != PartState.backedUp)
            (row, state),
      ];
      return open.any((part) => part.$2 == PartState.waiting) &&
          open.every(
            (part) =>
                part.$2.index <= PartState.waiting.index &&
                (part.$2 != PartState.waiting ||
                    delivered.contains((
                      localId: part.$1.localId,
                      resource: part.$1.resource,
                    ))),
          );
    }).length;
  }
}
