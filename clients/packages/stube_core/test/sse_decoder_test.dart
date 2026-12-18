import 'dart:async';
import 'dart:convert';

import 'package:stube_core/src/event_stream/sse_decoder.dart';
import 'package:test/test.dart';

Stream<List<int>> _chunks(List<String> parts) =>
    Stream.fromIterable(parts.map(utf8.encode));

Future<List<SseEvent>> _decode(
  List<String> parts, {
  void Function(Duration)? onRetry,
  int maxEventBytes = 64 * 1024,
}) => SseDecoder(
  onRetry: onRetry,
  maxEventBytes: maxEventBytes,
).bind(_chunks(parts)).toList();

void main() {
  test('malformed_utf8_is_replaced_without_losing_events', () async {
    final bytes = [
      ...utf8.encode(': '),
      0xff,
      ...utf8.encode('\n\ndata: ok'),
      0xff,
      10,
      10,
    ];
    final events = await SseDecoder().bind(Stream.value(bytes)).toList();
    expect(events.single.data, 'ok\ufffd');
  });

  test('only_one_leading_bom_is_stripped', () async {
    final events = await _decode(['\ufeff\ufeffdata: x\n\ndata: ok\n\n']);
    expect(events.single.data, 'ok');
  });

  test('retry_hints_that_overflow_duration_are_ignored', () async {
    final retries = <Duration>[];
    await _decode([
      'retry: 9223372036854776\nretry: 250\n\n',
    ], onRetry: retries.add);
    expect(retries, [const Duration(milliseconds: 250)]);
  });

  test('line_and_event_caps_count_utf8_bytes', () async {
    expect(
      (await _decode(['data: 🙂\n\n'], maxEventBytes: 10)).single.data,
      '🙂',
    );
    await expectLater(
      _decode(['data: 🙂\n\n'], maxEventBytes: 9),
      throwsA(isA<SseProtocolError>()),
    );
    await expectLater(
      _decode(['data: ü\ndata: ü\n\n'], maxEventBytes: 15),
      throwsA(isA<SseProtocolError>()),
    );
  });

  test('wire_example_decodes_state_reset_and_reauth_events', () async {
    final retries = <Duration>[];
    final events = await _decode([
      'retry: 5000\n\n',
      'event: state\nid: 4713\ndata: {"@type":"StateChange"}\n\n',
      ': hb\n\n',
      'event: reset\nid: 9120\ndata: {"@type":"Reset"}\n\n',
      'event: reauth\ndata: {"@type":"Reauth"}\n\n',
    ], onRetry: retries.add);
    expect(retries, [const Duration(seconds: 5)]);
    expect(events.map((e) => (e.event, e.id)), [
      ('state', '4713'),
      ('reset', '9120'),
      ('reauth', '9120'),
    ]);
    expect(events.first.data, '{"@type":"StateChange"}');
  });

  test('comments_are_reported_but_never_dispatched', () async {
    var comments = 0;
    final events = await SseDecoder(onComment: () => comments++)
        .bind(_chunks([': hb\n\ndata: x\n\n: hb\n']))
        .toList();
    expect(comments, 2);
    expect(events.map((e) => e.data), ['x']);
  });

  test('events_split_across_chunks_and_multibyte_characters_decode', () async {
    final bytes = utf8.encode('event: state\ndata: grüße\n\n');
    final cut = bytes.indexOf(0xC3) + 1;
    final events = await SseDecoder(maxEventBytes: 1024)
        .bind(Stream.fromIterable([bytes.sublist(0, cut), bytes.sublist(cut)]))
        .toList();
    expect(events.single.data, 'grüße');
  });

  test('crlf_cr_and_lf_line_endings_and_a_leading_bom_are_accepted', () async {
    final events = await _decode([
      '﻿event: a\r\ndata: 1\r\n\r\n',
      'event: b\rdata: 2\r\r',
      'event: c\ndata: 3\n\n',
    ]);
    expect(events.map((e) => (e.event, e.data)), [
      ('a', '1'),
      ('b', '2'),
      ('c', '3'),
    ]);
  });

  test(
    'multiple_data_lines_join_with_newline_and_one_space_is_stripped',
    () async {
      final events = await _decode(['data:  x\ndata\ndata: y\n\n']);
      expect(events.single.data, ' x\n\ny');
      expect(events.single.event, 'message');
    },
  );

  test('an_event_without_data_is_not_dispatched', () async {
    final events = await _decode(['event: state\n\ndata: x\n\n']);
    expect(events.single.event, 'message');
  });

  test('an_id_with_nul_is_ignored_and_retry_needs_digits', () async {
    final retries = <Duration>[];
    final events = await _decode([
      'id: a\u0000b\ndata: x\n\n',
      'retry: soon\nretry: 250\ndata: y\n\n',
    ], onRetry: retries.add);
    expect(events.map((e) => e.id), [null, null]);
    expect(retries, [const Duration(milliseconds: 250)]);
  });

  test('an_unfinished_event_at_end_of_stream_is_dropped', () async {
    final events = await _decode(['data: done\n\ndata: cut']);
    expect(events.map((e) => e.data), ['done']);
  });

  test(
    'an_event_over_the_cap_fails_the_stream_with_a_protocol_error',
    () async {
      await expectLater(
        _decode(['data: ${'x' * 200}\n\n'], maxEventBytes: 100),
        throwsA(isA<SseProtocolError>()),
      );
      await expectLater(
        _decode([
          'data: ${'x' * 60}\n',
          'data: ${'y' * 60}\n\n',
        ], maxEventBytes: 100),
        throwsA(isA<SseProtocolError>()),
      );
      await expectLater(
        _decode(['x' * 200], maxEventBytes: 100),
        throwsA(isA<SseProtocolError>()),
      );
    },
  );
}
