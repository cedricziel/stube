import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:general/mac_snapshot.dart';
import 'package:stube_core/reviewed_edit.dart';

void main() {
  final messenger =
      TestWidgetsFlutterBinding.ensureInitialized().defaultBinaryMessenger;
  const channel = MethodChannel('dev.stube.general/offline');
  const folder = 'stube:files:folder:00000000-0000-4000-8000-000000000001';
  const name = 'Café.txt';
  late String entry, identity;
  setUp(() {
    entry = name;
    identity = '1:2:3';
    messenger.setMockMethodCallHandler(channel, (call) async {
      expect(call.method, 'reviewSnapshot');
      expect(call.arguments, {
        'scope': 'scope',
        'folder': folder,
        'destination': 'Stube-Test',
        'identity': '1:2',
        'name': name,
      });
      return {
        'name': entry,
        'identity': identity,
        'bytes': Uint8List.fromList([42]),
      };
    });
  });
  tearDown(() => messenger.setMockMethodCallHandler(channel, null));
  Future<LocalEdit?> read() => readMacSnapshot(
    scope: 'scope',
    folder: folder,
    destination: 'Stube-Test',
    directoryIdentity: '1:2',
    name: name,
  );
  test('same_bytes_do_not_hide_atomic_replacement', () async {
    final first = await read();
    identity = '1:4:5';
    final next = await read();
    expect(next!.bytes, first!.bytes);
    expect(next.identity, isNot(first.identity));
  });
  test('case_and_unicode_aliases_are_unavailable', () async {
    for (entry in ['café.txt', 'Cafe\u0301.txt']) {
      expect(await read(), isNull);
    }
  });
}
