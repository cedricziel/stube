import 'dart:convert';

import 'package:http/http.dart' as http;
import 'package:http/testing.dart';
import 'package:stube_api/stube_api.dart' show StubeClient;
import 'package:test/test.dart';

import '../bin/stube.dart';

const root = 'stube:files:folder:00000000-0000-4000-8000-000000000001';
const folder = 'stube:files:folder:00000000-0000-4000-8000-000000000002';

void main() {
  test('only_direct_home_folders_are_offered', () async {
    final client = StubeClient(
      baseUrl: Uri.https('example.org'),
      httpClient: MockClient((request) async {
        final spaces = request.url.path.endsWith('/spaces');
        return http.Response(
          jsonEncode(
            spaces
                ? {
                    'items': [
                      {'kind': 'home', 'root': root},
                    ],
                  }
                : {
                    'items': [
                      {
                        'id': folder,
                        'parent': root,
                        'kind': 'folder',
                        'name': 'Trip',
                        'origin': 'managed',
                      },
                      {
                        'id': folder.replaceFirst('folder', 'file'),
                        'parent': root,
                        'kind': 'file',
                        'name': 'Map',
                      },
                    ],
                    'next_cursor': null,
                  },
          ),
          200,
          headers: {'content-type': 'application/json'},
        );
      }),
    );
    expect((await choices(client)).single.id, folder);
  });
  test('wrong_household_stops_before_request', () async {
    final client = BoundClient(
      MockClient((_) async => fail('sent request')),
      () async => ('token', 'other'),
      'home',
    );
    await expectLater(
      client.get(Uri.https('example.org')),
      throwsA(isA<SignedOut>()),
    );
  });
}
