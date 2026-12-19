import 'package:drift/drift.dart';
import 'package:drift/native.dart';
import 'package:photos/backup/backup_policy.dart';
import 'package:photos/import/import_queue.dart';

const ada = AccountScope(server: 'https://home.example', account: 'ada');
const grace = AccountScope(server: 'https://home.example', account: 'grace');
final t0 = DateTime.utc(2026, 3, 1);
const hash = 'af1349b9f5f9a1a6a0404dea36dcc9499bcb25c9adc112b7cc9a93cae41f3262';
const otherHash =
    '0e5751c026e543b2e8ab2eb06099daa1d1e5df47778f7787faab45cdf12fe3a8';

/// Keys `k0`, `k1`, … so a test can name the key it expects.
String Function() countingKeys() {
  var n = 0;
  return () => 'k${n++}';
}

Future<ImportQueue> openQueue({
  QueryExecutor? executor,
  AccountScope scope = ada,
  String Function()? newKey,
  SendConditionsReader? conditions,
}) => openQueueWith(
  executor: executor,
  scope: scope,
  newKey: newKey,
  conditions: conditions ?? allowing(scope),
);

/// A queue opened exactly as given: [conditions] null means no reader at all.
Future<ImportQueue> openQueueWith({
  QueryExecutor? executor,
  AccountScope scope = ada,
  String Function()? newKey,
  SendConditionsReader? conditions,
}) {
  driftRuntimeOptions.dontWarnAboutMultipleDatabases = true;
  return ImportQueue.open(
    executor ?? NativeDatabase.memory(),
    scope,
    newKey: newKey ?? countingKeys(),
    conditions: conditions,
  );
}

/// The explicit fake every test queue gets unless it says otherwise: unmetered
/// Wi-Fi, [scope]'s own session, household [household].
SendConditionsReader allowing(AccountScope scope, {String household = 'h1'}) =>
    () => SendConditions(
      network: const NetworkState(link: NetworkLink.wifi),
      session: scope,
      household: household,
    );

Future<void> batch(
  ImportQueue q, {
  String id = 'b1',
  String household = 'h1',
}) => q.createBatch(
  id: id,
  owner: q.scope,
  householdId: household,
  createdAt: t0,
);

Future<ImportItemRow> item(
  ImportQueue q, {
  String id = 'i1',
  String batchId = 'b1',
  String part = 'single',
  String? groupId,
}) => q.addItem(
  id: id,
  batchId: batchId,
  part: part,
  groupId: groupId,
  stagedName: '$id.bin',
  displayName: 'IMG_$id.jpg',
  mediaType: 'image/jpeg',
  size: 42,
);

Future<List<Map<String, Object?>>> select(ImportQueue q, String sql) async =>
    (await q.database.customSelect(sql).get()).map((r) => r.data).toList();
