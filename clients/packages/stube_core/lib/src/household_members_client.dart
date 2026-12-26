import 'dart:async';
import 'dart:math';

import 'package:http/http.dart' as http;
import 'package:stube_api/stube_api.dart';

import 'account_session_auth_handler.dart';
import 'account_sessions.dart';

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
  });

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

  /// Starts one single-use member invitation. Reuse it for retries.
  MemberInvitation inviteMember({DateTime Function()? now}) =>
      MemberInvitation._(this, now ?? DateTime.now);

  CoreApi get _api => CoreApi(_client);

  StubeClient get _client => StubeClient(
    baseUrl: session.server.origin,
    httpClient: httpClient,
    auth: AccountSessionAuthHandler(
      session,
      isCurrent: isCurrent,
      onAuthenticationFailure: onAuthenticationFailure,
    ),
  );
}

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

  /// Creates or recovers the same private link. Never log the result.
  Future<String> create() async {
    if (!_active) throw StateError('Household changed');
    if (expired) throw TimeoutException('Invitation retry window ended');
    final response = await _members._client.post<Object?>(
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
