// GENERATED CODE - DO NOT MODIFY BY HAND.
// Generated from server/openapi.json by stube_api_gen.

// ignore_for_file: type=lint

import '../runtime/stube_client.dart';
import 'models.dart';

class CoreApi {
  const CoreApi(this._client);

  final StubeClient _client;

  /// acceptInvitation
  Future<void> acceptInvitation() =>
      _client.post<void>('/api/v1/invitations/accept');

  /// activity
  Future<ActivityPage> activity({String? object, int? limit, String? cursor}) =>
      _client.get<ActivityPage>(
        '/api/v1/activity',
        query: {
          'object': object?.toString(),
          'limit': limit?.toString(),
          'cursor': cursor?.toString(),
        },
        decode: (json) => ActivityPage.fromJson(json as Map<String, dynamic>),
      );

  /// appendUpload
  Future<void> appendUpload({required String uploadId}) =>
      _client.patch<void>('/api/v1/uploads/${uploadId}');

  /// cancelUpload
  Future<void> cancelUpload({required String uploadId}) =>
      _client.delete<void>('/api/v1/uploads/${uploadId}');

  /// checkAuthz
  Future<CheckResponse> checkAuthz({required CheckRequest body}) =>
      _client.post<CheckResponse>(
        '/api/v1/authz/check',
        body: body.toJson(),
        decode: (json) => CheckResponse.fromJson(json as Map<String, dynamic>),
      );

  /// checkBlobs
  Future<BlobCheckResponse> checkBlobs({required BlobCheckRequest body}) =>
      _client.post<BlobCheckResponse>(
        '/api/v1/blobs/check',
        body: body.toJson(),
        decode: (json) =>
            BlobCheckResponse.fromJson(json as Map<String, dynamic>),
      );

  /// coreCancelJob
  Future<JobItem> coreCancelJob({required String id}) => _client.post<JobItem>(
    '/api/v1/jobs/${id}/cancel',
    decode: (json) => JobItem.fromJson(json as Map<String, dynamic>),
  );

  /// coreGetJob
  Future<JobItem> coreGetJob({required String id}) => _client.get<JobItem>(
    '/api/v1/jobs/${id}',
    decode: (json) => JobItem.fromJson(json as Map<String, dynamic>),
  );

  /// coreListJobs
  Future<JobPage> coreListJobs({
    String? state,
    String? queue,
    String? kind,
    String? cursor,
    int? limit,
  }) => _client.get<JobPage>(
    '/api/v1/jobs',
    query: {
      'state': state?.toString(),
      'queue': queue?.toString(),
      'kind': kind?.toString(),
      'cursor': cursor?.toString(),
      'limit': limit?.toString(),
    },
    decode: (json) => JobPage.fromJson(json as Map<String, dynamic>),
  );

  /// coreListJobs, all pages.
  Stream<JobItem> coreListJobsAll({
    String? state,
    String? queue,
    String? kind,
    String? cursor,
    int? limit,
  }) => _client.pages(
    '/api/v1/jobs',
    query: {
      'state': state?.toString(),
      'queue': queue?.toString(),
      'kind': kind?.toString(),
      'cursor': cursor?.toString(),
      'limit': limit?.toString(),
    },
    item: (json) => JobItem.fromJson(json as Map<String, dynamic>),
  );

  /// coreRetryJob
  Future<JobItem> coreRetryJob({required String id}) => _client.post<JobItem>(
    '/api/v1/jobs/${id}/retry',
    decode: (json) => JobItem.fromJson(json as Map<String, dynamic>),
  );

  /// createAppPassword
  Future<void> createAppPassword() =>
      _client.post<void>('/api/v1/me/app-passwords');

  /// createDeviceSetup
  Future<CreatedDeviceSetup> createDeviceSetup({
    required DeviceSetupRequest body,
  }) => _client.post<CreatedDeviceSetup>(
    '/api/v1/me/device-setups',
    body: body.toJson(),
    decode: (json) => CreatedDeviceSetup.fromJson(json as Map<String, dynamic>),
  );

  /// createExport
  Future<ExportSummary> createExport({required CreateExport body}) =>
      _client.post<ExportSummary>(
        '/api/v1/exports',
        body: body.toJson(),
        decode: (json) => ExportSummary.fromJson(json as Map<String, dynamic>),
      );

  /// createHousehold
  Future<void> createHousehold() => _client.post<void>('/api/v1/households');

  /// createInvitation
  Future<void> createInvitation() =>
      _client.post<void>('/api/v1/household/invitations');

  /// createJoinRule
  Future<JoinRule> createJoinRule({required JoinRuleRequest body}) =>
      _client.post<JoinRule>(
        '/api/v1/household/join-rules',
        body: body.toJson(),
        decode: (json) => JoinRule.fromJson(json as Map<String, dynamic>),
      );

  /// createPersonalAccessToken
  Future<void> createPersonalAccessToken() =>
      _client.post<void>('/api/v1/me/tokens');

  /// createServiceAccount
  Future<CreatedServiceAccount> createServiceAccount({
    required ServiceAccountRequest body,
  }) => _client.post<CreatedServiceAccount>(
    '/api/v1/household/service-accounts',
    body: body.toJson(),
    decode: (json) =>
        CreatedServiceAccount.fromJson(json as Map<String, dynamic>),
  );

  /// createShare
  Future<ShareItem> createShare({required ShareRequest body}) =>
      _client.post<ShareItem>(
        '/api/v1/shares',
        body: body.toJson(),
        decode: (json) => ShareItem.fromJson(json as Map<String, dynamic>),
      );

  /// createShareLink
  Future<CreatedLink> createShareLink({required LinkRequest body}) =>
      _client.post<CreatedLink>(
        '/api/v1/share-links',
        body: body.toJson(),
        decode: (json) => CreatedLink.fromJson(json as Map<String, dynamic>),
      );

  /// createUpload
  Future<void> createUpload() => _client.post<void>('/api/v1/uploads');

  /// deleteAccountQuota
  Future<void> deleteAccountQuota({required String accountId}) =>
      _client.delete<void>('/api/v1/storage/quotas/accounts/${accountId}');

  /// deleteHousehold
  Future<void> deleteHousehold() => _client.delete<void>('/api/v1/household');

  /// deleteHouseholdQuota
  Future<void> deleteHouseholdQuota({required String householdId}) =>
      _client.delete<void>('/api/v1/admin/households/${householdId}/quota');

  /// deleteJoinRule
  Future<void> deleteJoinRule({required String id}) =>
      _client.delete<void>('/api/v1/household/join-rules/${id}');

  /// deleteMe
  Future<void> deleteMe() => _client.delete<void>('/api/v1/me');

  /// deleteMyPasskey
  Future<void> deleteMyPasskey({required String id}) =>
      _client.delete<void>('/api/v1/me/passkeys/${id}');

  /// deleteServiceAccount
  Future<void> deleteServiceAccount({required String id}) =>
      _client.delete<void>('/api/v1/household/service-accounts/${id}');

  /// dismissNotification
  Future<void> dismissNotification({required String id}) =>
      _client.delete<void>('/api/v1/notifications/${id}');

  /// endMySession
  Future<void> endMySession({required String id}) =>
      _client.delete<void>('/api/v1/me/sessions/${id}');

  /// exportMe
  Future<void> exportMe() => _client.get<void>('/api/v1/me/export');

  /// finishPasskeyRegistration
  Future<void> finishPasskeyRegistration() =>
      _client.post<void>('/api/v1/me/passkeys/registration/finish');

  /// generateRecoveryCodes
  Future<void> generateRecoveryCodes() =>
      _client.post<void>('/api/v1/me/recovery-codes');

  /// getBackupStatus
  Future<BackupReport> getBackupStatus() => _client.get<BackupReport>(
    '/api/v1/system/backup',
    decode: (json) => BackupReport.fromJson(json as Map<String, dynamic>),
  );

  /// getBlob
  Future<void> getBlob({required String blake3}) =>
      _client.get<void>('/api/v1/blobs/${blake3}');

  /// getDiscovery
  Future<Discovery> getDiscovery() => _client.get<Discovery>(
    '/.well-known/stube',
    decode: (json) => Discovery.fromJson(json as Map<String, dynamic>),
  );

  /// getExport
  Future<ExportSummary> getExport({required String id}) =>
      _client.get<ExportSummary>(
        '/api/v1/exports/${id}',
        decode: (json) => ExportSummary.fromJson(json as Map<String, dynamic>),
      );

  /// getHousehold
  Future<void> getHousehold() => _client.get<void>('/api/v1/household');

  /// getMe
  Future<void> getMe() => _client.get<void>('/api/v1/me');

  /// getMySession
  Future<void> getMySession() => _client.get<void>('/api/v1/me/session');

  /// getNotificationPreferences
  Future<Preferences> getNotificationPreferences() => _client.get<Preferences>(
    '/api/v1/notifications/preferences',
    decode: (json) => Preferences.fromJson(json as Map<String, dynamic>),
  );

  /// getRecoveryCodeStatus
  Future<RecoveryCodeStatus> getRecoveryCodeStatus() =>
      _client.get<RecoveryCodeStatus>(
        '/api/v1/me/recovery-codes',
        decode: (json) =>
            RecoveryCodeStatus.fromJson(json as Map<String, dynamic>),
      );

  /// getSearchReindex
  Future<ReindexRun> getSearchReindex({required String id}) =>
      _client.get<ReindexRun>(
        '/api/v1/search/reindex/${id}',
        decode: (json) => ReindexRun.fromJson(json as Map<String, dynamic>),
      );

  /// getSearchSettings
  Future<SearchSettings> getSearchSettings() => _client.get<SearchSettings>(
    '/api/v1/search/settings',
    decode: (json) => SearchSettings.fromJson(json as Map<String, dynamic>),
  );

  /// getSettings
  Future<SettingsDocument> getSettings({required String module}) =>
      _client.get<SettingsDocument>(
        '/api/v1/settings/${module}',
        decode: (json) =>
            SettingsDocument.fromJson(json as Map<String, dynamic>),
      );

  /// getStorageUsage
  Future<void> getStorageUsage() => _client.get<void>('/api/v1/storage/usage');

  /// getUiDesktop
  Future<void> getUiDesktop() => _client.get<void>('/api/v1/ui/desktop');

  /// getUiManifest
  Future<void> getUiManifest() => _client.get<void>('/api/v1/ui/manifest');

  /// leaveShare
  Future<void> leaveShare({required String id}) =>
      _client.post<void>('/api/v1/shares/${id}/leave');

  /// listAppPasswords
  Future<void> listAppPasswords() =>
      _client.get<void>('/api/v1/me/app-passwords');

  /// listAuthzAudit
  Future<AuditPage> listAuthzAudit({
    String? object,
    String? cursor,
    int? limit,
  }) => _client.get<AuditPage>(
    '/api/v1/authz/audit',
    query: {
      'object': object?.toString(),
      'cursor': cursor?.toString(),
      'limit': limit?.toString(),
    },
    decode: (json) => AuditPage.fromJson(json as Map<String, dynamic>),
  );

  /// listAuthzAudit, all pages.
  Stream<AuditItem> listAuthzAuditAll({
    String? object,
    String? cursor,
    int? limit,
  }) => _client.pages(
    '/api/v1/authz/audit',
    query: {
      'object': object?.toString(),
      'cursor': cursor?.toString(),
      'limit': limit?.toString(),
    },
    item: (json) => AuditItem.fromJson(json as Map<String, dynamic>),
  );

  /// listFormerHouseholdMembers
  Future<FormerHouseholdMembers> listFormerHouseholdMembers() =>
      _client.get<FormerHouseholdMembers>(
        '/api/v1/household/former-members',
        decode: (json) =>
            FormerHouseholdMembers.fromJson(json as Map<String, dynamic>),
      );

  /// listFormerHouseholdMembers, all pages.
  Stream<FormerHouseholdMember> listFormerHouseholdMembersAll() =>
      _client.pages(
        '/api/v1/household/former-members',

        item: (json) =>
            FormerHouseholdMember.fromJson(json as Map<String, dynamic>),
      );

  /// listHouseholdMembers
  Future<HouseholdMembers> listHouseholdMembers() =>
      _client.get<HouseholdMembers>(
        '/api/v1/household/members',
        decode: (json) =>
            HouseholdMembers.fromJson(json as Map<String, dynamic>),
      );

  /// listHouseholdMembers, all pages.
  Stream<HouseholdMember> listHouseholdMembersAll() => _client.pages(
    '/api/v1/household/members',

    item: (json) => HouseholdMember.fromJson(json as Map<String, dynamic>),
  );

  /// listHouseholdModules
  Future<ModulesPage> listHouseholdModules() => _client.get<ModulesPage>(
    '/api/v1/household/modules',
    decode: (json) => ModulesPage.fromJson(json as Map<String, dynamic>),
  );

  /// listInvitations
  Future<void> listInvitations() =>
      _client.get<void>('/api/v1/household/invitations');

  /// listJoinRules
  Future<JoinRules> listJoinRules() => _client.get<JoinRules>(
    '/api/v1/household/join-rules',
    decode: (json) => JoinRules.fromJson(json as Map<String, dynamic>),
  );

  /// listMyFederatedIdentities
  Future<void> listMyFederatedIdentities() =>
      _client.get<void>('/api/v1/me/federated-identities');

  /// listMyHouseholds
  Future<MyHouseholds> listMyHouseholds() => _client.get<MyHouseholds>(
    '/api/v1/me/households',
    decode: (json) => MyHouseholds.fromJson(json as Map<String, dynamic>),
  );

  /// listMyHouseholds, all pages.
  Stream<MyHousehold> listMyHouseholdsAll() => _client.pages(
    '/api/v1/me/households',

    item: (json) => MyHousehold.fromJson(json as Map<String, dynamic>),
  );

  /// listMyPasskeys
  Future<void> listMyPasskeys() => _client.get<void>('/api/v1/me/passkeys');

  /// listMySessions
  Future<void> listMySessions() => _client.get<void>('/api/v1/me/sessions');

  /// listNotifications
  Future<NotificationList> listNotifications({
    bool? unread,
    String? category,
    int? limit,
    String? cursor,
  }) => _client.get<NotificationList>(
    '/api/v1/notifications',
    query: {
      'unread': unread?.toString(),
      'category': category?.toString(),
      'limit': limit?.toString(),
      'cursor': cursor?.toString(),
    },
    decode: (json) => NotificationList.fromJson(json as Map<String, dynamic>),
  );

  /// listNotifications, all pages.
  Stream<NotificationItem> listNotificationsAll({
    bool? unread,
    String? category,
    int? limit,
    String? cursor,
  }) => _client.pages(
    '/api/v1/notifications',
    query: {
      'unread': unread?.toString(),
      'category': category?.toString(),
      'limit': limit?.toString(),
      'cursor': cursor?.toString(),
    },
    item: (json) => NotificationItem.fromJson(json as Map<String, dynamic>),
  );

  /// listPersonalAccessTokens
  Future<void> listPersonalAccessTokens() =>
      _client.get<void>('/api/v1/me/tokens');

  /// listRecoveryAudit
  Future<RecoveryAudit> listRecoveryAudit() => _client.get<RecoveryAudit>(
    '/api/v1/household/audit/recoveries',
    decode: (json) => RecoveryAudit.fromJson(json as Map<String, dynamic>),
  );

  /// listRecoveryAudit, all pages.
  Stream<RecoveryEntry> listRecoveryAuditAll() => _client.pages(
    '/api/v1/household/audit/recoveries',

    item: (json) => RecoveryEntry.fromJson(json as Map<String, dynamic>),
  );

  /// listShareLinks
  Future<LinksPage> listShareLinks({
    bool? mine,
    String? object,
    String? objects,
    String? cursor,
    int? limit,
  }) => _client.get<LinksPage>(
    '/api/v1/share-links',
    query: {
      'mine': mine?.toString(),
      'object': object?.toString(),
      'objects': objects?.toString(),
      'cursor': cursor?.toString(),
      'limit': limit?.toString(),
    },
    decode: (json) => LinksPage.fromJson(json as Map<String, dynamic>),
  );

  /// listShareLinks, all pages.
  Stream<LinkItem> listShareLinksAll({
    bool? mine,
    String? object,
    String? objects,
    String? cursor,
    int? limit,
  }) => _client.pages(
    '/api/v1/share-links',
    query: {
      'mine': mine?.toString(),
      'object': object?.toString(),
      'objects': objects?.toString(),
      'cursor': cursor?.toString(),
      'limit': limit?.toString(),
    },
    item: (json) => LinkItem.fromJson(json as Map<String, dynamic>),
  );

  /// listShares
  Future<SharesPage> listShares({
    String? object,
    String? objects,
    String? subject,
    String? cursor,
    int? limit,
  }) => _client.get<SharesPage>(
    '/api/v1/shares',
    query: {
      'object': object?.toString(),
      'objects': objects?.toString(),
      'subject': subject?.toString(),
      'cursor': cursor?.toString(),
      'limit': limit?.toString(),
    },
    decode: (json) => SharesPage.fromJson(json as Map<String, dynamic>),
  );

  /// listShares, all pages.
  Stream<ShareItem> listSharesAll({
    String? object,
    String? objects,
    String? subject,
    String? cursor,
    int? limit,
  }) => _client.pages(
    '/api/v1/shares',
    query: {
      'object': object?.toString(),
      'objects': objects?.toString(),
      'subject': subject?.toString(),
      'cursor': cursor?.toString(),
      'limit': limit?.toString(),
    },
    item: (json) => ShareItem.fromJson(json as Map<String, dynamic>),
  );

  /// listStorageQuotas
  Future<void> listStorageQuotas() =>
      _client.get<void>('/api/v1/storage/quotas');

  /// markNotificationsRead
  Future<MarkedRead> markNotificationsRead({required MarkRead body}) =>
      _client.post<MarkedRead>(
        '/api/v1/notifications/read',
        body: body.toJson(),
        decode: (json) => MarkedRead.fromJson(json as Map<String, dynamic>),
      );

  /// patchAccountSettings
  Future<SettingsDocument> patchAccountSettings({
    required String module,
    required Map<String, dynamic> body,
  }) => _client.patch<SettingsDocument>(
    '/api/v1/settings/${module}/account',
    body: body,
    decode: (json) => SettingsDocument.fromJson(json as Map<String, dynamic>),
  );

  /// patchHouseholdSettings
  Future<SettingsDocument> patchHouseholdSettings({
    required String module,
    required Map<String, dynamic> body,
  }) => _client.patch<SettingsDocument>(
    '/api/v1/settings/${module}/household',
    body: body,
    decode: (json) => SettingsDocument.fromJson(json as Map<String, dynamic>),
  );

  /// purgeHouseholdModuleData
  Future<ModulePurgeAccepted> purgeHouseholdModuleData({required String id}) =>
      _client.delete<ModulePurgeAccepted>(
        '/api/v1/household/modules/${id}/data',
        decode: (json) =>
            ModulePurgeAccepted.fromJson(json as Map<String, dynamic>),
      );

  /// putSearchSettings
  Future<SearchSettings> putSearchSettings({required SearchSettings body}) =>
      _client.put<SearchSettings>(
        '/api/v1/search/settings',
        body: body.toJson(),
        decode: (json) => SearchSettings.fromJson(json as Map<String, dynamic>),
      );

  /// putUiDesktop
  Future<void> putUiDesktop() => _client.put<void>('/api/v1/ui/desktop');

  /// redeemShareLink
  Future<RedeemedToken> redeemShareLink({required RedeemRequest body}) =>
      _client.post<RedeemedToken>(
        '/api/v1/share-links/redeem',
        body: body.toJson(),
        decode: (json) => RedeemedToken.fromJson(json as Map<String, dynamic>),
      );

  /// removeHouseholdMember
  Future<void> removeHouseholdMember({required String id}) =>
      _client.delete<void>('/api/v1/household/members/${id}');

  /// resolveObjects
  Future<ResolveResult> resolveObjects({required ResolveRequest body}) =>
      _client.post<ResolveResult>(
        '/api/v1/objects/resolve',
        body: body.toJson(),
        decode: (json) => ResolveResult.fromJson(json as Map<String, dynamic>),
      );

  /// revokeAppPassword
  Future<void> revokeAppPassword({required String id}) =>
      _client.delete<void>('/api/v1/me/app-passwords/${id}');

  /// revokeInvitation
  Future<void> revokeInvitation({required String id}) =>
      _client.delete<void>('/api/v1/household/invitations/${id}');

  /// revokePersonalAccessToken
  Future<void> revokePersonalAccessToken({required String id}) =>
      _client.delete<void>('/api/v1/me/tokens/${id}');

  /// revokeShare
  Future<void> revokeShare({required String id}) =>
      _client.delete<void>('/api/v1/shares/${id}');

  /// revokeShareLink
  Future<void> revokeShareLink({required String id}) =>
      _client.delete<void>('/api/v1/share-links/${id}');

  /// rotateServiceAccountSecret
  Future<RotatedSecret> rotateServiceAccountSecret({required String id}) =>
      _client.post<RotatedSecret>(
        '/api/v1/household/service-accounts/${id}/secret',
        decode: (json) => RotatedSecret.fromJson(json as Map<String, dynamic>),
      );

  /// search
  Future<SearchResponse> search({
    String? query,
    String? type,
    Map<String, List<String>>? facet,
    String? facets,
    String? mode,
    String? space,
    String? updatedAfter,
    String? updatedBefore,
    String? limit,
    String? cursor,
  }) => _client.get<SearchResponse>(
    '/api/v1/search',
    query: {
      'query': query?.toString(),
      'type': type?.toString(),
      for (final entry
          in facet?.entries ?? const <MapEntry<String, List<String>>>[])
        'facet.${entry.key}': entry.value,
      'facets': facets?.toString(),
      'mode': mode?.toString(),
      'space': space?.toString(),
      'updated_after': updatedAfter?.toString(),
      'updated_before': updatedBefore?.toString(),
      'limit': limit?.toString(),
      'cursor': cursor?.toString(),
    },
    decode: (json) => SearchResponse.fromJson(json as Map<String, dynamic>),
  );

  /// search, all pages.
  Stream<SearchItem> searchAll({
    String? query,
    String? type,
    Map<String, List<String>>? facet,
    String? facets,
    String? mode,
    String? space,
    String? updatedAfter,
    String? updatedBefore,
    String? limit,
    String? cursor,
  }) => _client.pages(
    '/api/v1/search',
    query: {
      'query': query?.toString(),
      'type': type?.toString(),
      for (final entry
          in facet?.entries ?? const <MapEntry<String, List<String>>>[])
        'facet.${entry.key}': entry.value,
      'facets': facets?.toString(),
      'mode': mode?.toString(),
      'space': space?.toString(),
      'updated_after': updatedAfter?.toString(),
      'updated_before': updatedBefore?.toString(),
      'limit': limit?.toString(),
      'cursor': cursor?.toString(),
    },
    item: (json) => SearchItem.fromJson(json as Map<String, dynamic>),
  );

  /// setAccountQuota
  Future<void> setAccountQuota({required String accountId}) =>
      _client.put<void>('/api/v1/storage/quotas/accounts/${accountId}');

  /// setHouseholdModule
  Future<ModuleItem> setHouseholdModule({
    required String id,
    required Toggle body,
  }) => _client.put<ModuleItem>(
    '/api/v1/household/modules/${id}',
    body: body.toJson(),
    decode: (json) => ModuleItem.fromJson(json as Map<String, dynamic>),
  );

  /// setHouseholdQuota
  Future<void> setHouseholdQuota({required String householdId}) =>
      _client.put<void>('/api/v1/admin/households/${householdId}/quota');

  /// setMyPassword
  Future<void> setMyPassword() => _client.put<void>('/api/v1/me/password');

  /// signOutEverywhere
  Future<void> signOutEverywhere({required SignOutRequest body}) =>
      _client.post<void>('/api/v1/me/sign-out', body: body.toJson());

  /// signOutHouseholdMember
  Future<void> signOutHouseholdMember({
    required String id,
    required MemberSignOutRequest body,
  }) => _client.post<void>(
    '/api/v1/household/members/${id}/sign-out',
    body: body.toJson(),
  );

  /// startPasskeyRegistration
  Future<void> startPasskeyRegistration() =>
      _client.post<void>('/api/v1/me/passkeys/registration');

  /// startSearchReindex
  Future<ReindexRun> startSearchReindex({SearchReindexRequest? body}) =>
      _client.post<ReindexRun>(
        '/api/v1/search/reindex',
        body: body?.toJson(),
        decode: (json) => ReindexRun.fromJson(json as Map<String, dynamic>),
      );

  /// unlinkMyFederatedIdentity
  Future<void> unlinkMyFederatedIdentity({required String id}) =>
      _client.delete<void>('/api/v1/me/federated-identities/${id}');

  /// updateHousehold
  Future<void> updateHousehold() => _client.patch<void>('/api/v1/household');

  /// updateHouseholdMember
  Future<void> updateHouseholdMember({required String id}) =>
      _client.patch<void>('/api/v1/household/members/${id}');

  /// updateMe
  Future<void> updateMe() => _client.patch<void>('/api/v1/me');

  /// updateNotificationPreferences
  Future<Preferences> updateNotificationPreferences({
    required Map<String, dynamic> body,
  }) => _client.patch<Preferences>(
    '/api/v1/notifications/preferences',
    body: body,
    decode: (json) => Preferences.fromJson(json as Map<String, dynamic>),
  );

  /// updateShare
  Future<ShareItem> updateShare({
    required String id,
    String? ifMatch,
    required ShareUpdate body,
  }) => _client.patch<ShareItem>(
    '/api/v1/shares/${id}',
    body: body.toJson(),
    ifMatch: ifMatch,
    decode: (json) => ShareItem.fromJson(json as Map<String, dynamic>),
  );
}
