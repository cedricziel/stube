// GENERATED CODE - DO NOT MODIFY BY HAND.
// Generated from server/openapi.json by stube_api_gen.

// ignore_for_file: type=lint

import 'dart:async';

import '../runtime/stube_client.dart';
import 'models.dart';

class ContactsApi {
  const ContactsApi(this._client);

  final StubeClient _client;

  /// createContactBook
  Future<ContactBook> createContactBook({required ContactBookName body}) =>
      _client.post<ContactBook>(
        '/api/contacts/v1/books',
        body: body.toJson(),
        decode: (json) => ContactBook.fromJson(json as Map<String, dynamic>),
      );

  /// createSharedContact
  Future<Object> createSharedContact({required ContactCreate body}) =>
      _client.post<Object>(
        '/api/contacts/v1/cards',
        body: body.toJson(),
        decode: (json) => json as Object,
      );

  /// deleteContactBook
  Future<void> deleteContactBook({required String id}) =>
      _client.delete<void>('/api/contacts/v1/books/${id}');

  /// exportContacts
  Future<Stream<List<int>>> exportContacts({required String id}) =>
      _client.getStream('/api/contacts/v1/books/${id}/export');

  /// getContact
  Future<ContactCard> getContact({required String name, String? book}) =>
      _client.get<ContactCard>(
        '/api/contacts/v1/cards/${name}',
        query: {'book': book?.toString()},
        decode: (json) => ContactCard.fromJson(json as Map<String, dynamic>),
      );

  /// getContactPhoto
  Future<void> getContactPhoto({required String name, String? book}) =>
      _client.get<void>(
        '/api/contacts/v1/cards/${name}/photo',
        query: {'book': book?.toString()},
      );

  /// listContactBooks
  Future<ContactBooks> listContactBooks({bool? deleted}) =>
      _client.get<ContactBooks>(
        '/api/contacts/v1/books',
        query: {'deleted': deleted?.toString()},
        decode: (json) => ContactBooks.fromJson(json as Map<String, dynamic>),
      );

  /// listContactDeletions
  Future<ContactDeletionPage> listContactDeletions({
    required String id,
    String? cursor,
    int? limit,
  }) => _client.get<ContactDeletionPage>(
    '/api/contacts/v1/books/${id}/deletions',
    query: {'cursor': cursor?.toString(), 'limit': limit?.toString()},
    decode: (json) =>
        ContactDeletionPage.fromJson(json as Map<String, dynamic>),
  );

  /// listContactDeletions, all pages.
  Stream<ContactDeletion> listContactDeletionsAll({
    required String id,
    String? cursor,
    int? limit,
  }) => _client.pages(
    '/api/contacts/v1/books/${id}/deletions',
    query: {'cursor': cursor?.toString(), 'limit': limit?.toString()},
    item: (json) => ContactDeletion.fromJson(json as Map<String, dynamic>),
  );

  /// listSharedContacts
  Future<Object> listSharedContacts({
    String? cursor,
    int? limit,
    String? q,
    String? book,
  }) => _client.get<Object>(
    '/api/contacts/v1/cards',
    query: {
      'cursor': cursor?.toString(),
      'limit': limit?.toString(),
      'q': q?.toString(),
      'book': book?.toString(),
    },
    decode: (json) => json as Object,
  );

  /// moveContact
  Future<ContactMoved> moveContact({
    required String name,
    String? book,
    String? ifMatch,
    required ContactMove body,
  }) => _client.post<ContactMoved>(
    '/api/contacts/v1/cards/${name}/move',
    query: {'book': book?.toString()},
    body: body.toJson(),
    ifMatch: ifMatch,
    decode: (json) => ContactMoved.fromJson(json as Map<String, dynamic>),
  );

  /// renameContactBook
  Future<ContactBook> renameContactBook({
    required String id,
    required ContactBookName body,
  }) => _client.patch<ContactBook>(
    '/api/contacts/v1/books/${id}',
    body: body.toJson(),
    decode: (json) => ContactBook.fromJson(json as Map<String, dynamic>),
  );

  /// restoreContact
  Future<ContactCard> restoreContact({
    required String id,
    required String deletion,
    String? ifMatch,
  }) => _client.post<ContactCard>(
    '/api/contacts/v1/books/${id}/deletions/${deletion}/restore',
    ifMatch: ifMatch,
    decode: (json) => ContactCard.fromJson(json as Map<String, dynamic>),
  );

  /// restoreContactBook
  Future<ContactBook> restoreContactBook({required String id}) =>
      _client.post<ContactBook>(
        '/api/contacts/v1/books/${id}/restore',
        decode: (json) => ContactBook.fromJson(json as Map<String, dynamic>),
      );

  /// takeOverContactBook
  Future<ContactBook> takeOverContactBook({required String id}) =>
      _client.post<ContactBook>(
        '/api/contacts/v1/books/${id}/take-over',
        decode: (json) => ContactBook.fromJson(json as Map<String, dynamic>),
      );

  /// updateContact
  Future<ContactCard> updateContact({
    required String name,
    String? book,
    String? ifMatch,
    required ContactChange body,
  }) => _client.patch<ContactCard>(
    '/api/contacts/v1/cards/${name}',
    query: {'book': book?.toString()},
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
