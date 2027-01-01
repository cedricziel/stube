import 'dart:async';
import 'dart:convert';
import 'dart:io';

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
  var listsOffline = false;
  var checked = false;
  var writeStatus = 200;
  final writes = <http.Request>[];
  final started = <String>[];
  final added = <String, Map<String, Object>>{};
  var weeklyStatus = 200;
  var weeklyOnly = false;
  Completer<void>? gate;
  final api = StubeClient(
    baseUrl: Uri.https('example.test'),
    httpClient: MockClient((request) async {
      final query = request.url.queryParameters;
      started.add(request.url.path);
      http.Response json(Object data) => http.Response(jsonEncode(data), 200);
      switch (request.url.path) {
        case '/api/v1/ui/manifest':
          return json({
            'household': {'id': home, 'name': 'Home'},
          });
        case '/api/tasks/v1/lists':
          if (listsOffline) throw http.ClientException('offline');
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
        case '/api/tasks/v1/chores':
          expect(query['list_id'], 'shared');
          if (query['cursor'] == null) {
            return json({'items': <Object>[], 'next_cursor': 'weekly'});
          }
          expect(query['cursor'], 'weekly');
          if (weeklyStatus == 0) throw http.ClientException('offline');
          if (weeklyStatus != 200) return http.Response('{}', weeklyStatus);
          return json({
            'items': [
              {
                'id': 'w',
                'title': 'Bins',
                'due_on': '2027-01-03',
                'assignee': 'other',
                'revision': 7,
              },
            ],
          });
        case '/api/tasks/v1/shopping/item/checked':
          writes.add(request);
          if (writeStatus == 0) throw http.ClientException('lost');
          if (writeStatus != 200) return http.Response('{}', writeStatus);
          checked = !checked;
          return json({
            'id': 'item',
            'label': 'Milk',
            'revision': checked ? 3 : 2,
            'checked': checked,
          });
        case '/api/tasks/v1/shopping':
          if (request.method == 'POST') {
            writes.add(request);
            if (writeStatus >= 400) return http.Response('{}', writeStatus);
            final key = request.headers['idempotency-key']!;
            final row = added.putIfAbsent(
              key,
              () => {
                'id': key,
                'label': 'Milk',
                'revision': 1,
                'checked': false,
              },
            );
            if (writeStatus == 0) throw http.ClientException('lost reply');
            return json(row);
          }
          if (added.isNotEmpty) return json({'items': added.values.toList()});
          if (weeklyOnly) return json({'items': <Object>[]});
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
                'revision': checked ? 3 : 2,
                'checked': checked,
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
    watch = WatchShopping(api, 'home', 'me');
    name = 'Groceries';
    home = 'home';
    itemReads = 0;
    listsOffline = false;
    checked = false;
    writeStatus = 200;
    writes.clear();
    started.clear();
    added.clear();
    weeklyOnly = false;
    weeklyStatus = 200;
    status = 200;
    gate = null;
  });

  test('lockedPhoneLoadsSharedList uses the existing session without opening Tasks', () async {
    final result = await watch.read({});
    expect(result['household'], 'Home');
    expect(result['lists'], [
      {'id': 'shared', 'name': 'Groceries', 'legacy': 'shopping'},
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
      {'id': 'shared', 'name': 'Market', 'legacy': 'shopping'},
    ]);
    expect(refresh['context'], result['context']);
  });

  test(
    'weeklyRows include later pages without leaking assignee details',
    () async {
      weeklyOnly = true;
      final result = await watch.read({});
      expect(result['items'], isEmpty);
      expect(result['chores'], [
        {'id': 'w', 'title': 'Bins', 'due_on': '2027-01-03'},
      ]);
    },
  );

  test('weeklyRows drop all partial data after a denial', () async {
    for (final code in [403, 404]) {
      weeklyStatus = code;
      expect(await watch.read({}), {'status': 'denied'});
    }
  });

  test('reads the two parts of a list at the same time', () async {
    final hold = gate = Completer<void>();
    final reply = watch.read({});
    await pumpEventQueue();
    gate = null;
    expect(started, contains('/api/tasks/v1/chores'));
    hold.complete();
    expect((await reply)['status'], 'ok');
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
      await WatchShopping(
        api,
        'home',
        'me',
      ).read({'context': first['context']}),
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

  test('a failed part of a list does not hide a denial', () async {
    weeklyStatus = 0;
    for (final (code, expected) in [(403, 'denied'), (200, 'offline')]) {
      status = code;
      final hold = gate = Completer<void>();
      final reply = watch.read({});
      await pumpEventQueue();
      hold.complete();
      expect((await reply)['status'], expected);
    }
    gate = null;
    status = 200;
  });

  test('another household is found even if its lists cannot be read', () async {
    listsOffline = true;
    expect(await watch.read({}), {'status': 'offline'});
    home = 'different';
    expect(await watch.read({}), {'status': 'reset'});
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
      expect(await WatchShopping(api, 'home', 'me').read({}), {
        'status': entry.value,
      });
    }
  });

  test('confirmedMilkAppearsOnce', () async {
    weeklyOnly = true;
    final command = {
      'context': (await watch.read({}))['context'],
      'list': 'shared',
      'label': 'Milk',
      'key': 'ab167732-3cc3-421d-ba73-7d82d901346e',
    };
    writeStatus = 0;
    expect(await watch.read(command), {'status': 'offline'});
    name = 'Market';
    writeStatus = 200;
    final result = await watch.read(command);
    expect(
      (result['items'] as List<Map<String, dynamic>>).single['label'],
      'Milk',
    );
    expect(writes.length, greaterThanOrEqualTo(2));
    for (final request in writes) {
      expect(request.headers['idempotency-key'], jsonEncode(command['key']));
      expect(jsonDecode(request.body), {'list_id': 'shared', 'label': 'Milk'});
    }
  });

  test(
    'denied adds never fall back to another list or return its data',
    () async {
      final command = {
        'context': (await watch.read({}))['context'],
        'list': 'shared',
        'label': 'Milk',
        'key': 'ab167732-3cc3-421d-ba73-7d82d901346e',
      };
      for (final fields in [
        {'list': 'secret'},
        {'list': null},
        {'context': 'old'},
        {'label': ' '},
        {'label': 'x' * 201},
        {'label': 'a\u0000b'},
        {'item': 'item'},
        {'key': null},
      ]) {
        expect(
          (await watch.read({...command, ...fields}))['status'],
          isNot('ok'),
        );
      }
      expect(writes, isEmpty);
      for (final code in [403, 404]) {
        writeStatus = code;
        expect(await watch.read(command), {'status': 'denied'});
      }
      expect(added, isEmpty);
    },
  );

  test('checkAndUndoRespectRevision', () async {
    final first = await watch.read({});
    final command = {
      'context': first['context'],
      'list': 'shared',
      'item': 'item',
      'revision': '2',
      'checked': 'true',
      'key': 'ab167732-3cc3-421d-ba73-7d82d901346e',
    };
    for (final fields in [
      {'list': 'secret'},
      {'item': 'hidden'},
      {'context': 'old'},
      {'revision': '1'},
    ]) {
      expect(
        (await watch.read({...command, ...fields}))['status'],
        isNot('ok'),
      );
    }
    expect(writes, isEmpty);
    for (final entry in {
      403: 'denied',
      409: 'conflict',
      412: 'conflict',
      0: 'offline',
    }.entries) {
      writeStatus = entry.key;
      expect(await watch.read(command), {'status': entry.value});
    }
    writeStatus = 200;
    final result = await watch.read(command);
    expect(
      (result['items'] as List<Map<String, dynamic>>).single['checked'],
      true,
    );
    expect(writes.last.method, 'PUT');
    expect(writes.last.headers['idempotency-key'], jsonEncode(command['key']));
    expect(jsonDecode(writes.last.body), {'revision': 2, 'checked': true});
    expect(await watch.read(command), {'status': 'conflict'});
    await watch.read({
      ...command,
      'checked': 'false',
      'revision': '3',
      'key': 'fb167732-3cc3-421d-ba73-7d82d901346e',
    });
    expect(jsonDecode(writes.last.body), {'revision': 3, 'checked': false});
    expect(checked, false);
  });

  /// The Watch reads the same example directly (`DirectListsTests.swift`).
  test('reads the shared example as the Watch does', () async {
    final example = jsonDecode(
      File('../../fixtures/watch/shared-list.json').readAsStringSync(),
    ) as Map<String, dynamic>;
    final answers = example['answers'] as Map<String, dynamic>;
    final api = StubeClient(
      baseUrl: Uri.https('example.test'),
      httpClient: MockClient((request) async {
        final query = [
          for (final MapEntry(:key, :value)
              in request.url.queryParameters.entries)
            if (key != 'limit') '$key=$value',
        ]..sort();
        final asked = [request.url.path, if (query.isNotEmpty) query.join('&')];
        final answer = request.url.path == '/api/v1/ui/manifest'
            ? {
                'household': {'id': 'home', 'name': 'Home'},
              }
            : answers[asked.join('?')] ?? fail('unexpected ${request.url}');
        return http.Response(jsonEncode(answer), 200);
      }),
    );
    final page = await WatchShopping(
      api,
      'home',
      example['account'] as String,
      now: () => DateTime.parse(example['today'] as String),
    ).read({});
    expect(page.remove('status'), 'ok');
    page.remove('context');
    expect(page.remove('member'), {'household': 'home', 'account': 'me'});
    expect(jsonDecode(jsonEncode(page)), example['page']);
  });

  /// The Watch makes the same changes directly (`DirectChangesTests.swift`).
  test('checks the shared changes as the Watch does', () async {
    final example = jsonDecode(
      File('../../fixtures/watch/shared-list.json').readAsStringSync(),
    ) as Map<String, dynamic>;
    final answers = example['answers'] as Map<String, dynamic>;
    for (final change in example['changes'] as List<dynamic>) {
      var changed = false;
      final api = StubeClient(
        baseUrl: Uri.https('example.test'),
        httpClient: MockClient((request) async {
          if (request.method != 'GET') {
            changed = true;
            return http.Response(
              '{"id":"milk","label":"","revision":3,"checked":true}',
              200,
            );
          }
          final list = request.url.queryParameters['list_id'];
          final answer = switch (request.url.path) {
            '/api/v1/ui/manifest' => {
              'household': {'id': 'home', 'name': 'Home'},
            },
            final path when list != null => answers['$path?list_id=$list'],
            final path => answers[path],
          } as Map<String, dynamic>;
          final more = request.url.queryParameters['cursor'];
          return http.Response(
            jsonEncode(
              more == null
                  ? answer
                  : request.url.path.endsWith('lists')
                  ? answers['/api/tasks/v1/lists?cursor=more']
                  : {'items': <Object>[]},
            ),
            200,
          );
        }),
      );
      final watch = WatchShopping(api, 'home', 'me');
      final context = (await watch.read({}))['context'];
      final command = {...change as Map<String, dynamic>};
      final status = command.remove('status');
      final reply = await watch.read({
        'context': context,
        'key': '0cb5adfe-4d3a-4fd7-bde0-4f6d0a4b0c11',
        for (final MapEntry(:key, :value) in command.entries) key: '$value',
      });
      expect(reply['status'], status, reason: '$command');
      expect(changed, status == 'ok', reason: '$command');
    }
  });
}
