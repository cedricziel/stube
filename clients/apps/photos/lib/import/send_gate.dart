import '../backup/account_scope.dart';
import '../backup/backup_policy.dart';

/// What the phone and the app's session look like at the moment a request is
/// claimed (design D10 and D11): the network, and which account and household
/// the session that would send it belongs to.
final class SendConditions {
  /// Conditions with [network], for the session of [session] in [household]
  /// (null: no session, so nothing may be sent).
  const SendConditions({
    required this.network,
    required this.session,
    required this.household,
  });

  /// The network now.
  final NetworkState network;

  /// The server and account the session belongs to, or null when none is
  /// signed in.
  final AccountScope? session;

  /// The household the session's `hh` claim names, or null when it has none.
  final String? household;
}

/// A request was not made because the conditions no longer allow the batch one
/// ([reason]). Nothing was held or written for it.
final class SendDenied implements Exception {
  /// A denial for [reason].
  const SendDenied(this.reason);

  /// The named cause: a [sendBlock] reason, or `no_conditions`,
  /// `conditions_unavailable`, `batch_unknown`.
  final String reason;

  @override
  String toString() => 'SendDenied($reason)';
}

/// The reasons that say the session is not the batch's: a request of any kind
/// (an abort included) must not be made under it. The network reasons are not
/// among them: a tiny cleanup request may go where an upload may not.
const Set<String> sessionBlocks = {
  'account_mismatch',
  'household_mismatch',
  'no_conditions',
  'conditions_unavailable',
  'batch_unknown',
};

/// Reads the conditions now, synchronously: the claim that asks is inside a
/// transaction and the answer must be the one it acts on.
typedef SendConditionsReader = SendConditions Function();

/// Why a batch may send no request now, or null when it may (the claim that
/// lets a request go asks this every time, so a wait ends the moment the answer
/// changes).
///
/// A batch is bound to the confirmed server, account and household: a session of
/// another account, server or household never sends for it, whatever the
/// network. The network rule is the shared backup policy ([networkWait]) with
/// the batch's own cellular choice, so a manual share never spends mobile data
/// the person did not allow for that share, and roaming never uploads.
String? sendBlock({
  required AccountScope scope,
  required String householdId,
  required bool cellularOk,
  required SendConditions now,
}) {
  if (now.session != scope) return 'account_mismatch';
  if (now.household != householdId) return 'household_mismatch';
  return switch (networkWait(now.network, cellularAllowed: cellularOk)) {
    NetworkWait.offline => 'offline',
    NetworkWait.roaming => 'roaming',
    NetworkWait.waitingForWifi => 'waiting_for_wifi',
    null => null,
  };
}
