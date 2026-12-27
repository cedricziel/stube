// GENERATED CODE - DO NOT MODIFY BY HAND.
// Generated from server/openapi.json by stube_api_gen.

// ignore_for_file: type=lint

import '../runtime/stube_client.dart';

class ContactsApi {
  const ContactsApi(this._client);

  final StubeClient _client;

  /// createSharedContact
  Future<Object> createSharedContact({required Map<String, dynamic> body}) =>
      _client.post<Object>(
        '/api/contacts/v1/cards',
        body: body,
        decode: (json) => json as Object,
      );

  /// listSharedContacts
  Future<Object> listSharedContacts({String? cursor, int? limit}) =>
      _client.get<Object>(
        '/api/contacts/v1/cards',
        query: {'cursor': cursor?.toString(), 'limit': limit?.toString()},
        decode: (json) => json as Object,
      );

  /// updateSharedPhone
  Future<Object> updateSharedPhone({required Map<String, dynamic> body}) =>
      _client.put<Object>(
        '/api/contacts/v1/cards/phone',
        body: body,
        decode: (json) => json as Object,
      );
}
