import 'dart:async';
import 'dart:convert';

import 'package:flutter_test/flutter_test.dart';
import 'package:general/watch_shopping.dart';
import 'package:http/http.dart' as http;
import 'package:http/testing.dart';
import 'package:stube_module/stube_module.dart';

void main() {
  var name = 'Groceries';
  var home = 'home';
  var status = 200;
  var itemReads = 0;
  Completer<void>? gate;
  final api = StubeClient(
    baseUrl: Uri.https('example.test'),
    httpClient: MockClient((request) async {
      final query = request.url.queryParameters;
      http.Response json(Object data) => http.Response(jsonEncode(data), 200);
      switch (request.url.path) {
        case '/api/v1/ui/manifest':
          return json({
            'household': {'id': home, 'name': 'Home'},
          });
        case '/api/tasks/v1/lists':
          return json(
            query['cursor'] == null
                ? {
                    'items': [
                      {
                        'id': 'secret',
                        'name': 'Surprise',
                        'revision': 1,
                        'kind': 'private',
                      },
                      {'id': 'unknown', 'name': 'Old', 'revision': 1},
                    ],
                    'next_cursor': 'more',
                  }
                : {
                    'items': [
                      {
                        'id': 'shared',
                        'name': name,
                        'revision': 1,
                        'kind': 'shared',
                        'legacy': 'shopping',
                      },
                    ],
                  },
          );
        case '/api/tasks/v1/shopping':
          itemReads++;
          expect(query['list_id'], 'shared');
          await gate?.future;
          if (status == 0) throw http.ClientException('offline');
          if (status != 200) return http.Response('{}', status);
          return json({
            'items': [
              {
                'id': 'item',
                'label': 'Milk',
                'revision': 2,
                'checked': false,
                'extra': 'secret',
              },
            ],
          });
        default:
          fail(request.url.path);
      }
    }),
  );

  late WatchShopping watch;
  setUp(() {
    watch = WatchShopping(api, 'home');
    name = 'Groceries';
    home = 'home';
    itemReads = 0;
    status = 200;
    gate = null;
  });

  test('lockedPhoneLoadsSharedList uses the existing session without opening Tasks', () async {
    final result = await watch.read({});
    expect(result['household'], 'Home');
    expect(result['lists'], [
      {'id': 'shared', 'name': 'Groceries'},
    ]);
    expect(result['items'], [
      {'id': 'item', 'label': 'Milk', 'revision': 2, 'checked': false},
    ]);
    expect(result['selected'], 'shared');
    name = 'Market';
    final refresh = await watch.read({
      'context': result['context'],
      'list': 'shared',
    });
    expect(refresh['lists'], [
      {'id': 'shared', 'name': 'Market'},
    ]);
    expect(refresh['context'], result['context']);
  });

  test('private and unknown selections cannot redirect a read', () async {
    final result = await watch.read({});
    for (final id in ['secret', 'unknown', 'deleted']) {
      expect(await watch.read({'context': result['context'], 'list': id}), {
        'status': 'denied',
      });
    }
    expect(itemReads, 1);
  });

  test('oldHouseholdReplyIsDiscarded even after switching back', () async {
    final first = await watch.read({});
    gate = Completer<void>();
    final loading = watch.read({'context': first['context']});
    await Future<void>.delayed(Duration.zero);
    expect(itemReads, 2);
    watch.end();
    gate!.complete();
    expect(await loading, {'status': 'reset'});
    expect(
      await WatchShopping(api, 'home').read({'context': first['context']}),
      {'status': 'reset'},
    );
    expect(itemReads, 2);
  });

  test('a superseded response cannot replace a newer read', () async {
    gate = Completer<void>();
    final loading = watch.read({});
    await Future<void>.delayed(Duration.zero);
    final old = gate!;
    gate = null;
    expect((await watch.read({}))['status'], 'ok');
    old.complete();
    expect(await loading, {'status': 'reset'});
  });

  test('mismatched manifest refuses access before reading items', () async {
    home = 'different';
    expect(await watch.read({}), {'status': 'reset'});
    expect(itemReads, 0);
  });

  test('only transport errors allow stale shopping data', () async {
    for (final entry in {
      401: 'signedOut',
      403: 'denied',
      404: 'denied',
      410: 'reset',
      500: 'unavailable',
      0: 'offline',
    }.entries) {
      status = entry.key;
      expect(await WatchShopping(api, 'home').read({}), {
        'status': entry.value,
      });
    }
  });
}
