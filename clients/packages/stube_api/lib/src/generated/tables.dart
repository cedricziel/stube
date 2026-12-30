// GENERATED CODE - DO NOT MODIFY BY HAND.
// Generated from server/openapi.json by stube_api_gen.

// ignore_for_file: type=lint

import 'dart:async';

import '../runtime/stube_client.dart';
import 'models.dart';

class TablesApi {
  const TablesApi(this._client);

  final StubeClient _client;

  /// addTableField
  Future<HouseholdTable> addTableField({
    required String id,
    String? ifMatch,
    required NewTableField body,
  }) => _client.post<HouseholdTable>(
    '/api/tables/v1/tables/${id}/fields',
    body: body.toJson(),
    ifMatch: ifMatch,
    decode: (json) => HouseholdTable.fromJson(json as Map<String, dynamic>),
  );

  /// addTableRow
  Future<TableRow> addTableRow({
    required String id,
    String? ifMatch,
    required NewTableRow body,
  }) => _client.post<TableRow>(
    '/api/tables/v1/tables/${id}/rows',
    body: body.toJson(),
    ifMatch: ifMatch,
    decode: (json) => TableRow.fromJson(json as Map<String, dynamic>),
  );

  /// createTable
  Future<HouseholdTable> createTable({
    String? ifMatch,
    required TableTitle body,
  }) => _client.post<HouseholdTable>(
    '/api/tables/v1/tables',
    body: body.toJson(),
    ifMatch: ifMatch,
    decode: (json) => HouseholdTable.fromJson(json as Map<String, dynamic>),
  );

  /// deleteTableRow
  Future<DeletedTableRow> deleteTableRow({
    required String id,
    required String row,
    String? ifMatch,
  }) => _client.delete<DeletedTableRow>(
    '/api/tables/v1/tables/${id}/rows/${row}',
    ifMatch: ifMatch,
    decode: (json) => DeletedTableRow.fromJson(json as Map<String, dynamic>),
  );

  /// editTableRow
  Future<TableRow> editTableRow({
    required String id,
    required String row,
    String? ifMatch,
    required TablePatch body,
  }) => _client.patch<TableRow>(
    '/api/tables/v1/tables/${id}/rows/${row}',
    body: body.toJson(),
    ifMatch: ifMatch,
    decode: (json) => TableRow.fromJson(json as Map<String, dynamic>),
  );

  /// getTable
  Future<HouseholdTable> getTable({required String id}) =>
      _client.get<HouseholdTable>(
        '/api/tables/v1/tables/${id}',
        decode: (json) => HouseholdTable.fromJson(json as Map<String, dynamic>),
      );

  /// getTableApp
  Future<HouseholdApp> getTableApp({required String id}) =>
      _client.get<HouseholdApp>(
        '/api/tables/v1/apps/${id}',
        decode: (json) => HouseholdApp.fromJson(json as Map<String, dynamic>),
      );

  /// getTableRow
  Future<TableRow> getTableRow({required String id, required String row}) =>
      _client.get<TableRow>(
        '/api/tables/v1/tables/${id}/rows/${row}',
        decode: (json) => TableRow.fromJson(json as Map<String, dynamic>),
      );

  /// listTableApps
  Future<HouseholdAppListing> listTableApps() =>
      _client.get<HouseholdAppListing>(
        '/api/tables/v1/apps',
        decode: (json) =>
            HouseholdAppListing.fromJson(json as Map<String, dynamic>),
      );

  /// listTableMembers
  Future<TableMemberPage> listTableMembers({required String id}) =>
      _client.get<TableMemberPage>(
        '/api/tables/v1/tables/${id}/members',
        decode: (json) =>
            TableMemberPage.fromJson(json as Map<String, dynamic>),
      );

  /// listTableRows
  Future<TableRowPage> listTableRows({
    required String id,
    String? filterField,
    String? filterKind,
    String? filterValue,
    String? sortField,
    bool? descending,
    int? limit,
    String? cursor,
  }) => _client.get<TableRowPage>(
    '/api/tables/v1/tables/${id}/rows',
    query: {
      'filter_field': filterField?.toString(),
      'filter_kind': filterKind?.toString(),
      'filter_value': filterValue?.toString(),
      'sort_field': sortField?.toString(),
      'descending': descending?.toString(),
      'limit': limit?.toString(),
      'cursor': cursor?.toString(),
    },
    decode: (json) => TableRowPage.fromJson(json as Map<String, dynamic>),
  );

  /// listTableRows, all pages.
  Stream<TableRow> listTableRowsAll({
    required String id,
    String? filterField,
    String? filterKind,
    String? filterValue,
    String? sortField,
    bool? descending,
    int? limit,
    String? cursor,
  }) => _client.pages(
    '/api/tables/v1/tables/${id}/rows',
    query: {
      'filter_field': filterField?.toString(),
      'filter_kind': filterKind?.toString(),
      'filter_value': filterValue?.toString(),
      'sort_field': sortField?.toString(),
      'descending': descending?.toString(),
      'limit': limit?.toString(),
      'cursor': cursor?.toString(),
    },
    item: (json) => TableRow.fromJson(json as Map<String, dynamic>),
  );

  /// listTables
  Future<HouseholdTablePage> listTables() => _client.get<HouseholdTablePage>(
    '/api/tables/v1/tables',
    decode: (json) => HouseholdTablePage.fromJson(json as Map<String, dynamic>),
  );

  /// publishTableApp
  Future<HouseholdApp> publishTableApp({required NewHouseholdApp body}) =>
      _client.post<HouseholdApp>(
        '/api/tables/v1/apps',
        body: body.toJson(),
        decode: (json) => HouseholdApp.fromJson(json as Map<String, dynamic>),
      );

  /// readTable
  Future<Stream<List<int>>> readTable({required String id}) =>
      _client.getStream('/api/tables/v1/tables/${id}/export');

  /// renameTable
  Future<HouseholdTable> renameTable({
    required String id,
    String? ifMatch,
    required TableTitle body,
  }) => _client.patch<HouseholdTable>(
    '/api/tables/v1/tables/${id}',
    body: body.toJson(),
    ifMatch: ifMatch,
    decode: (json) => HouseholdTable.fromJson(json as Map<String, dynamic>),
  );

  /// renameTableField
  Future<HouseholdTable> renameTableField({
    required String id,
    required String field,
    String? ifMatch,
    required TableFieldName body,
  }) => _client.patch<HouseholdTable>(
    '/api/tables/v1/tables/${id}/fields/${field}',
    body: body.toJson(),
    ifMatch: ifMatch,
    decode: (json) => HouseholdTable.fromJson(json as Map<String, dynamic>),
  );

  /// revokeTable
  Future<HouseholdTable> revokeTable({
    required String id,
    required String account,
    String? ifMatch,
  }) => _client.delete<HouseholdTable>(
    '/api/tables/v1/tables/${id}/members/${account}',
    ifMatch: ifMatch,
    decode: (json) => HouseholdTable.fromJson(json as Map<String, dynamic>),
  );

  /// shareTable
  Future<HouseholdTable> shareTable({
    required String id,
    required String account,
    String? ifMatch,
    required TableGrant body,
  }) => _client.put<HouseholdTable>(
    '/api/tables/v1/tables/${id}/members/${account}',
    body: body.toJson(),
    ifMatch: ifMatch,
    decode: (json) => HouseholdTable.fromJson(json as Map<String, dynamic>),
  );

  /// unpublishTableApp
  Future<HouseholdApp> unpublishTableApp({required String id}) =>
      _client.delete<HouseholdApp>(
        '/api/tables/v1/apps/${id}',
        decode: (json) => HouseholdApp.fromJson(json as Map<String, dynamic>),
      );
}
