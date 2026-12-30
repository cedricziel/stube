import 'package:stube_ui/stube_ui.dart';
import 'package:unorm_dart/unorm_dart.dart' as unorm;

final _accountLabelIgnorables = RegExp(
  r'[\p{Cf}\p{Default_Ignorable_Code_Point}]',
  unicode: true,
);

/// Removes invisible formatting characters from a saved account label field.
String accountLabelValue(String? value) =>
    (value ?? '').replaceAll(_accountLabelIgnorables, '').trim();

/// Returns the canonical comparison key for a visible account label.
String accountLabelKey(String value) => unorm.nfc(value);

/// A saved account's local, non-secret label fields.
typedef AccountLabelInput = ({String? name, String? email, String origin});

/// A label and whether its visible text still collides with another account.
typedef AccountLabel = ({
  String label,
  bool ambiguous,

  /// The saved name, empty without one, and the email when the label shows it: what the label
  /// is made of, for words that do not use it whole.
  String name,
  String? email,
});

/// Builds privacy-safe labels shared by recovery and signed-in account choices.
///
/// Email appears only for duplicate name-and-origin groups when it is present, differs from the
/// name and is unique in that group. Any label collisions suppress generated email suffixes in
/// batches until stable, while literal names stay as saved and every collided row remains
/// ambiguous. [compose] controls the surrounding words without changing comparison policy, and
/// [unnamed] stands in for a missing name.
List<AccountLabel> buildAccountLabels(
  List<AccountLabelInput> accounts, {
  required String Function(String name, String origin, String? email) compose,
  String unnamed = 'Account',
}) {
  final entries = [
    for (final account in accounts)
      (
        name: accountLabelValue(account.name).isEmpty
            ? unnamed
            : accountLabelValue(account.name),
        email: accountLabelValue(account.email),
        origin: account.origin,
      ),
  ];
  final groupCounts = <(String, String), int>{};
  final emailCounts = <(String, String), Map<String, int>>{};
  for (final entry in entries) {
    final group = (accountLabelKey(entry.name), entry.origin);
    groupCounts.update(group, (count) => count + 1, ifAbsent: () => 1);
    final emailKey = accountLabelKey(entry.email);
    if (emailKey.isNotEmpty) {
      final counts = emailCounts.putIfAbsent(group, () => <String, int>{});
      counts.update(emailKey, (count) => count + 1, ifAbsent: () => 1);
    }
  }

  final generatedEmails = <bool>[];
  for (final entry in entries) {
    final group = (accountLabelKey(entry.name), entry.origin);
    final emailKey = accountLabelKey(entry.email);
    generatedEmails.add(
      groupCounts[group]! > 1 &&
          entry.email.isNotEmpty &&
          emailKey != accountLabelKey(entry.name) &&
          emailCounts[group]?[emailKey] == 1,
    );
  }
  final showEmails = List<bool>.of(generatedEmails);
  List<String> renderLabels() => [
    for (var i = 0; i < entries.length; i++)
      compose(
        entries[i].name,
        shownAddress(Uri.parse(entries[i].origin)),
        showEmails[i] ? entries[i].email : null,
      ),
  ];

  final ambiguous = List<bool>.filled(entries.length, false);
  var labels = renderLabels();
  while (true) {
    final keys = [for (final label in labels) accountLabelKey(label)];
    final counts = <String, int>{};
    for (final key in keys) {
      counts.update(key, (count) => count + 1, ifAbsent: () => 1);
    }
    final suffixesToSuppress = <int>[];
    for (var i = 0; i < keys.length; i++) {
      if (counts[keys[i]]! > 1) {
        ambiguous[i] = true;
        if (showEmails[i]) suffixesToSuppress.add(i);
      }
    }
    if (suffixesToSuppress.isEmpty) break;
    for (final index in suffixesToSuppress) {
      showEmails[index] = false;
    }
    labels = renderLabels();
  }

  final counts = <String, int>{};
  final keys = [for (final label in labels) accountLabelKey(label)];
  for (final key in keys) {
    counts.update(key, (count) => count + 1, ifAbsent: () => 1);
  }
  return [
    for (var i = 0; i < entries.length; i++)
      (
        label: labels[i],
        ambiguous: ambiguous[i] || counts[keys[i]]! > 1,
        name: accountLabelValue(accounts[i].name),
        email: showEmails[i] ? entries[i].email : null,
      ),
  ];
}
