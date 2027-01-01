// GENERATED CODE - DO NOT MODIFY BY HAND.
// Generated from server/openapi.json by stube_api_gen.

// ignore_for_file: type=lint

import 'dart:async';

import '../runtime/stube_client.dart';
import 'models.dart';

class CalendarApi {
  const CalendarApi(this._client);

  final StubeClient _client;

  /// createCalendar
  Future<CalendarInfo> createCalendar({required CalendarDraft body}) =>
      _client.post<CalendarInfo>(
        '/api/calendar/v1/calendars',
        body: body.toJson(),
        decode: (json) => CalendarInfo.fromJson(json as Map<String, dynamic>),
      );

  /// createCalendarEvent
  Future<CalendarSavedEvent> createCalendarEvent({
    String? ifMatch,
    required CalendarEventFields body,
  }) => _client.post<CalendarSavedEvent>(
    '/api/calendar/v1/events',
    body: body.toJson(),
    ifMatch: ifMatch,
    decode: (json) => CalendarSavedEvent.fromJson(json as Map<String, dynamic>),
  );

  /// createSubscription
  Future<CalendarInfo> createSubscription({required SubscriptionDraft body}) =>
      _client.post<CalendarInfo>(
        '/api/calendar/v1/subscriptions',
        body: body.toJson(),
        decode: (json) => CalendarInfo.fromJson(json as Map<String, dynamic>),
      );

  /// deleteCalendar
  Future<void> deleteCalendar({required String id}) =>
      _client.delete<void>('/api/calendar/v1/calendars/${id}');

  /// exportCalendar
  Future<Stream<List<int>>> exportCalendar({required String id}) =>
      _client.getStream('/api/calendar/v1/calendars/${id}/export');

  /// getCalendarEvent
  Future<CalendarEvent> getCalendarEvent({
    required String id,
    String? recurrenceId,
    bool? andFollowing,
  }) => _client.get<CalendarEvent>(
    '/api/calendar/v1/events/${id}',
    query: {
      'recurrence_id': recurrenceId?.toString(),
      'and_following': andFollowing?.toString(),
    },
    decode: (json) => CalendarEvent.fromJson(json as Map<String, dynamic>),
  );

  /// listCalendarEvents
  Future<CalendarListing> listCalendarEvents() => _client.get<CalendarListing>(
    '/api/calendar/v1/events',
    decode: (json) => CalendarListing.fromJson(json as Map<String, dynamic>),
  );

  /// listCalendarOccurrences
  Future<CalendarOccurrences> listCalendarOccurrences({
    required String from,
    required String to,
    required String timeZone,
    String? calendar,
    bool? shown,
    String? cursor,
    int? limit,
  }) => _client.get<CalendarOccurrences>(
    '/api/calendar/v1/occurrences',
    query: {
      'from': from.toString(),
      'to': to.toString(),
      'time_zone': timeZone.toString(),
      'calendar': calendar?.toString(),
      'shown': shown?.toString(),
      'cursor': cursor?.toString(),
      'limit': limit?.toString(),
    },
    decode: (json) =>
        CalendarOccurrences.fromJson(json as Map<String, dynamic>),
  );

  /// listCalendarOccurrences, all pages.
  Stream<CalendarOccurrence> listCalendarOccurrencesAll({
    required String from,
    required String to,
    required String timeZone,
    String? calendar,
    bool? shown,
    String? cursor,
    int? limit,
  }) => _client.pages(
    '/api/calendar/v1/occurrences',
    query: {
      'from': from.toString(),
      'to': to.toString(),
      'time_zone': timeZone.toString(),
      'calendar': calendar?.toString(),
      'shown': shown?.toString(),
      'cursor': cursor?.toString(),
      'limit': limit?.toString(),
    },
    item: (json) => CalendarOccurrence.fromJson(json as Map<String, dynamic>),
  );

  /// listCalendars
  Future<CalendarCollections> listCalendars({bool? deleted}) =>
      _client.get<CalendarCollections>(
        '/api/calendar/v1/calendars',
        query: {'deleted': deleted?.toString()},
        decode: (json) =>
            CalendarCollections.fromJson(json as Map<String, dynamic>),
      );

  /// listEventDeletions
  Future<EventDeletionPage> listEventDeletions({
    required String id,
    String? cursor,
    int? limit,
  }) => _client.get<EventDeletionPage>(
    '/api/calendar/v1/calendars/${id}/deletions',
    query: {'cursor': cursor?.toString(), 'limit': limit?.toString()},
    decode: (json) => EventDeletionPage.fromJson(json as Map<String, dynamic>),
  );

  /// listEventDeletions, all pages.
  Stream<EventDeletion> listEventDeletionsAll({
    required String id,
    String? cursor,
    int? limit,
  }) => _client.pages(
    '/api/calendar/v1/calendars/${id}/deletions',
    query: {'cursor': cursor?.toString(), 'limit': limit?.toString()},
    item: (json) => EventDeletion.fromJson(json as Map<String, dynamic>),
  );

  /// moveCalendarEvent
  Future<CalendarMovedEvent> moveCalendarEvent({
    required String id,
    String? ifMatch,
    required CalendarMove body,
  }) => _client.post<CalendarMovedEvent>(
    '/api/calendar/v1/events/${id}/move',
    body: body.toJson(),
    ifMatch: ifMatch,
    decode: (json) => CalendarMovedEvent.fromJson(json as Map<String, dynamic>),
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

  /// refreshCalendar
  Future<CalendarInfo> refreshCalendar({required String id}) =>
      _client.post<CalendarInfo>(
        '/api/calendar/v1/calendars/${id}/refresh',
        decode: (json) => CalendarInfo.fromJson(json as Map<String, dynamic>),
      );

  /// restoreCalendar
  Future<CalendarInfo> restoreCalendar({required String id}) =>
      _client.post<CalendarInfo>(
        '/api/calendar/v1/calendars/${id}/restore',
        decode: (json) => CalendarInfo.fromJson(json as Map<String, dynamic>),
      );

  /// restoreCalendarEvent
  Future<CalendarRestoredEvent> restoreCalendarEvent({
    required String id,
    required String deletion,
    String? ifMatch,
  }) => _client.post<CalendarRestoredEvent>(
    '/api/calendar/v1/calendars/${id}/deletions/${deletion}/restore',
    ifMatch: ifMatch,
    decode: (json) =>
        CalendarRestoredEvent.fromJson(json as Map<String, dynamic>),
  );

  /// setCalendarAddress
  Future<CalendarInfo> setCalendarAddress({
    required String id,
    required AddressDraft body,
  }) => _client.put<CalendarInfo>(
    '/api/calendar/v1/calendars/${id}/address',
    body: body.toJson(),
    decode: (json) => CalendarInfo.fromJson(json as Map<String, dynamic>),
  );

  /// setCalendarDisplay
  Future<CalendarInfo> setCalendarDisplay({
    required String id,
    required CalendarDisplay body,
  }) => _client.patch<CalendarInfo>(
    '/api/calendar/v1/calendars/${id}/display',
    body: body.toJson(),
    decode: (json) => CalendarInfo.fromJson(json as Map<String, dynamic>),
  );

  /// takeOverCalendar
  Future<CalendarInfo> takeOverCalendar({required String id}) =>
      _client.post<CalendarInfo>(
        '/api/calendar/v1/calendars/${id}/take-over',
        decode: (json) => CalendarInfo.fromJson(json as Map<String, dynamic>),
      );

  /// updateCalendar
  Future<CalendarInfo> updateCalendar({
    required String id,
    required CalendarChange body,
  }) => _client.patch<CalendarInfo>(
    '/api/calendar/v1/calendars/${id}',
    body: body.toJson(),
    decode: (json) => CalendarInfo.fromJson(json as Map<String, dynamic>),
  );

  /// updateCalendarEvent
  Future<CalendarSavedEvent> updateCalendarEvent({
    required String id,
    String? ifMatch,
    required CalendarEventChange body,
  }) => _client.patch<CalendarSavedEvent>(
    '/api/calendar/v1/events/${id}',
    body: body.toJson(),
    ifMatch: ifMatch,
    decode: (json) => CalendarSavedEvent.fromJson(json as Map<String, dynamic>),
  );
}
