/// Whether [version] (`1.1.0`) satisfies the caret range [range] (`^1`, `^1.2`).
///
/// Anything else, including a range or version that cannot be read, does not
/// match: a module that cannot be checked is not hosted natively.
bool satisfiesContract(String range, String version) {
  final want = RegExp(r'^\^(\d+)(?:\.(\d+))?(?:\.(\d+))?$').firstMatch(range);
  final have = RegExp(r'^(\d+)\.(\d+)\.(\d+)$').firstMatch(version);
  if (want == null || have == null) return false;
  int part(RegExpMatch m, int i) => int.parse(m.group(i) ?? '0');
  final wantMajor = part(want, 1);
  final wantMinor = part(want, 2);
  final wantPatch = part(want, 3);
  final major = part(have, 1);
  final minor = part(have, 2);
  final patch = part(have, 3);
  if (major != wantMajor) return false;
  // Below 1.0.0 a minor is a breaking change (semver caret semantics).
  if (major == 0 && minor != wantMinor) return false;
  if (minor != wantMinor) return minor > wantMinor;
  return patch >= wantPatch;
}

/// Whether every version [range] admits is at least [version] and has its
/// major, so a bundle that declares `^1.3` needs what 1.3.0 added and `^1` does
/// not. A range that cannot be read does not match.
bool contractStartsAt(String range, String version) {
  final want = RegExp(r'^\^(\d+)(?:\.(\d+))?(?:\.(\d+))?$').firstMatch(range);
  final have = RegExp(r'^(\d+)\.(\d+)\.(\d+)$').firstMatch(version);
  if (want == null || have == null) return false;
  int part(RegExpMatch m, int i) => int.parse(m.group(i) ?? '0');
  if (part(want, 1) != part(have, 1)) return false;
  final floor = [part(want, 1), part(want, 2), part(want, 3)];
  final needed = [part(have, 1), part(have, 2), part(have, 3)];
  for (var i = 0; i < 3; i++) {
    if (floor[i] != needed[i]) return floor[i] > needed[i];
  }
  return true;
}
