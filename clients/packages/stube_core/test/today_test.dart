import 'dart:convert';

import 'package:http/http.dart' as http;
import 'package:http/testing.dart';
import 'package:stube_api/stube_api.dart';
import 'package:stube_core/stube_core.dart';
import 'package:test/test.dart';

const _mine = 'stube:identity:account:mine';
const _other = 'stube:identity:account:other';
final _now = DateTime(2026, 12, 31, 12, 30);

void main() {
  late List<Uri> asked;

  /// Answers each request with the next of [pages].
  StubeClient api(List<Object> pages, {int status = 200}) {
    asked = [];
    return StubeClient(
      baseUrl: Uri.parse('https://home.example.test'),
      httpClient: MockClient((request) async {
        asked.add(request.url);
        return http.Response.bytes(
          utf8.encode(jsonEncode(pages[asked.length - 1])),
          status,
          headers: {'content-type': 'application/json'},
        );
      }),
      bearerToken: () => 'token',
    );
  }

  Future<List<TodayEvent>> events(
    List<Object> pages, {
    String zone = 'Europe/Berlin',
    DateTime? day,
  }) => todaysEvents(api(pages), now: _now, day: day ?? _now, timeZone: zone);

  Future<List<TodayTask>> tasks(List<Object> pages) =>
      todaysTasks(api(pages), accountId: _mine, day: _now);

  group('appointments', () {
    test('asks_for_today_in_the_given_zone', () async {
      await events([_days([])], zone: 'Asia/Tokyo');
      expect(asked.single.path, '/api/calendar/v1/occurrences');
      expect(asked.single.queryParameters, {
        'from': '2026-12-31',
        'to': '2027-01-01',
        'time_zone': 'Asia/Tokyo',
        'shown': 'true',
        'limit': '200',
      });
    });

    test('asks_for_the_day_of_the_zone_and_not_of_this_computer', () async {
      await events([_days([])], day: DateTime(2027));
      expect(asked.single.queryParameters['from'], '2027-01-01');
      expect(asked.single.queryParameters['to'], '2027-01-02');
    });

    test('over_called_off_and_too_frequent_ones_are_left_out', () async {
      final found = await events([
        _days([
          _event('over', start: '11:00', end: '12:30'),
          _event('now', start: '12:00', end: '13:00'),
          {..._event('off', start: '14:00', end: '15:00'), 'cancelled': true},
          {..._event('often', start: '14:00', end: '15:00'), 'too_often': true},
        ]),
      ]);
      expect(found.map((event) => event.title), ['now']);
    });

    test('whole_days_come_first_and_each_kind_keeps_its_order', () async {
      final found = await events([
        _days([
          _event('first', start: '13:00', end: '14:00'),
          _allDay('holiday'),
          _event('second', start: '15:00', end: '16:00'),
          _allDay('fair'),
        ]),
      ]);
      expect(found.map((event) => event.title), [
        'holiday',
        'fair',
        'first',
        'second',
      ]);
    });

    test('says_when_by_the_clock_of_the_zone', () async {
      final found = await events([
        _days([
          _allDay('whole'),
          _event('later', start: '15:00', end: '16:00', offset: '-11:00'),
          _between('since', '2026-12-30T20:00:00', '2026-12-31T18:45:00'),
          _between('through', '2026-12-30T20:00:00', '2027-01-01T08:00:00'),
        ]),
      ]);
      expect(
        [for (final event in found) (event.title, event.starts, event.until)],
        [
          ('whole', null, null),
          ('later', DateTime(2026, 12, 31, 15), null),
          ('since', null, DateTime(2026, 12, 31, 18, 45)),
          ('through', null, null),
        ],
      );
    });

    test('reads_every_page_and_shows_no_day_with_holes', () async {
      final all = await events([
        _days([_allDay('one')], next: 'more'),
        _days([_allDay('two')]),
      ]);
      expect(all.map((event) => event.title), ['one', 'two']);
      expect(asked.last.queryParameters['cursor'], 'more');

      final holes = await events([
        _days([_allDay('one')], next: 'more'),
        _days([_allDay('two')], incomplete: true),
      ]);
      expect(holes, isEmpty);
    });

    test('a_server_that_repeats_a_cursor_ends_the_reading', () {
      final page = _days([_allDay('one')], next: 'same');
      expect(events([page, page, page]), throwsStateError);
    });

    test('a_birthday_and_missing_words_are_told_apart', () async {
      final found = await events([
        _days([
          {
            ..._allDay('Robin'),
            'birthday': {'age': null},
          },
          {..._allDay(''), 'place': 'Town hall'},
        ]),
      ]);
      expect(
        [for (final event in found) (event.birthday, event.title, event.place)],
        [(true, 'Robin', null), (false, null, 'Town hall')],
      );
      expect(found.first.day, '2026-12-31');
    });
  });

  group('tasks', () {
    test('mine_come_first_then_nobodys_and_others_are_left_out', () async {
      final found = await tasks([
        {
          'items': [
            _task('open', due: '2026-12-31'),
            _task('theirs', due: '2026-12-31', assignee: _other),
            _task('late', due: '2026-12-28', assignee: _mine),
          ],
          'next_cursor': 'more',
        },
        {
          'items': [_task('mine', due: '2026-12-31', assignee: _mine)],
          'next_cursor': null,
        },
      ]);
      expect(
        [for (final task in found) (task.title, task.assigned, task.overdue)],
        [('late', true, true), ('mine', true, false), ('open', false, false)],
      );
      expect(found.first.dueOn, DateTime(2026, 12, 28));
      expect(found.first.listId, 'list');
      expect(asked.first.path, '/api/tasks/v1/chores/due');
      expect(asked.first.queryParameters, {'by': '2026-12-31', 'limit': '200'});
      expect(asked.last.queryParameters['cursor'], 'more');
    });

    test('an_older_server_without_the_route_is_a_failure_to_read', () {
      expect(
        todaysTasks(
          api([
            {'type': 'about:blank', 'title': 'Not Found', 'status': 404},
          ], status: 404),
          accountId: _mine,
          day: _now,
        ),
        throwsA(isA<Exception>()),
      );
    });
  });
}

Map<String, Object?> _days(
  List<Object> items, {
  String? next,
  bool incomplete = false,
}) => {'items': items, 'next_cursor': next, 'incomplete': incomplete};

Map<String, Object?> _between(
  String title,
  String start,
  String end, {
  String? offset,
  bool allDay = false,
}) => {
  'id': 'stube:calendar:event:0190aa00-0000-7000-8000-000000000001',
  'calendar': 'stube:calendar:calendar:0190aa00-0000-7000-8000-000000000002',
  'title': title,
  'place': null,
  'start': allDay ? start : '$start${offset ?? _here}',
  'end': allDay ? end : '$end${offset ?? _here}',
  'all_day': allDay,
  'changed': false,
  'etag': 'e',
  'first': true,
  'recurrence_id': null,
  'repeats': false,
  'too_often': false,
};

Map<String, Object?> _event(
  String title, {
  required String start,
  required String end,
  String? offset,
}) => _between(
  title,
  '2026-12-31T$start:00',
  '2026-12-31T$end:00',
  offset: offset,
);

/// The offset of this computer, so that "now" means the same to the test and to the events.
String get _here {
  final by = _now.timeZoneOffset;
  String two(int value) => value.abs().toString().padLeft(2, '0');
  return '${by.isNegative ? '-' : '+'}${two(by.inHours)}:'
      '${two(by.inMinutes.remainder(60))}';
}

Map<String, Object?> _allDay(String title) =>
    _between(title, '2026-12-31', '2027-01-01', allDay: true);

Map<String, Object?> _task(
  String title, {
  required String due,
  String? assignee,
}) => {
  'id': title,
  'list_id': 'list',
  'list_name': 'Home',
  'title': title,
  'due_on': due,
  'assignee': assignee,
  'revision': 1,
};
