import 'dart:io';

import 'package:flutter_test/flutter_test.dart';
import 'package:general/guest_page.dart';
import 'package:general/guest_request.dart';

void main() {
  test('a guest file holds up to 100 MiB', () async {
    final folder = await Directory.systemTemp.createTemp('guest');
    addTearDown(() => folder.delete(recursive: true));
    final file = File('${folder.path}/film.mp4');
    Future<void> sized(int bytes) async {
      final handle = await file.open(mode: FileMode.write);
      await handle.truncate(bytes);
      await handle.close();
    }

    await sized(3 * 1024 * 1024);
    expect((await readGuestFile(file)).length, 3 * 1024 * 1024);
    await sized(100 * 1024 * 1024 + 1);
    await expectLater(readGuestFile(file), throwsA(GuestFailure.refused));
  });
}
