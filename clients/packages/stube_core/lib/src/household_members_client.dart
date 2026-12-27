import 'dart:async';
import 'dart:math';

import 'package:http/http.dart' as http;
import 'package:stube_api/stube_api.dart';

import 'account_session_auth_handler.dart';
import 'account_sessions.dart';
import 'step_up.dart';

/// Reads who is in the household (`GET /api/v1/household/members`), and who was.
///
/// Modules name people by account id only, so this is where a client takes their names from.
final class HouseholdMembersClient {
  /// Creates a client bound to one account session.
  const HouseholdMembersClient({
    required this.session,
    required this.httpClient,
    required this.isCurrent,
    required this.onAuthenticationFailure,
  }) : _freshToken = null;

  HouseholdMembersClient._fresh(
    HouseholdMembersClient from,
    String this._freshToken,
  ) : session = from.session,
      httpClient = from.httpClient,
      isCurrent = from.isCurrent,
      onAuthenticationFailure = from.onAuthenticationFailure;

  /// The access token of a [StepUp], used instead of the session's.
  final String? _freshToken;

  /// The same requests with the [accessToken] of a fresh sign-in. A refusal of that token never
  /// refreshes or ends [session].
  HouseholdMembersClient steppedUp(String accessToken) =>
      HouseholdMembersClient._fresh(this, accessToken);

  /// The account whose household is read.
  final AccountSession session;

  /// Shared HTTP transport.
  final http.Client httpClient;

  /// Whether this exact session, and the caller's view of it, is still active.
  final bool Function() isCurrent;

  /// Account-scoped session end after a refresh and replay both fail.
  final Future<void> Function(AccountSession session) onAuthenticationFailure;

  /// Everyone in the household, guests included.
  ///
  /// An answer that is not a list of members is a [FormatException].
  Future<List<HouseholdMember>> listMembers() async {
    try {
      return (await _api.listHouseholdMembers()).items;
    } on TypeError {
      throw const FormatException('Unexpected member list');
    }
  }

  /// Everyone who left the household or was removed from it. Anyone but a household owner gets a
  /// [StubeProblem] with status 403.
  Future<List<FormerHouseholdMember>> listFormerMembers() =>
      _api.listFormerHouseholdMembersAll().toList();

  /// The household's unused, unexpired and unrevoked invitations, newest first. Their links are
  /// never read. Needs the right to manage members.
  Future<List<PendingInvitation>> listInvitations() =>
      _client(httpClient)
          .pages(
            '/api/v1/household/invitations',
            item: (json) {
              if (json case {
                'id': final String id,
                'role': final String role,
                'expires_at': final String expires,
                'uses': final int uses,
                'max_uses': final int maxUses,
              }) {
                return (
                  id: id,
                  role: role,
                  expiresAt: DateTime.parse(expires),
                  uses: uses,
                  maxUses: maxUses,
                );
              }
              throw const FormatException('Unexpected invitation');
            },
          )
          .toList();

  /// Ends an invitation's link. The server also answers this for a used or revoked invitation,
  /// so it does not prove that nobody joined.
  Future<void> revokeInvitation(String id) => _client(httpClient)
      .delete<void>('/api/v1/household/invitations/${Uri.encodeComponent(id)}');

  /// Removes member [id] from [household]; the own id leaves it. The server decides who may.
  ///
  /// The path names no household, so nothing is sent once the account is no longer in
  /// [household].
  Future<void> removeMember(String id, {required String household}) =>
      _apiIn(household).removeHouseholdMember(id: Uri.encodeComponent(id));

  /// Ends member [id]'s sign-ins for [household] until they sign in again; they stay a member.
  ///
  /// The server asks for a sign-in from the last 10 minutes with a [StubeProblem] of type
  /// [stepUpRequired]. Like [removeMember], nothing is sent from another household.
  Future<void> signOutMember(
    String id, {
    required String household,
    required bool revokeAppCredentials,
  }) => _apiIn(household).signOutHouseholdMember(
    id: Uri.encodeComponent(id),
    body: MemberSignOutRequest(revokeAppCredentials: revokeAppCredentials),
  );

  /// Starts one single-use member invitation. Reuse it for retries.
  MemberInvitation inviteMember({DateTime Function()? now}) =>
      MemberInvitation._(this, now ?? DateTime.now);

  CoreApi get _api => CoreApi(_client(httpClient));

  CoreApi _apiIn(String household) => CoreApi(
    _client(
      _GuardedTransport(httpClient, () {
        if (!isCurrent() || session.tokens.household != household) {
          throw StateError('Household changed');
        }
      }),
    ),
  );

  StubeClient _client(http.Client transport) => StubeClient(
    baseUrl: session.server.origin,
    httpClient: transport,
    auth: switch (_freshToken) {
      final token? => _FreshSignIn(token),
      null => AccountSessionAuthHandler(
        session,
        isCurrent: isCurrent,
        onAuthenticationFailure: onAuthenticationFailure,
      ),
    },
  );
}

/// The problem type of a route that needs a more recent sign-in.
const stepUpRequired = 'urn:stube:problem:step-up-required';

/// A fresh sign-in is used as it is: it has nothing to refresh and no session to end.
final class _FreshSignIn implements AuthHandler {
  const _FreshSignIn(this.accessToken);

  @override
  final String accessToken;

  @override
  Future<String?> refresh() async => null;

  @override
  Future<void> startStepUp() async {}

  @override
  Future<void> signOut() async {}
}

/// An invitation that can still be accepted.
typedef PendingInvitation = ({
  String id,
  String role,
  DateTime expiresAt,
  int uses,
  int maxUses,
});

/// A confirmed member invitation bound to its original household and retry key.
final class MemberInvitation {
  MemberInvitation._(this._members, this._now)
    : _started = _now(),
      _household = _members.session.tokens.household;

  final DateTime Function() _now;
  final DateTime _started;

  /// Allow a margin for transport and clock drift before gateway keys expire at 24 hours.
  bool get expired {
    final age = _now().difference(_started);
    return age.isNegative || age >= const Duration(hours: 23);
  }

  final HouseholdMembersClient _members;
  final String? _household;
  final String _key = _newKey();

  static String _newKey() {
    final random = Random.secure();
    return List.generate(
      16,
      (_) => random.nextInt(256).toRadixString(16).padLeft(2, '0'),
    ).join();
  }

  bool get _active =>
      _members.isCurrent() &&
      _household != null &&
      _members.session.tokens.household == _household;

  void _check() {
    if (!_active) throw StateError('Household changed');
    if (expired) throw TimeoutException('Invitation retry window ended');
  }

  /// Creates or recovers the same private link. Never log the result.
  Future<String> create() async {
    final response = await _members
        ._client(_GuardedTransport(_members.httpClient, _check))
        .post<Object?>(
          '/api/v1/household/invitations',
          body: {'role': 'member', 'max_uses': 1, 'expires_in_days': 7},
          idempotencyKey: _key,
        );
    if (!_active) throw StateError('Household changed');
    if (response case {
      'url': final String link,
      'role': 'member',
      'max_uses': 1,
    }) {
      final prefix = '${_members.session.server.origin.origin}/invite/';
      if (link.startsWith(prefix) &&
          RegExp(r'^[A-Za-z0-9_-]+$').hasMatch(link.substring(prefix.length))) {
        return link;
      }
    }
    throw const FormatException('Unexpected invitation');
  }
}

// StubeClient can replay after a transport failure, a conflict or a token refresh.
// Check the original household and deadline on every send, including after suspension.
final class _GuardedTransport extends http.BaseClient {
  _GuardedTransport(this.inner, this.check);
  final http.Client inner;
  final void Function() check;

  @override
  Future<http.StreamedResponse> send(http.BaseRequest request) {
    check();
    return inner.send(request);
  }
}
