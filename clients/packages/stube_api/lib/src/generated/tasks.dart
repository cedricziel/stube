// GENERATED CODE - DO NOT MODIFY BY HAND.
// Generated from server/openapi.json by stube_api_gen.

// ignore_for_file: type=lint

import '../runtime/stube_client.dart';
import 'models.dart';

class TasksApi {
  const TasksApi(this._client);

  final StubeClient _client;

  /// addChore
  Future<WeeklyChore> addChore({required AddChore body}) =>
      _client.post<WeeklyChore>(
        '/api/tasks/v1/chores',
        body: body.toJson(),
        decode: (json) => WeeklyChore.fromJson(json as Map<String, dynamic>),
      );

  /// addShoppingItem
  Future<ShoppingItem> addShoppingItem({required AddShoppingItem body}) =>
      _client.post<ShoppingItem>(
        '/api/tasks/v1/shopping',
        body: body.toJson(),
        decode: (json) => ShoppingItem.fromJson(json as Map<String, dynamic>),
      );

  /// completeChore
  Future<WeeklyChore> completeChore({
    required String id,
    required CompleteChore body,
  }) => _client.post<WeeklyChore>(
    '/api/tasks/v1/chores/${id}/complete',
    body: body.toJson(),
    decode: (json) => WeeklyChore.fromJson(json as Map<String, dynamic>),
  );

  /// listChores
  Future<ChorePage> listChores({String? cursor, int? limit}) =>
      _client.get<ChorePage>(
        '/api/tasks/v1/chores',
        query: {'cursor': cursor?.toString(), 'limit': limit?.toString()},
        decode: (json) => ChorePage.fromJson(json as Map<String, dynamic>),
      );

  /// listChores, all pages.
  Stream<WeeklyChore> listChoresAll({String? cursor, int? limit}) =>
      _client.pages(
        '/api/tasks/v1/chores',
        query: {'cursor': cursor?.toString(), 'limit': limit?.toString()},
        item: (json) => WeeklyChore.fromJson(json as Map<String, dynamic>),
      );

  /// listShopping
  Future<ShoppingPage> listShopping({String? cursor, int? limit}) =>
      _client.get<ShoppingPage>(
        '/api/tasks/v1/shopping',
        query: {'cursor': cursor?.toString(), 'limit': limit?.toString()},
        decode: (json) => ShoppingPage.fromJson(json as Map<String, dynamic>),
      );

  /// listShopping, all pages.
  Stream<ShoppingItem> listShoppingAll({String? cursor, int? limit}) =>
      _client.pages(
        '/api/tasks/v1/shopping',
        query: {'cursor': cursor?.toString(), 'limit': limit?.toString()},
        item: (json) => ShoppingItem.fromJson(json as Map<String, dynamic>),
      );

  /// setShoppingChecked
  Future<ShoppingItem> setShoppingChecked({
    required String id,
    required SetShoppingChecked body,
  }) => _client.put<ShoppingItem>(
    '/api/tasks/v1/shopping/${id}/checked',
    body: body.toJson(),
    decode: (json) => ShoppingItem.fromJson(json as Map<String, dynamic>),
  );
}
