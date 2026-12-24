import 'dart:io';

import 'package:flutter/foundation.dart' show setEquals;

import 'backup_ledger.dart';
import 'backup_registration.dart';
import 'library_source.dart';
import 'phone_albums.dart';

/// Makes the albums the backup covers appear in Stube (mobile-apps A36): the selected ones, or
/// with all photos every album [source] lists, which has no cloud-shared one. Nothing is asked
/// of [remote] while backup or the switch is off, and nothing more once the saved choice changed
/// or [stopped] says so.
Future<void> appearPhoneAlbums({
  required Directory durable,
  required AccountScope scope,
  required LibrarySource source,
  required Future<Map<String, String>> Function() uploaded,
  required String deviceName,
  required PhoneAlbumRemote remote,
  required bool Function() stopped,
}) async {
  final setup = await readBackupSetup(durable, scope);
  if (setup == null || source is! LibraryAlbumSource) return;
  final chosen = setup.albums;
  final record = PhoneAlbumRecord.of(durable);
  Future<bool> wanted() async {
    if (stopped()) return false;
    final now = await readBackupSetup(durable, scope);
    return now != null &&
        !now.off &&
        setEquals(now.albums, chosen) &&
        await record.enabled(selected: chosen != null);
  }

  if (!await wanted()) return;
  final albums = <PhoneAlbumContents>[];
  for (final album in await source.albums()) {
    if (album.count == 0 || !(chosen?.contains(album.id) ?? true)) continue;
    albums.add(
      PhoneAlbumContents(
        id: album.id,
        name: album.name,
        assetIds: await source.assetsInAlbums({album.id}),
      ),
    );
  }
  await PhoneAlbumSync(
    record: record,
    remote: remote,
    deviceName: deviceName,
    wanted: wanted,
  ).sync(albums, await uploaded());
}
