// GENERATED CODE - DO NOT MODIFY BY HAND.
// Generated from server/openapi.json by stube_api_gen.

// ignore_for_file: type=lint

import '../runtime/stube_client.dart';
import 'models.dart';

class ContactsApi {
  const ContactsApi(this._client);

  final StubeClient _client;

  /// createSharedContact
  Future<Object> createSharedContact({required ContactCreate body}) =>
      _client.post<Object>(
        '/api/contacts/v1/cards',
        body: body.toJson(),
        decode: (json) => json as Object,
      );

  /// getContact
  Future<ContactCard> getContact({required String name}) =>
      _client.get<ContactCard>(
        '/api/contacts/v1/cards/${name}',
        decode: (json) => ContactCard.fromJson(json as Map<String, dynamic>),
      );

  /// getContactPhoto
  Future<void> getContactPhoto({required String name}) =>
      _client.get<void>('/api/contacts/v1/cards/${name}/photo');

  /// listSharedContacts
  Future<Object> listSharedContacts({String? cursor, int? limit, String? q}) =>
      _client.get<Object>(
        '/api/contacts/v1/cards',
        query: {
          'cursor': cursor?.toString(),
          'limit': limit?.toString(),
          'q': q?.toString(),
        },
        decode: (json) => json as Object,
      );

  /// updateContact
  Future<ContactCard> updateContact({
    required String name,
    String? ifMatch,
    required ContactChange body,
  }) => _client.patch<ContactCard>(
    '/api/contacts/v1/cards/${name}',
    body: body.toJson(),
    ifMatch: ifMatch,
    decode: (json) => ContactCard.fromJson(json as Map<String, dynamic>),
  );

  /// updateSharedPhone
  Future<Object> updateSharedPhone({required Map<String, dynamic> body}) =>
      _client.put<Object>(
        '/api/contacts/v1/cards/phone',
        body: body,
        decode: (json) => json as Object,
      );
}
