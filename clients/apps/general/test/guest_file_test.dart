import 'dart:async';
import 'dart:io';

import 'package:flutter_test/flutter_test.dart';
import 'package:general/guest_page.dart';
import 'package:general/guest_request.dart';

class _ShortFile implements File {
  _ShortFile(this._length, this._chunks);

  final int _length;
  final List<List<int>> _chunks;

  @override
  Future<int> length() async => _length;

  @override
  Stream<List<int>> openRead([int? start, int? end]) =>
      Stream.fromIterable(_chunks);

  @override
  dynamic noSuchMethod(Invocation invocation) => super.noSuchMethod(invocation);
}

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

    await sized(0);
    expect(await readGuestFile(file), isEmpty);
    await sized(3 * 1024 * 1024);
    expect((await readGuestFile(file)).length, 3 * 1024 * 1024);
    await sized(100 * 1024 * 1024 + 1);
    await expectLater(readGuestFile(file), throwsA(GuestFailure.refused));
  });

  for (final (label, chunks) in [
    (
      'ends short',
      [
        [1],
        [2],
      ],
    ),
    (
      'grows',
      [
        [1, 2, 3],
        [4, 5],
      ],
    ),
  ]) {
    test('a guest file that $label is refused as a read error', () async {
      final file = _ShortFile(4, chunks);
      await expectLater(
        readGuestFile(file),
        throwsA(isA<FileSystemException>()),
      );
    });
  }
}
