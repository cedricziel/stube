import 'dart:convert';

import 'package:http/http.dart' as http;
import 'package:http/testing.dart';
import 'package:stube_core/desktop_folder.dart';
import 'package:stube_core/stube_core.dart';
import 'package:test/test.dart';

const root = 'stube:files:folder:00000000-0000-4000-8000-000000000001';
const folder = 'stube:files:folder:00000000-0000-4000-8000-000000000002';

void main() {
  late DesktopFolder source;
  late bool active, denied, stop, changed, hidden;
  late List<String> installed, reports;
  late int downloads;
  int? stopStatus;
  setUp(() {
    active = true;
    stopStatus = null;
    hidden = denied = stop = changed = false;
    installed = [];
    reports = [];
    downloads = 0;
    source = DesktopFolder(
      baseUrl: Uri.https('example.org'),
      httpClient: MockClient((request) async {
        final path = request.url.path;
        if (request.method == 'POST') {
          expect(
            path,
            '/api/files/v1/folders/${folder.split(':').last}/sync-report',
          );
          expect(request.headers['Idempotency-Key'], isNotNull);
          final body = jsonDecode(request.body) as Map;
          expect(body.keys, ['state']);
          reports.add(body['state'] as String);
          if (stopStatus != null) active = false;
          return http.Response('', stopStatus ?? 204);
        }
        if (path.endsWith('/content')) {
          downloads++;
          if (hidden && downloads == 2) return http.Response('{}', 404);
          if (stop) active = false;
          return http.Response('day', 200);
        }
        if (denied && path.contains(folder.split(':').last)) {
          return http.Response('{}', 403);
        }
        final items = path.endsWith('/spaces')
            ? [
                {'kind': 'home', 'root': root},
              ]
            : path.contains(root.split(':').last)
            ? [
                {
                  'kind': 'folder',
                  'parent': root,
                  'id': folder,
                  'name': 'Trip',
                  'origin': 'managed',
                },
              ]
            : [
                for (final n in [3, 4])
                  {
                    'kind': 'file',
                    'id':
                        'stube:files:file:00000000-0000-4000-8000-00000000000$n',
                    'parent': folder,
                    'name': '$n.txt',
                    'origin': 'managed',
                    'size': 3,
                    'blake3': digest(utf8.encode('day')),
                  },
              ];
        return http.Response(
          jsonEncode({'items': items, 'next_cursor': null}),
          200,
          headers: {'content-type': 'application/json'},
        );
      }),
      isCurrent: () => active,
    );
  });
  Future<CopyResult> run() => source.receive(
    folder,
    prepare: () async {
      installed.add('ready');
    },
    install: (node, bytes) async {
      expect(utf8.decode(bytes), 'day');
      installed.add(node.name);
      return !changed;
    },
    progress: (_, _) {},
  );
  for (final status in [409, 204]) {
    test('stop_during_report_$status', () async {
      stopStatus = status;
      await expectLater(run(), throwsStateError);
      expect(reports, ['checked']);
    });
  }
  test('invalid_binding_cannot_report', () async {
    expect(await source.disconnected('$folder/../other'), isFalse);
    expect(reports, isEmpty);
  });
  test('receive_verified_home', () async {
    expect((await source.folders()).single.name, 'Trip');
    expect((await run()).verified, 2);
    expect(installed, ['ready', '3.txt', '4.txt']);
    expect(reports, ['checked']);
  });
  test('denial_stops_receive', () async {
    denied = true;
    await expectLater(run(), throwsA(isA<StubeProblem>()));
    expect(installed, isEmpty);
    expect(downloads, 0);
    expect(reports, isEmpty);
  });
  test('hidden_remote_keeps_local', () async {
    hidden = true;
    await expectLater(run(), throwsA(isA<StubeProblem>()));
    expect(downloads, 2);
    expect(installed, ['ready']);
    expect(reports, isEmpty);
  });
  test('stop_during_download', () async {
    stop = true;
    await expectLater(run(), throwsStateError);
    expect(installed, ['ready']);
    expect(downloads, 1);
    expect(reports, isEmpty);
  });
  test('different_copy_is_retained', () async {
    changed = true;
    expect((await run()).verified, 0);
    expect(reports, ['conflict']);
  });
}
