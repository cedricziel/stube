// GENERATED CODE - DO NOT MODIFY BY HAND.
// Generated from server/openapi.json by stube_api_gen.

// ignore_for_file: type=lint

import '../runtime/stube_client.dart';

class AdminApi {
  const AdminApi(this._client);

  final StubeClient _client;

  /// listAdminMounts
  Future<void> listAdminMounts() =>
      _client.get<void>('/api/v1/admin/files/mounts');

  /// setAdminMountHouseholds
  Future<void> setAdminMountHouseholds({required String id}) =>
      _client.put<void>('/api/v1/admin/files/mounts/${id}/households');
}
