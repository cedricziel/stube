// GENERATED CODE - DO NOT MODIFY BY HAND.
// Generated from server/openapi.json by stube_api_gen.

// ignore_for_file: type=lint

import '../runtime/stube_client.dart';
import 'models.dart';

class AdminApi {
  const AdminApi(this._client);

  final StubeClient _client;

  /// listAdminMounts
  Future<AdminMounts> listAdminMounts() => _client.get<AdminMounts>(
    '/api/v1/admin/files/mounts',
    decode: (json) => AdminMounts.fromJson(json as Map<String, dynamic>),
  );

  /// setAdminMountHouseholds
  Future<AdminMount> setAdminMountHouseholds({
    required String id,
    required HouseholdList body,
  }) => _client.put<AdminMount>(
    '/api/v1/admin/files/mounts/${id}/households',
    body: body.toJson(),
    decode: (json) => AdminMount.fromJson(json as Map<String, dynamic>),
  );
}
