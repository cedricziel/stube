import 'dart:async';
import 'dart:convert';

import 'package:flutter_test/flutter_test.dart';
import 'package:general/watch_shopping.dart';
import 'package:http/http.dart' as http;
import 'package:http/testing.dart';
import 'package:stube_module/stube_module.dart';

void main() {
  var calendar = 200, chores = 200;
  var due = '2027-03-27';
  var empty = false;
  var cancelNext = false;
  Completer<void>? gate;
  final queries = <Map<String, String>>[];
  final api = StubeClient(
    baseUrl: Uri.https('example.test'),
    httpClient: MockClient((request) async {
      final query = request.url.queryParameters;
      http.Response json(Object data) => http.Response(jsonEncode(data), 200);
      switch (request.url.path) {
        case '/api/v1/ui/manifest':
          return json({
            'household': {'id': 'home', 'name': 'Home'},
          });
        case '/api/tasks/v1/lists':
          return json({
            'items': [
              {'id': 'l', 'name': 'Garden', 'kind': 'shared', 'revision': 1},
              {'id': 'p', 'name': 'Hidden', 'kind': 'private', 'revision': 1},
            ],
          });
        case '/api/tasks/v1/chores':
          if (chores != 200) return http.Response('{}', chores);
          return json({
            'items': [
              {'id': 'w', 'title': 'Bins', 'due_on': due, 'assignee': 'me'},
              {'id': 'x', 'title': 'Other', 'due_on': due, 'assignee': 'other'},
            ],
          });
        case '/api/calendar/v1/occurrences':
          queries.add(query);
          await gate?.future;
          if (calendar != 200) return http.Response('{}', calendar);
          final first = !query.containsKey('cursor');
          Map<String, Object> event(
            String start, {
            bool allDay = false,
            bool cancelled = false,
          }) => {
            'id': 'series',
            'calendar': 'visible',
            'title': 'Lunch',
            'start': start,
            'end': '2027-03-28T14:00:00+02:00',
            'all_day': allDay,
            'repeats': true,
            'first': false,
            'changed': true,
            'too_often': false,
            if (cancelled) 'cancelled': true,
            'etag': 'etag',
            'place': 'Secret',
            'recurrence_id': 'original',
          };
          return json({
            'incomplete': false,
            'items': first
                ? [
                    event('2027-03-28', allDay: true),
                    event('2027-03-28T01:30:00+01:00'),
                  ]
                : [
                    if (cancelNext)
                      event('2027-03-28T13:00:00+02:00', cancelled: true),
                    if (!empty)
                      event(
                        cancelNext
                            ? '2027-03-28T14:00:00+02:00'
                            : '2027-03-28T13:00:00+02:00',
                      ),
                    event('2027-03-29T00:00:00+02:00'),
                  ],
            if (first) 'next_cursor': 'more',
          });
        default:
          fail(request.url.path);
      }
    }),
  );
  late WatchShopping watch;
  Future<Map<String, Object>> read() => watch.read({
    'list': 'today',
    'zone': 'Europe/Berlin',
    'from': '2027-03-28',
    'to': '2027-03-29',
    'now': '2027-03-28T10:00:00Z',
  });
  setUp(() {
    watch = WatchShopping(api, 'home', 'me');
    calendar = chores = 200;
    due = '2027-03-27';
    queries.clear();
    empty = false;
    cancelNext = false;
    gate = null;
  });

  test('nextVisibleOccurrenceToday', () async {
    final result = await read();
    expect(queries.last, {
      'shown': 'true',
      'from': '2027-03-28',
      'to': '2027-03-29',
      'time_zone': 'Europe/Berlin',
      'cursor': 'more',
    });
    expect(result['event'], {
      'title': 'Lunch',
      'start': '2027-03-28T13:00:00+02:00',
    });
    expect((result['chores'] as List).single, containsPair('list', 'l'));
    due = '2027-04-03';
    empty = true;
    final refreshed = await read();
    expect(refreshed['chores'], isEmpty);
    expect(refreshed['event'], isNull);
    expect(refreshed['calendarAvailable'], true);
  });

  test('a cancelled event is no longer the next one', () async {
    cancelNext = true;
    final result = await read();
    expect(result['event'], {
      'title': 'Lunch',
      'start': '2027-03-28T14:00:00+02:00',
    });
  });

  test('deniedSectionClearsIndependently', () async {
    watch = WatchShopping(api, 'home', '');
    expect((await read())['chores'], isNull);
    watch = WatchShopping(api, 'home', 'me');
    calendar = 403;
    final result = await read();
    expect(result['calendarAvailable'], false);
    expect(result['chores'], isNotEmpty);
    calendar = 200;
    chores = 404;
    final other = await read();
    expect(other['chores'], isNull);
    expect(other['event'], isNotNull);
    calendar = 401;
    expect(await read(), {'status': 'signedOut'});
    calendar = 200;
    gate = Completer<void>();
    final late = read();
    await pumpEventQueue();
    watch.end();
    gate!.complete();
    expect(await late, {'status': 'reset'});
  });
}
