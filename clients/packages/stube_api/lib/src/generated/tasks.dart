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

  /// addShoppingItems
  Future<AddedShoppingItems> addShoppingItems({
    required AddShoppingItems body,
  }) => _client.post<AddedShoppingItems>(
    '/api/tasks/v1/shopping/batch',
    body: body.toJson(),
    decode: (json) => AddedShoppingItems.fromJson(json as Map<String, dynamic>),
  );

  /// clearCompletedTasks
  Future<TaskDeletion> clearCompletedTasks({
    required ClearCompletedTasks body,
  }) => _client.post<TaskDeletion>(
    '/api/tasks/v1/shopping/clear-completed',
    body: body.toJson(),
    decode: (json) => TaskDeletion.fromJson(json as Map<String, dynamic>),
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

  /// createTaskList
  Future<TaskList> createTaskList({required CreateTaskList body}) =>
      _client.post<TaskList>(
        '/api/tasks/v1/lists',
        body: body.toJson(),
        decode: (json) => TaskList.fromJson(json as Map<String, dynamic>),
      );

  /// deleteChore
  Future<TaskDeletion> deleteChore({
    required String id,
    required int revision,
  }) => _client.delete<TaskDeletion>(
    '/api/tasks/v1/chores/${id}',
    query: {'revision': revision.toString()},
    decode: (json) => TaskDeletion.fromJson(json as Map<String, dynamic>),
  );

  /// deleteShoppingItem
  Future<TaskDeletion> deleteShoppingItem({
    required String id,
    required int revision,
  }) => _client.delete<TaskDeletion>(
    '/api/tasks/v1/shopping/${id}',
    query: {'revision': revision.toString()},
    decode: (json) => TaskDeletion.fromJson(json as Map<String, dynamic>),
  );

  /// deleteTaskList
  Future<DeletedTaskList> deleteTaskList({
    required String id,
    required int revision,
  }) => _client.delete<DeletedTaskList>(
    '/api/tasks/v1/lists/${id}',
    query: {'revision': revision.toString()},
    decode: (json) => DeletedTaskList.fromJson(json as Map<String, dynamic>),
  );

  /// editChore
  Future<WeeklyChore> editChore({
    required String id,
    required EditChore body,
  }) => _client.put<WeeklyChore>(
    '/api/tasks/v1/chores/${id}',
    body: body.toJson(),
    decode: (json) => WeeklyChore.fromJson(json as Map<String, dynamic>),
  );

  /// listChores
  Future<ChorePage> listChores({String? listId, String? cursor, int? limit}) =>
      _client.get<ChorePage>(
        '/api/tasks/v1/chores',
        query: {
          'list_id': listId?.toString(),
          'cursor': cursor?.toString(),
          'limit': limit?.toString(),
        },
        decode: (json) => ChorePage.fromJson(json as Map<String, dynamic>),
      );

  /// listChores, all pages.
  Stream<WeeklyChore> listChoresAll({
    String? listId,
    String? cursor,
    int? limit,
  }) => _client.pages(
    '/api/tasks/v1/chores',
    query: {
      'list_id': listId?.toString(),
      'cursor': cursor?.toString(),
      'limit': limit?.toString(),
    },
    item: (json) => WeeklyChore.fromJson(json as Map<String, dynamic>),
  );

  /// listDueChores
  Future<DueChorePage> listDueChores({
    required String by,
    String? cursor,
    int? limit,
  }) => _client.get<DueChorePage>(
    '/api/tasks/v1/chores/due',
    query: {
      'by': by.toString(),
      'cursor': cursor?.toString(),
      'limit': limit?.toString(),
    },
    decode: (json) => DueChorePage.fromJson(json as Map<String, dynamic>),
  );

  /// listDueChores, all pages.
  Stream<DueChore> listDueChoresAll({
    required String by,
    String? cursor,
    int? limit,
  }) => _client.pages(
    '/api/tasks/v1/chores/due',
    query: {
      'by': by.toString(),
      'cursor': cursor?.toString(),
      'limit': limit?.toString(),
    },
    item: (json) => DueChore.fromJson(json as Map<String, dynamic>),
  );

  /// listShopping
  Future<ShoppingPage> listShopping({
    String? listId,
    String? cursor,
    int? limit,
  }) => _client.get<ShoppingPage>(
    '/api/tasks/v1/shopping',
    query: {
      'list_id': listId?.toString(),
      'cursor': cursor?.toString(),
      'limit': limit?.toString(),
    },
    decode: (json) => ShoppingPage.fromJson(json as Map<String, dynamic>),
  );

  /// listShopping, all pages.
  Stream<ShoppingItem> listShoppingAll({
    String? listId,
    String? cursor,
    int? limit,
  }) => _client.pages(
    '/api/tasks/v1/shopping',
    query: {
      'list_id': listId?.toString(),
      'cursor': cursor?.toString(),
      'limit': limit?.toString(),
    },
    item: (json) => ShoppingItem.fromJson(json as Map<String, dynamic>),
  );

  /// listTaskDeletions
  Future<RecentDeletionPage> listTaskDeletions({
    required String id,
    String? cursor,
    int? limit,
  }) => _client.get<RecentDeletionPage>(
    '/api/tasks/v1/lists/${id}/deletions',
    query: {'cursor': cursor?.toString(), 'limit': limit?.toString()},
    decode: (json) => RecentDeletionPage.fromJson(json as Map<String, dynamic>),
  );

  /// listTaskDeletions, all pages.
  Stream<RecentDeletion> listTaskDeletionsAll({
    required String id,
    String? cursor,
    int? limit,
  }) => _client.pages(
    '/api/tasks/v1/lists/${id}/deletions',
    query: {'cursor': cursor?.toString(), 'limit': limit?.toString()},
    item: (json) => RecentDeletion.fromJson(json as Map<String, dynamic>),
  );

  /// listTaskLists
  Future<TaskListPage> listTaskLists({
    String? cursor,
    int? limit,
    bool? deleted,
  }) => _client.get<TaskListPage>(
    '/api/tasks/v1/lists',
    query: {
      'cursor': cursor?.toString(),
      'limit': limit?.toString(),
      'deleted': deleted?.toString(),
    },
    decode: (json) => TaskListPage.fromJson(json as Map<String, dynamic>),
  );

  /// listTaskLists, all pages.
  Stream<TaskList> listTaskListsAll({
    String? cursor,
    int? limit,
    bool? deleted,
  }) => _client.pages(
    '/api/tasks/v1/lists',
    query: {
      'cursor': cursor?.toString(),
      'limit': limit?.toString(),
      'deleted': deleted?.toString(),
    },
    item: (json) => TaskList.fromJson(json as Map<String, dynamic>),
  );

  /// moveChore
  Future<WeeklyChore> moveChore({required String id, required MoveTask body}) =>
      _client.post<WeeklyChore>(
        '/api/tasks/v1/chores/${id}/move',
        body: body.toJson(),
        decode: (json) => WeeklyChore.fromJson(json as Map<String, dynamic>),
      );

  /// moveShoppingItem
  Future<ShoppingItem> moveShoppingItem({
    required String id,
    required MoveTask body,
  }) => _client.post<ShoppingItem>(
    '/api/tasks/v1/shopping/${id}/move',
    body: body.toJson(),
    decode: (json) => ShoppingItem.fromJson(json as Map<String, dynamic>),
  );

  /// renameShoppingItem
  Future<ShoppingItem> renameShoppingItem({
    required String id,
    required RenameShoppingItem body,
  }) => _client.put<ShoppingItem>(
    '/api/tasks/v1/shopping/${id}',
    body: body.toJson(),
    decode: (json) => ShoppingItem.fromJson(json as Map<String, dynamic>),
  );

  /// renameTaskList
  Future<TaskList> renameTaskList({
    required String id,
    required RenameTaskList body,
  }) => _client.put<TaskList>(
    '/api/tasks/v1/lists/${id}',
    body: body.toJson(),
    decode: (json) => TaskList.fromJson(json as Map<String, dynamic>),
  );

  /// restoreTaskList
  Future<TaskList> restoreTaskList({required String id}) =>
      _client.post<TaskList>(
        '/api/tasks/v1/lists/${id}/restore',
        decode: (json) => TaskList.fromJson(json as Map<String, dynamic>),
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

  /// takeOverTaskList
  Future<TaskList> takeOverTaskList({required String id}) =>
      _client.post<TaskList>(
        '/api/tasks/v1/lists/${id}/take-over',
        decode: (json) => TaskList.fromJson(json as Map<String, dynamic>),
      );

  /// undoTaskDeletion
  Future<RestoredTasks> undoTaskDeletion({required String id}) =>
      _client.post<RestoredTasks>(
        '/api/tasks/v1/deletions/${id}/restore',
        decode: (json) => RestoredTasks.fromJson(json as Map<String, dynamic>),
      );
}
