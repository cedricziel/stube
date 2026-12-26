import 'package:flutter/services.dart';
import 'package:stube_core/desktop_folder.dart';
import 'package:stube_core/reviewed_edit.dart';

/// Read an exact local entry for review. A refused or ambiguous read cannot
/// identify a draft, even when its bytes match a previous inspection.
Future<LocalEdit?> readMacSnapshot({
  required String scope,
  required String folder,
  required String destination,
  required String directoryIdentity,
  required String name,
}) async {
  if (!safeName(name) || directoryIdentity.isEmpty) return null;
  const channel = MethodChannel('dev.stube.general/offline');
  final reply = await channel.invokeMethod<Object?>('reviewSnapshot', {
    'scope': scope,
    'folder': folder,
    'destination': destination,
    'identity': directoryIdentity,
    'name': name,
  });
  if (reply
      case {
        'name': final String actual,
        'identity': final String identity,
        'bytes': final Uint8List bytes,
      }
      when actual == name &&
          identity.isNotEmpty &&
          bytes.length <= 16 * 1024 * 1024) {
    return (name: actual, identity: identity, bytes: bytes);
  }
  return null;
}
