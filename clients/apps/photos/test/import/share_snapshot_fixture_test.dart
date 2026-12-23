import 'dart:io';

import 'package:flutter_test/flutter_test.dart';
import 'package:photos/backup/account_scope.dart';
import 'package:photos/import/share_eligibility.dart';
import 'package:photos/import/share_snapshot.dart';

/// The snapshot the app writes is the one the iPhone Share extension reads: the golden files are what
/// the Dart codec writes for a fixed snapshot, and the extension's XCTests (`SnapshotGateTests`) read
/// the same files through the Swift gate. A change to the codec that these files do not follow fails
/// here; a change to the gate that cannot read them fails there. Set `PHOTOS_SNAPSHOT_FIXTURES=write`
/// to rewrite them.
void main() {
  const dir = 'ios/ShareExtensionTests/Fixtures';
  const ada = AccountScope(server: 'https://home.example', account: 'ada');
  // 2026-12-23T11:00:00Z, an hour before the XCTests' fixed "now".
  final writtenAt = DateTime.utc(2026, 12, 23, 11);

  ShareSnapshot snapshot({String? signIn}) => ShareSnapshot(
    schema: 1,
    writtenAt: writtenAt,
    generation: 7,
    active: ada,
    accounts: [
      SnapshotAccount(
        scope: ada,
        household: 'h1',
        label: 'Home',
        signIn: signIn,
        albums: [
          SnapshotAlbum(
            id: 'stube:photos:album:0190f0f0-0000-7000-8000-000000000001',
            name: 'Trip',
            seenAt: DateTime.utc(2026, 12, 20, 8),
          ),
        ],
      ),
    ],
  );

  final fixtures = {
    '$dir/share-snapshot-v1.json': snapshot(signIn: 's1'),
    '$dir/share-snapshot-no-sign-in.json': snapshot(),
  };

  for (final entry in fixtures.entries) {
    test(
      'the_golden_file_${entry.key.split('/').last}_is_what_the_codec_writes',
      () {
        final text = ShareSnapshotCodec.encode(entry.value);
        if (Platform.environment['PHOTOS_SNAPSHOT_FIXTURES'] == 'write') {
          File(entry.key).writeAsStringSync('$text\n');
        }
        expect(File(entry.key).readAsStringSync().trim(), text);
      },
    );
  }

  test('the_golden_file_reads_back_through_the_apps_own_codec', () {
    final back = ShareSnapshotCodec.decode(
      File('$dir/share-snapshot-v1.json').readAsStringSync(),
    );
    expect(back.accounts.single.signIn, 's1');
    expect(back.accounts.single.albums.single.name, 'Trip');
    expect(back.generation, 7);
  });
}
