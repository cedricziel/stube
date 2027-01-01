import 'dart:convert';
import 'dart:io';

import 'package:flutter_test/flutter_test.dart';
import 'package:general/watch_shopping.dart';
import 'package:http/http.dart' as http;
import 'package:http/testing.dart';
import 'package:stube_module/stube_module.dart';

void main() {
  late WatchShopping watch;
  late Map<String, Object> read;
  final writes = <http.Request>[];
  var due = '';
  String? who;
  var status = 200;
  var deniedPage = false;
  bool? onPhone;
  Map<String, Object?> row(String id, String date, String? member) => {
    'id': id,
    'title': id,
    'due_on': date,
    'assignee': member,
  };
  final api = StubeClient(
    baseUrl: Uri.https('example.test'),
    httpClient: MockClient((request) async {
      http.Response json(Object data) => http.Response(jsonEncode(data), 200);
      final query = request.url.queryParameters;
      switch (request.url.path) {
        case '/api/v1/ui/manifest':
          return json({
            'household': {'id': 'h', 'name': 'Home'},
          });
        case '/api/tasks/v1/lists':
          return json({
            'items': [
              for (final id in ['a', 'b', 'private'])
                {
                  'id': id,
                  'name': id,
                  'kind': id == 'private' ? 'private' : 'shared',
                  'revision': 1,
                },
            ],
          });
        case '/api/tasks/v1/shopping':
          return json({'items': <Object>[]});
        case '/api/tasks/v1/chores':
          if (query['list_id'] == 'a') {
            return json({
              'items': [
                row('today', '2027-01-03', 'me'),
                row('future', '2027-01-04', 'me'),
                row('other', due, 'them'),
                row('open', due, null),
              ],
            });
          }
          if (query['list_id'] != 'b') return http.Response('{}', 403);
          if (query['cursor'] == null) {
            return json({'items': <Object>[], 'next_cursor': 'more'});
          }
          if (deniedPage) return http.Response('{}', 404);
          return json({
            'items': [
              {...row('bins', due, who), 'repeats_on_phone': ?onPhone},
            ],
          });
        case '/api/tasks/v1/chores/bins/complete':
          writes.add(request);
          if (status == 0) throw http.ClientException('lost');
          if (status != 200) return http.Response('{}', status);
          due = '2027-01-01';
          return json(row('bins', due, who));
        default:
          throw StateError(request.url.path);
      }
    }),
  );
  setUp(() async {
    writes.clear();
    due = '2026-12-25';
    who = 'me';
    status = 200;
    deniedPage = false;
    onPhone = null;
    watch = WatchShopping(
      api,
      'h',
      'me',
      now: () => DateTime(2027, 1, 3, 23, 59),
    );
    read = {'context': (await watch.read({}))['context']!, 'list': 'assigned'};
  });

  test('assignedChoresAcrossPages', () async {
    final result = await watch.read(read);
    expect(result['today'], '2027-01-03');
    expect(result['chores'], [
      {'id': 'bins', 'title': 'bins', 'due_on': due, 'list': 'b'},
      {'id': 'today', 'title': 'today', 'due_on': '2027-01-03', 'list': 'a'},
    ]);
    deniedPage = true;
    expect(await watch.read(read), {'status': 'denied'});
  });

  Map<String, Object> complete() => {
    ...read,
    'source': 'b',
    'chore': 'bins',
    'due': '2026-12-25',
    'key': 'intent',
  };

  test(
    'list detail only enables my due rows and returns the next date',
    () async {
      final detail = await watch.read({...read, 'list': 'a'});
      final rows = detail['chores']! as List;
      expect(rows, hasLength(4));
      expect(
        rows.where((row) => (row as Map).containsKey('list')).single,
        containsPair('id', 'today'),
      );
      final saved = await watch.read({...complete(), 'list': 'b'});
      expect(saved['selected'], 'b');
      expect(saved['next'], '2027-01-01');
      expect(await watch.read(complete()), {'status': 'conflict'});
      expect(writes, hasLength(1));
    },
  );

  test('leaves a week that only the phone knows to the phone', () async {
    onPhone = true;
    for (final list in ['assigned', 'b']) {
      final rows = (await watch.read({...read, 'list': list}))['chores']!;
      expect((rows as List).first, {
        'id': 'bins',
        'title': 'bins',
        'due_on': due,
        'repeats_on_phone': true,
      });
    }
    status = 409;
    expect(await watch.read(complete()), {'status': 'conflict'});
  });

  test('lostCompletionAdvancesOnce', () async {
    status = 0;
    expect(await watch.read(complete()), {'status': 'offline'});
    status = 200;
    final result = await watch.read(complete());
    expect(result['next'], '2027-01-01');
    expect(result['chores'], (await watch.read(read))['chores']);
    expect((result['chores']! as List).first, containsPair('due_on', due));
    expect(await watch.read(complete()), {'status': 'conflict'});
    expect(writes, hasLength(3)); // SDK transport retry, then Watch retry.
    for (final write in writes) {
      expect(write.headers['Idempotency-Key'], '"intent"');
      expect(jsonDecode(write.body), {
        'due_on': '2026-12-25',
        'take_over': false,
      });
    }
  });

  test('rechecks assignment, list, due date and server permission', () async {
    for (who in [null, 'them']) {
      expect(await watch.read(complete()), {'status': 'denied'});
    }
    who = 'me';
    expect(await watch.read({...complete(), 'source': 'private'}), {
      'status': 'denied',
    });
    expect(writes, isEmpty);
    for (status in [403, 404, 409]) {
      expect(await watch.read(complete()), {
        'status': status == 409 ? 'conflict' : 'denied',
      });
    }
    expect(writes, hasLength(3));
  });

  /// The Watch does the same directly (`DirectChoresTests.swift`).
  test('reads and completes the shared examples as the Watch does', () async {
    final example = jsonDecode(
      File('../../fixtures/watch/due-chores.json').readAsStringSync(),
    ) as Map<String, dynamic>;
    final answers = example['answers'] as Map<String, dynamic>;
    var completed = false;
    final api = StubeClient(
      baseUrl: Uri.https('example.test'),
      httpClient: MockClient((request) async {
        if (request.method == 'POST') {
          completed = true;
          return http.Response(
            jsonEncode(row('done', '2027-01-10', 'me')),
            200,
          );
        }
        final query = [
          for (final MapEntry(:key, :value)
              in request.url.queryParameters.entries)
            if (key != 'limit') '$key=$value',
        ]..sort();
        final asked = [request.url.path, if (query.isNotEmpty) query.join('&')];
        final answer = switch (request.url.path) {
          '/api/v1/ui/manifest' => {
            'household': {'id': 'home', 'name': 'Home'},
          },
          _ => answers[asked.join('?')] ?? fail('unexpected ${request.url}'),
        };
        return http.Response(jsonEncode(answer), 200);
      }),
    );
    final watch = WatchShopping(
      api,
      'home',
      'me',
      now: () => DateTime.parse(example['today'] as String),
    );
    final context = (await watch.read({}))['context'];
    final page = await watch.read({'context': context, 'list': 'assigned'});
    for (final key in ['status', 'context', 'member']) {
      page.remove(key);
    }
    expect(jsonDecode(jsonEncode(page)), example['page']);

    for (final completion in example['completions'] as List<dynamic>) {
      completed = false;
      final command = {...completion as Map<String, dynamic>};
      final status = command.remove('status');
      final reply = await watch.read({
        'context': context,
        'key': 'k',
        ...command,
      });
      expect(reply['status'], status, reason: '$command');
      expect(reply['next'], status == 'ok' ? '2027-01-10' : null);
      expect(completed, status == 'ok', reason: '$command');
    }
  });
}
