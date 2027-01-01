// GENERATED CODE - DO NOT MODIFY BY HAND.
// Generated from server/openapi.json by stube_api_gen.

// ignore_for_file: type=lint

import '../runtime/stube_client.dart';
import 'models.dart';

class AdminApi {
  const AdminApi(this._client);

  final StubeClient _client;

  /// addAdminMount
  Future<AdminMount> addAdminMount({
    String? ifMatch,
    required AddFolder body,
  }) => _client.post<AdminMount>(
    '/api/v1/admin/files/mounts',
    body: body.toJson(),
    ifMatch: ifMatch,
    decode: (json) => AdminMount.fromJson(json as Map<String, dynamic>),
  );

  /// confirmAdminMount
  Future<AdminMount> confirmAdminMount({required String id, String? ifMatch}) =>
      _client.post<AdminMount>(
        '/api/v1/admin/files/mounts/${id}/confirm',
        ifMatch: ifMatch,
        decode: (json) => AdminMount.fromJson(json as Map<String, dynamic>),
      );

  /// coreAdminApproveModulePackage
  Future<ModulePackage> coreAdminApproveModulePackage({
    required String id,
    required ModulePackageApproval body,
  }) => _client.post<ModulePackage>(
    '/api/v1/admin/module-packages/${id}/approval',
    body: body.toJson(),
    decode: (json) => ModulePackage.fromJson(json as Map<String, dynamic>),
  );

  /// coreAdminCancelJob
  Future<AdminJobItem> coreAdminCancelJob({required String id}) =>
      _client.post<AdminJobItem>(
        '/api/v1/admin/jobs/${id}/cancel',
        decode: (json) => AdminJobItem.fromJson(json as Map<String, dynamic>),
      );

  /// coreAdminDiscardModulePackage
  Future<void> coreAdminDiscardModulePackage({required String id}) =>
      _client.delete<void>('/api/v1/admin/module-packages/${id}');

  /// coreAdminListAudit
  Future<InstanceAuditPage> coreAdminListAudit({String? cursor, int? limit}) =>
      _client.get<InstanceAuditPage>(
        '/api/v1/admin/audit',
        query: {'cursor': cursor?.toString(), 'limit': limit?.toString()},
        decode: (json) =>
            InstanceAuditPage.fromJson(json as Map<String, dynamic>),
      );

  /// coreAdminListAudit, all pages.
  Stream<InstanceAuditItem> coreAdminListAuditAll({
    String? cursor,
    int? limit,
  }) => _client.pages(
    '/api/v1/admin/audit',
    query: {'cursor': cursor?.toString(), 'limit': limit?.toString()},
    item: (json) => InstanceAuditItem.fromJson(json as Map<String, dynamic>),
  );

  /// coreAdminListJobs
  Future<AdminJobPage> coreAdminListJobs({
    String? household,
    String? state,
    String? queue,
    String? kind,
    String? cursor,
    int? limit,
  }) => _client.get<AdminJobPage>(
    '/api/v1/admin/jobs',
    query: {
      'household': household?.toString(),
      'state': state?.toString(),
      'queue': queue?.toString(),
      'kind': kind?.toString(),
      'cursor': cursor?.toString(),
      'limit': limit?.toString(),
    },
    decode: (json) => AdminJobPage.fromJson(json as Map<String, dynamic>),
  );

  /// coreAdminListJobs, all pages.
  Stream<AdminJobItem> coreAdminListJobsAll({
    String? household,
    String? state,
    String? queue,
    String? kind,
    String? cursor,
    int? limit,
  }) => _client.pages(
    '/api/v1/admin/jobs',
    query: {
      'household': household?.toString(),
      'state': state?.toString(),
      'queue': queue?.toString(),
      'kind': kind?.toString(),
      'cursor': cursor?.toString(),
      'limit': limit?.toString(),
    },
    item: (json) => AdminJobItem.fromJson(json as Map<String, dynamic>),
  );

  /// coreAdminListModulePackages
  Future<ModulePackages> coreAdminListModulePackages() =>
      _client.get<ModulePackages>(
        '/api/v1/admin/module-packages',
        decode: (json) => ModulePackages.fromJson(json as Map<String, dynamic>),
      );

  /// coreAdminRequestModulePackage
  Future<ModulePackage> coreAdminRequestModulePackage({
    required ModulePackageRequest body,
  }) => _client.post<ModulePackage>(
    '/api/v1/admin/module-packages',
    body: body.toJson(),
    decode: (json) => ModulePackage.fromJson(json as Map<String, dynamic>),
  );

  /// coreAdminRetryJob
  Future<AdminJobItem> coreAdminRetryJob({required String id}) =>
      _client.post<AdminJobItem>(
        '/api/v1/admin/jobs/${id}/retry',
        decode: (json) => AdminJobItem.fromJson(json as Map<String, dynamic>),
      );

  /// coreAdminStopModulePackage
  Future<void> coreAdminStopModulePackage({required String id}) =>
      _client.delete<void>('/api/v1/admin/module-packages/${id}/approval');

  /// createIdentityProvider
  Future<IdentityProvider> createIdentityProvider({
    required IdentityProviderRequest body,
  }) => _client.post<IdentityProvider>(
    '/api/v1/admin/identity-providers',
    body: body.toJson(),
    decode: (json) => IdentityProvider.fromJson(json as Map<String, dynamic>),
  );

  /// createRecoveryLink
  Future<CreatedRecoveryLink> createRecoveryLink({required String id}) =>
      _client.post<CreatedRecoveryLink>(
        '/api/v1/admin/accounts/${id}/recovery-link',
        decode: (json) =>
            CreatedRecoveryLink.fromJson(json as Map<String, dynamic>),
      );

  /// deleteIdentityProvider
  Future<void> deleteIdentityProvider({required String id}) =>
      _client.delete<void>('/api/v1/admin/identity-providers/${id}');

  /// getIdentityProvider
  Future<IdentityProvider> getIdentityProvider({required String id}) =>
      _client.get<IdentityProvider>(
        '/api/v1/admin/identity-providers/${id}',
        decode: (json) =>
            IdentityProvider.fromJson(json as Map<String, dynamic>),
      );

  /// listAccounts
  Future<AdminAccounts> listAccounts() => _client.get<AdminAccounts>(
    '/api/v1/admin/accounts',
    decode: (json) => AdminAccounts.fromJson(json as Map<String, dynamic>),
  );

  /// listAccounts, all pages.
  Stream<AdminAccount> listAccountsAll() => _client.pages(
    '/api/v1/admin/accounts',

    item: (json) => AdminAccount.fromJson(json as Map<String, dynamic>),
  );

  /// listAdminMounts
  Future<AdminMounts> listAdminMounts() => _client.get<AdminMounts>(
    '/api/v1/admin/files/mounts',
    decode: (json) => AdminMounts.fromJson(json as Map<String, dynamic>),
  );

  /// listHouseholds
  Future<AdminHouseholds> listHouseholds() => _client.get<AdminHouseholds>(
    '/api/v1/admin/households',
    decode: (json) => AdminHouseholds.fromJson(json as Map<String, dynamic>),
  );

  /// listHouseholds, all pages.
  Stream<AdminHousehold> listHouseholdsAll() => _client.pages(
    '/api/v1/admin/households',

    item: (json) => AdminHousehold.fromJson(json as Map<String, dynamic>),
  );

  /// listIdentityProviders
  Future<IdentityProviders> listIdentityProviders() =>
      _client.get<IdentityProviders>(
        '/api/v1/admin/identity-providers',
        decode: (json) =>
            IdentityProviders.fromJson(json as Map<String, dynamic>),
      );

  /// listMountRootFolders
  Future<HostFolders> listMountRootFolders({
    required String root,
    String? path,
  }) => _client.get<HostFolders>(
    '/api/v1/admin/files/mount-roots/${root}/folders',
    query: {'path': path?.toString()},
    decode: (json) => HostFolders.fromJson(json as Map<String, dynamic>),
  );

  /// listMountRoots
  Future<MountRoots> listMountRoots() => _client.get<MountRoots>(
    '/api/v1/admin/files/mount-roots',
    decode: (json) => MountRoots.fromJson(json as Map<String, dynamic>),
  );

  /// renameAdminMount
  Future<AdminMount> renameAdminMount({
    required String id,
    String? ifMatch,
    required RenameFolder body,
  }) => _client.put<AdminMount>(
    '/api/v1/admin/files/mounts/${id}',
    body: body.toJson(),
    ifMatch: ifMatch,
    decode: (json) => AdminMount.fromJson(json as Map<String, dynamic>),
  );

  /// revokeRecoveryLink
  Future<void> revokeRecoveryLink({required String id}) =>
      _client.delete<void>('/api/v1/admin/accounts/${id}/recovery-link');

  /// setAdminMountHouseholds
  Future<AdminMount> setAdminMountHouseholds({
    required String id,
    String? ifMatch,
    required HouseholdList body,
  }) => _client.put<AdminMount>(
    '/api/v1/admin/files/mounts/${id}/households',
    body: body.toJson(),
    ifMatch: ifMatch,
    decode: (json) => AdminMount.fromJson(json as Map<String, dynamic>),
  );

  /// updateIdentityProvider
  Future<IdentityProvider> updateIdentityProvider({
    required String id,
    required IdentityProviderChange body,
  }) => _client.put<IdentityProvider>(
    '/api/v1/admin/identity-providers/${id}',
    body: body.toJson(),
    decode: (json) => IdentityProvider.fromJson(json as Map<String, dynamic>),
  );
}
