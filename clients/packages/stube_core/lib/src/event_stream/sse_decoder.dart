import 'dart:async';
import 'dart:convert';

/// One dispatched Server-Sent Event.
final class SseEvent {
  /// Creates an event.
  const SseEvent({required this.event, required this.data, this.id});

  /// The `event:` name; `message` when the event named none.
  final String event;

  /// The `data:` lines joined with a newline.
  final String data;

  /// The last `id:` seen on this connection when the event was dispatched.
  final String? id;
}

/// The peer sent more than [SseDecoder.maxEventBytes] in one event, or in one line.
final class SseProtocolError implements Exception {
  /// Creates the error.
  const SseProtocolError(this.message);

  /// What went wrong.
  final String message;

  @override
  String toString() => 'SseProtocolError: $message';
}

/// Decodes a `text/event-stream` body per the HTML living standard's event stream interpretation.
///
/// Comments (heartbeats) are not events: they only reach [onComment]. An event
/// without `data:` is not dispatched, and an unfinished event at the end of the stream is
/// dropped. One decoder serves one connection, because the last event ID persists across events.
final class SseDecoder {
  /// Creates a decoder that reports `retry:` hints to [onRetry].
  SseDecoder({this.onRetry, this.onComment, this.maxEventBytes = 256 * 1024});

  /// Called for each valid `retry:` field, as soon as its line is read.
  final void Function(Duration retry)? onRetry;

  /// Called for each comment line, which servers use as a heartbeat.
  final void Function()? onComment;

  /// The most bytes one event, or one line, may take.
  final int maxEventBytes;

  var _event = '';
  final _data = StringBuffer();
  var _hasData = false;
  var _size = 0;
  String? _lastEventId;
  var _line = StringBuffer();
  var _lineSize = 0;
  var _afterCr = false;

  /// The events of [bytes], in order; it fails with [SseProtocolError] past the cap.
  Stream<SseEvent> bind(Stream<List<int>> bytes) async* {
    await for (final text in bytes.transform(
      const Utf8Decoder(allowMalformed: true),
    )) {
      yield* Stream.fromIterable(_feed(text));
    }
  }

  Iterable<SseEvent> _feed(String text) sync* {
    for (final unit in text.runes) {
      if (_afterCr) {
        _afterCr = false;
        if (unit == 0x0A) continue;
      }
      if (unit == 0x0A || unit == 0x0D) {
        _afterCr = unit == 0x0D;
        final event = _endLine();
        if (event != null) yield event;
        continue;
      }
      _lineSize += switch (unit) {
        <= 0x7f => 1,
        <= 0x7ff => 2,
        <= 0xffff => 3,
        _ => 4,
      };
      if (_lineSize > maxEventBytes) {
        throw const SseProtocolError('line is too long');
      }
      _line.writeCharCode(unit);
    }
  }

  SseEvent? _endLine() {
    final line = _line.toString();
    _line = StringBuffer();
    final lineBytes = _lineSize;
    _lineSize = 0;
    if (line.isEmpty) return _dispatch();
    if (line.startsWith(':')) {
      onComment?.call();
      return null;
    }
    final colon = line.indexOf(':');
    final field = colon < 0 ? line : line.substring(0, colon);
    var value = colon < 0 ? '' : line.substring(colon + 1);
    if (value.startsWith(' ')) value = value.substring(1);
    _size += lineBytes;
    if (_size > maxEventBytes) {
      throw const SseProtocolError('event is too large');
    }
    switch (field) {
      case 'event':
        _event = value;
      case 'data':
        if (_hasData) _data.write('\n');
        _data.write(value);
        _hasData = true;
      case 'id':
        if (!value.contains('\u0000')) _lastEventId = value;
      case 'retry':
        if (value.isNotEmpty && RegExp(r'^\d+$').hasMatch(value)) {
          final millis = int.tryParse(value);
          // Duration stores microseconds in a signed 64-bit integer.
          const maxMillis =
              0x7fffffffffffffff ~/ Duration.microsecondsPerMillisecond;
          if (millis != null && millis <= maxMillis) {
            onRetry?.call(Duration(milliseconds: millis));
          }
        }
    }
    return null;
  }

  SseEvent? _dispatch() {
    final event = _hasData
        ? SseEvent(
            event: _event.isEmpty ? 'message' : _event,
            data: _data.toString(),
            id: _lastEventId,
          )
        : null;
    _event = '';
    _data.clear();
    _hasData = false;
    _size = 0;
    return event;
  }
}
