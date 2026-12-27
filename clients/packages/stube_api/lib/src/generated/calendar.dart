// GENERATED CODE - DO NOT MODIFY BY HAND.
// Generated from server/openapi.json by stube_api_gen.

// ignore_for_file: type=lint

import '../runtime/stube_client.dart';
import 'models.dart';

class CalendarApi {
  const CalendarApi(this._client);

  final StubeClient _client;

  /// getCalendarEvent
  Future<CalendarEvent> getCalendarEvent({required String id}) =>
      _client.get<CalendarEvent>(
        '/api/calendar/v1/events/${id}',
        decode: (json) => CalendarEvent.fromJson(json as Map<String, dynamic>),
      );

  /// listCalendarEvents
  Future<CalendarListing> listCalendarEvents() => _client.get<CalendarListing>(
    '/api/calendar/v1/events',
    decode: (json) => CalendarListing.fromJson(json as Map<String, dynamic>),
  );

  /// putCalendarEvent
  Future<CalendarRevision> putCalendarEvent({
    required String id,
    String? ifMatch,
    required CalendarImport body,
  }) => _client.put<CalendarRevision>(
    '/api/calendar/v1/events/${id}',
    body: body.toJson(),
    ifMatch: ifMatch,
    decode: (json) => CalendarRevision.fromJson(json as Map<String, dynamic>),
  );
}
