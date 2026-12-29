// GENERATED CODE - DO NOT MODIFY BY HAND.
// Generated from server/openapi.json by stube_api_gen.

// ignore_for_file: type=lint

import '../runtime/stube_client.dart';
import 'models.dart';

class TablesApi {
  const TablesApi(this._client);

  final StubeClient _client;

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

  /// getTable
  Future<HouseholdTable> getTable({required String id}) =>
      _client.get<HouseholdTable>(
        '/api/tables/v1/tables/${id}',
        decode: (json) => HouseholdTable.fromJson(json as Map<String, dynamic>),
      );

  /// listTables
  Future<HouseholdTablePage> listTables() => _client.get<HouseholdTablePage>(
    '/api/tables/v1/tables',
    decode: (json) => HouseholdTablePage.fromJson(json as Map<String, dynamic>),
  );
}
