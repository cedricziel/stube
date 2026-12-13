import 'dart:convert';
import 'dart:io';

import 'package:stube_core/stube_core.dart';
import 'package:test/test.dart';

Server _server(String origin, {String name = 'Home'}) => Server(
  origin: Uri.parse(origin),
  info: ServerInfo(name: name, version: '1.0.0', modules: const {}),
);

void main() {
  late Directory temp;

  setUp(() async {
    temp = await Directory.systemTemp.createTemp('stube-storage-test');
  });

  tearDown(() async {
    await temp.delete(recursive: true);
  });

  test('file_server_storage_roundtrip', () async {
    final file = File('${temp.path}/nested/servers.json');
    final storage = FileServerStorage(file);

    expect(await storage.load(), isEmpty);

    await storage.save([_server('https://a.example.test')]);
    final loaded = await FileServerStorage(file).load();
    expect(loaded.map((s) => s.origin.toString()), ['https://a.example.test']);
    expect(loaded.single.info.name, 'Home');

    // Replacing swaps the whole list and leaves no temp file behind.
    await storage.save([
      _server('https://b.example.test', name: 'Cabin'),
      _server('https://a.example.test'),
    ]);
    final replaced = await storage.load();
    expect(replaced.map((s) => s.origin.toString()), [
      'https://b.example.test',
      'https://a.example.test',
    ]);
    expect(file.parent.listSync().map((e) => e.path), [file.path]);
  });

  test('file_server_storage_keeps_the_old_file_when_a_write_fails', () async {
    final file = File('${temp.path}/servers.json');
    final storage = FileServerStorage(file);
    await storage.save([_server('https://a.example.test')]);
    final before = file.readAsStringSync();

    // A directory squatting on the target makes the final rename fail after
    // the temp file was written.
    final blocked = File('${temp.path}/blocked.json');
    Directory(blocked.path).createSync();
    await expectLater(
      FileServerStorage(blocked).save([_server('https://b.example.test')]),
      throwsA(isA<FileSystemException>()),
    );

    expect(file.readAsStringSync(), before);
    expect(temp.listSync().whereType<File>().map((f) => f.path), [
      file.path,
    ], reason: 'a failed write removes its temp file');
  });

  test('file_server_storage_drops_unparseable_entries', () async {
    final file = File('${temp.path}/servers.json');
    final good = _server('https://a.example.test').toJson();
    file.writeAsStringSync(
      jsonEncode({
        'servers': [good, 'garbage', <String, Object?>{}],
      }),
    );

    final loaded = await FileServerStorage(file).load();

    expect(loaded.map((s) => s.origin.toString()), ['https://a.example.test']);
  });

  test('file_server_storage_reads_a_corrupt_file_as_empty', () async {
    final file = File('${temp.path}/servers.json')..writeAsStringSync('{nope');

    expect(await FileServerStorage(file).load(), isEmpty);
  });

  test('file_account_storage_upserts_and_removes_by_account_key', () async {
    final server = Uri.parse('https://a.example.test');
    final storage = FileAccountStorage(File('${temp.path}/accounts.json'));
    const subject = 'stube:identity:account:a';
    final first = AccountRecord.fromSignedIn(
      server,
      const SignedInAccount(subject: subject, sessionId: 's1', name: 'Alex'),
    );
    final moved = AccountRecord.fromSignedIn(
      server,
      const SignedInAccount(
        subject: subject,
        sessionId: 's2',
        name: 'Alex',
        household: 'stube:identity:household:h2',
      ),
    );

    await storage.upsert(first);
    await storage.upsert(moved);
    final loaded = await storage.load();
    expect(loaded, hasLength(1));
    expect(loaded.single.household, 'stube:identity:household:h2');

    await storage.remove(first.accountKey);
    expect(await storage.load(), isEmpty);
  });
}
