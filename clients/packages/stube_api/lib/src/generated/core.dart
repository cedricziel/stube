// GENERATED CODE - DO NOT MODIFY BY HAND.
// Generated from server/openapi.json by stube_api_gen.

// ignore_for_file: type=lint

import 'dart:async';

import '../runtime/stube_client.dart';
import 'models.dart';

class CoreApi {
  const CoreApi(this._client);

  final StubeClient _client;

  /// acceptInvitation
  Future<AcceptedInvitation> acceptInvitation({
    required InvitationAcceptance body,
  }) => _client.post<AcceptedInvitation>(
    '/api/v1/invitations/accept',
    body: body.toJson(),
    decode: (json) => AcceptedInvitation.fromJson(json as Map<String, dynamic>),
  );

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

  /// changeTagAssignments
  Future<TagAssignments> changeTagAssignments({
    required TagAssignmentChange body,
  }) => _client.post<TagAssignments>(
    '/api/v1/tag-assignments',
    body: body.toJson(),
    decode: (json) => TagAssignments.fromJson(json as Map<String, dynamic>),
  );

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
  Future<CreatedAppPassword> createAppPassword({
    required AppPasswordRequest body,
  }) => _client.post<CreatedAppPassword>(
    '/api/v1/me/app-passwords',
    body: body.toJson(),
    decode: (json) => CreatedAppPassword.fromJson(json as Map<String, dynamic>),
  );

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

  /// createFilesProviderSignIn
  Future<CreatedFilesProviderSignIn> createFilesProviderSignIn() =>
      _client.post<CreatedFilesProviderSignIn>(
        '/api/v1/me/files-provider-sign-ins',
        decode: (json) =>
            CreatedFilesProviderSignIn.fromJson(json as Map<String, dynamic>),
      );

  /// createHousehold
  Future<Household> createHousehold({
    String? ifMatch,
    required HouseholdName body,
  }) => _client.post<Household>(
    '/api/v1/households',
    body: body.toJson(),
    ifMatch: ifMatch,
    decode: (json) => Household.fromJson(json as Map<String, dynamic>),
  );

  /// createInvitation
  Future<CreatedInvitation> createInvitation({
    required InvitationRequest body,
  }) => _client.post<CreatedInvitation>(
    '/api/v1/household/invitations',
    body: body.toJson(),
    decode: (json) => CreatedInvitation.fromJson(json as Map<String, dynamic>),
  );

  /// createJoinRule
  Future<JoinRule> createJoinRule({required JoinRuleRequest body}) =>
      _client.post<JoinRule>(
        '/api/v1/household/join-rules',
        body: body.toJson(),
        decode: (json) => JoinRule.fromJson(json as Map<String, dynamic>),
      );

  /// createPersonalAccessToken
  Future<CreatedPersonalAccessToken> createPersonalAccessToken({
    required PersonalAccessTokenRequest body,
  }) => _client.post<CreatedPersonalAccessToken>(
    '/api/v1/me/tokens',
    body: body.toJson(),
    decode: (json) =>
        CreatedPersonalAccessToken.fromJson(json as Map<String, dynamic>),
  );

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

  /// createTag
  Future<Tag> createTag({required NewTag body}) => _client.post<Tag>(
    '/api/v1/tags',
    body: body.toJson(),
    decode: (json) => Tag.fromJson(json as Map<String, dynamic>),
  );

  /// createUpload
  Future<void> createUpload() => _client.post<void>('/api/v1/uploads');

  /// createWatchSignIn
  Future<CreatedWatchSignIn> createWatchSignIn() =>
      _client.post<CreatedWatchSignIn>(
        '/api/v1/me/watch-sign-ins',
        decode: (json) =>
            CreatedWatchSignIn.fromJson(json as Map<String, dynamic>),
      );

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

  /// deleteTag
  Future<void> deleteTag({required String id}) =>
      _client.delete<void>('/api/v1/tags/${id}');

  /// dismissNotification
  Future<void> dismissNotification({required String id}) =>
      _client.delete<void>('/api/v1/notifications/${id}');

  /// endMySession
  Future<void> endMySession({required String id}) =>
      _client.delete<void>('/api/v1/me/sessions/${id}');

  /// exportMe
  Future<MyExport> exportMe() => _client.get<MyExport>(
    '/api/v1/me/export',
    decode: (json) => MyExport.fromJson(json as Map<String, dynamic>),
  );

  /// finishPasskeyRegistration
  Future<AddedPasskey> finishPasskeyRegistration({
    required PasskeyRegistrationFinish body,
  }) => _client.post<AddedPasskey>(
    '/api/v1/me/passkeys/registration/finish',
    body: body.toJson(),
    decode: (json) => AddedPasskey.fromJson(json as Map<String, dynamic>),
  );

  /// generateRecoveryCodes
  Future<RecoveryCodes> generateRecoveryCodes() => _client.post<RecoveryCodes>(
    '/api/v1/me/recovery-codes',
    decode: (json) => RecoveryCodes.fromJson(json as Map<String, dynamic>),
  );

  /// getBackupStatus
  Future<BackupReport> getBackupStatus() => _client.get<BackupReport>(
    '/api/v1/system/backup',
    decode: (json) => BackupReport.fromJson(json as Map<String, dynamic>),
  );

  /// getBlob
  Future<Stream<List<int>>> getBlob({
    required String blake3,
    required String via,
  }) => _client.getStream(
    '/api/v1/blobs/${blake3}',
    query: {'via': via.toString()},
  );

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
  Future<Household> getHousehold() => _client.get<Household>(
    '/api/v1/household',
    decode: (json) => Household.fromJson(json as Map<String, dynamic>),
  );

  /// getMe
  Future<Me> getMe() => _client.get<Me>(
    '/api/v1/me',
    decode: (json) => Me.fromJson(json as Map<String, dynamic>),
  );

  /// getMySession
  Future<MySession> getMySession() => _client.get<MySession>(
    '/api/v1/me/session',
    decode: (json) => MySession.fromJson(json as Map<String, dynamic>),
  );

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
  Future<StorageUsage> getStorageUsage() => _client.get<StorageUsage>(
    '/api/v1/storage/usage',
    decode: (json) => StorageUsage.fromJson(json as Map<String, dynamic>),
  );

  /// getUiDesktop
  Future<UiDesktop> getUiDesktop() => _client.get<UiDesktop>(
    '/api/v1/ui/desktop',
    decode: (json) => UiDesktop.fromJson(json as Map<String, dynamic>),
  );

  /// getUiManifest
  Future<ShellManifest> getUiManifest() => _client.get<ShellManifest>(
    '/api/v1/ui/manifest',
    decode: (json) => ShellManifest.fromJson(json as Map<String, dynamic>),
  );

  /// leaveShare
  Future<void> leaveShare({required String id}) =>
      _client.post<void>('/api/v1/shares/${id}/leave');

  /// listAppPasswords
  Future<AppPasswords> listAppPasswords() => _client.get<AppPasswords>(
    '/api/v1/me/app-passwords',
    decode: (json) => AppPasswords.fromJson(json as Map<String, dynamic>),
  );

  /// listAppPasswords, all pages.
  Stream<AppPassword> listAppPasswordsAll() => _client.pages(
    '/api/v1/me/app-passwords',

    item: (json) => AppPassword.fromJson(json as Map<String, dynamic>),
  );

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
  Future<Invitations> listInvitations() => _client.get<Invitations>(
    '/api/v1/household/invitations',
    decode: (json) => Invitations.fromJson(json as Map<String, dynamic>),
  );

  /// listInvitations, all pages.
  Stream<Invitation> listInvitationsAll() => _client.pages(
    '/api/v1/household/invitations',

    item: (json) => Invitation.fromJson(json as Map<String, dynamic>),
  );

  /// listJoinRules
  Future<JoinRules> listJoinRules() => _client.get<JoinRules>(
    '/api/v1/household/join-rules',
    decode: (json) => JoinRules.fromJson(json as Map<String, dynamic>),
  );

  /// listMyFederatedIdentities
  Future<LinkedIdentities> listMyFederatedIdentities() =>
      _client.get<LinkedIdentities>(
        '/api/v1/me/federated-identities',
        decode: (json) =>
            LinkedIdentities.fromJson(json as Map<String, dynamic>),
      );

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
  Future<MyPasskeys> listMyPasskeys() => _client.get<MyPasskeys>(
    '/api/v1/me/passkeys',
    decode: (json) => MyPasskeys.fromJson(json as Map<String, dynamic>),
  );

  /// listMySessions
  Future<MySignIns> listMySessions() => _client.get<MySignIns>(
    '/api/v1/me/sessions',
    decode: (json) => MySignIns.fromJson(json as Map<String, dynamic>),
  );

  /// listMySessions, all pages.
  Stream<MySignIn> listMySessionsAll() => _client.pages(
    '/api/v1/me/sessions',

    item: (json) => MySignIn.fromJson(json as Map<String, dynamic>),
  );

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
  Future<PersonalAccessTokens> listPersonalAccessTokens() =>
      _client.get<PersonalAccessTokens>(
        '/api/v1/me/tokens',
        decode: (json) =>
            PersonalAccessTokens.fromJson(json as Map<String, dynamic>),
      );

  /// listPersonalAccessTokens, all pages.
  Stream<PersonalAccessToken> listPersonalAccessTokensAll() => _client.pages(
    '/api/v1/me/tokens',

    item: (json) => PersonalAccessToken.fromJson(json as Map<String, dynamic>),
  );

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
  Future<AccountQuotas> listStorageQuotas() => _client.get<AccountQuotas>(
    '/api/v1/storage/quotas',
    decode: (json) => AccountQuotas.fromJson(json as Map<String, dynamic>),
  );

  /// listStorageQuotas, all pages.
  Stream<AccountQuota> listStorageQuotasAll() => _client.pages(
    '/api/v1/storage/quotas',

    item: (json) => AccountQuota.fromJson(json as Map<String, dynamic>),
  );

  /// listTagged
  Future<TaggedList> listTagged({
    required String id,
    String? type,
    String? cursor,
    int? limit,
  }) => _client.get<TaggedList>(
    '/api/v1/tags/${id}/objects',
    query: {
      'type': type?.toString(),
      'cursor': cursor?.toString(),
      'limit': limit?.toString(),
    },
    decode: (json) => TaggedList.fromJson(json as Map<String, dynamic>),
  );

  /// listTagged, all pages.
  Stream<TaggedItem> listTaggedAll({
    required String id,
    String? type,
    String? cursor,
    int? limit,
  }) => _client.pages(
    '/api/v1/tags/${id}/objects',
    query: {
      'type': type?.toString(),
      'cursor': cursor?.toString(),
      'limit': limit?.toString(),
    },
    item: (json) => TaggedItem.fromJson(json as Map<String, dynamic>),
  );

  /// listTags
  Future<TagList> listTags() => _client.get<TagList>(
    '/api/v1/tags',
    decode: (json) => TagList.fromJson(json as Map<String, dynamic>),
  );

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
  Future<void> putUiDesktop({String? ifMatch, required UiDesktop body}) =>
      _client.put<void>(
        '/api/v1/ui/desktop',
        body: body.toJson(),
        ifMatch: ifMatch,
      );

  /// readTagAssignments
  Future<TagAssignments> readTagAssignments({required String objects}) =>
      _client.get<TagAssignments>(
        '/api/v1/tag-assignments',
        query: {'objects': objects.toString()},
        decode: (json) => TagAssignments.fromJson(json as Map<String, dynamic>),
      );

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
  Future<AccountQuota> setAccountQuota({
    required String accountId,
    required QuotaLimit body,
  }) => _client.put<AccountQuota>(
    '/api/v1/storage/quotas/accounts/${accountId}',
    body: body.toJson(),
    decode: (json) => AccountQuota.fromJson(json as Map<String, dynamic>),
  );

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
  Future<HouseholdQuota> setHouseholdQuota({
    required String householdId,
    required QuotaLimit body,
  }) => _client.put<HouseholdQuota>(
    '/api/v1/admin/households/${householdId}/quota',
    body: body.toJson(),
    decode: (json) => HouseholdQuota.fromJson(json as Map<String, dynamic>),
  );

  /// setMyPassword
  Future<void> setMyPassword({required PasswordChange body}) =>
      _client.put<void>('/api/v1/me/password', body: body.toJson());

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
  Future<PasskeyRegistration> startPasskeyRegistration() =>
      _client.post<PasskeyRegistration>(
        '/api/v1/me/passkeys/registration',
        decode: (json) =>
            PasskeyRegistration.fromJson(json as Map<String, dynamic>),
      );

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
  Future<Household> updateHousehold({
    String? ifMatch,
    required HouseholdName body,
  }) => _client.patch<Household>(
    '/api/v1/household',
    body: body.toJson(),
    ifMatch: ifMatch,
    decode: (json) => Household.fromJson(json as Map<String, dynamic>),
  );

  /// updateHouseholdMember
  Future<HouseholdMember> updateHouseholdMember({
    required String id,
    required HouseholdRoleChange body,
  }) => _client.patch<HouseholdMember>(
    '/api/v1/household/members/${id}',
    body: body.toJson(),
    decode: (json) => HouseholdMember.fromJson(json as Map<String, dynamic>),
  );

  /// updateMe
  Future<Me> updateMe({String? ifMatch, required MeChange body}) =>
      _client.patch<Me>(
        '/api/v1/me',
        body: body.toJson(),
        ifMatch: ifMatch,
        decode: (json) => Me.fromJson(json as Map<String, dynamic>),
      );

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

  /// updateTag
  Future<Tag> updateTag({required String id, required TagChange body}) =>
      _client.patch<Tag>(
        '/api/v1/tags/${id}',
        body: body.toJson(),
        decode: (json) => Tag.fromJson(json as Map<String, dynamic>),
      );
}
