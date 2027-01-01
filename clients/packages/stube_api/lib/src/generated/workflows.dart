// GENERATED CODE - DO NOT MODIFY BY HAND.
// Generated from server/openapi.json by stube_api_gen.

// ignore_for_file: type=lint

import '../runtime/stube_client.dart';

class WorkflowsApi {
  const WorkflowsApi(this._client);

  final StubeClient _client;

  /// createRule
  Future<Object> createRule({required Map<String, dynamic> body}) =>
      _client.post<Object>(
        '/api/workflows/v1/rules',
        body: body,
        decode: (json) => json as Object,
      );

  /// getRule
  Future<Object> getRule({required String id}) => _client.get<Object>(
    '/api/workflows/v1/rules/${id}',
    decode: (json) => json as Object,
  );

  /// listRules
  Future<Object> listRules({String? cursor, int? limit}) => _client.get<Object>(
    '/api/workflows/v1/rules',
    query: {'cursor': cursor?.toString(), 'limit': limit?.toString()},
    decode: (json) => json as Object,
  );
}
