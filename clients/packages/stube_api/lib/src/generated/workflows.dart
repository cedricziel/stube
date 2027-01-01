// GENERATED CODE - DO NOT MODIFY BY HAND.
// Generated from server/openapi.json by stube_api_gen.

// ignore_for_file: type=lint

import '../runtime/stube_client.dart';

class WorkflowsApi {
  const WorkflowsApi(this._client);

  final StubeClient _client;

  /// createRule
  Future<Object> createRule({
    String? ifMatch,
    required Map<String, dynamic> body,
  }) => _client.post<Object>(
    '/api/workflows/v1/rules',
    body: body,
    ifMatch: ifMatch,
    decode: (json) => json as Object,
  );

  /// disableRule
  Future<Object> disableRule({required String id, String? ifMatch}) =>
      _client.post<Object>(
        '/api/workflows/v1/rules/${id}/disable',
        ifMatch: ifMatch,
        decode: (json) => json as Object,
      );

  /// enableRule
  Future<Object> enableRule({
    required String id,
    String? ifMatch,
    required Map<String, dynamic> body,
  }) => _client.post<Object>(
    '/api/workflows/v1/rules/${id}/enable',
    body: body,
    ifMatch: ifMatch,
    decode: (json) => json as Object,
  );

  /// getRule
  Future<Object> getRule({required String id}) => _client.get<Object>(
    '/api/workflows/v1/rules/${id}',
    decode: (json) => json as Object,
  );

  /// getRun
  Future<Object> getRun({required String id}) => _client.get<Object>(
    '/api/workflows/v1/runs/${id}',
    decode: (json) => json as Object,
  );

  /// listRuleRuns
  Future<Object> listRuleRuns({
    required String id,
    String? cursor,
    int? limit,
  }) => _client.get<Object>(
    '/api/workflows/v1/rules/${id}/runs',
    query: {'cursor': cursor?.toString(), 'limit': limit?.toString()},
    decode: (json) => json as Object,
  );

  /// listRules
  Future<Object> listRules({String? cursor, int? limit}) => _client.get<Object>(
    '/api/workflows/v1/rules',
    query: {'cursor': cursor?.toString(), 'limit': limit?.toString()},
    decode: (json) => json as Object,
  );

  /// retryRun
  Future<Object> retryRun({required String id}) => _client.post<Object>(
    '/api/workflows/v1/runs/${id}/retry',
    decode: (json) => json as Object,
  );

  /// updateRule
  Future<Object> updateRule({
    required String id,
    String? ifMatch,
    required Map<String, dynamic> body,
  }) => _client.put<Object>(
    '/api/workflows/v1/rules/${id}',
    body: body,
    ifMatch: ifMatch,
    decode: (json) => json as Object,
  );
}
