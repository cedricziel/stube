import 'dart:convert';

import 'package:stube_api/stube_api.dart';
import 'package:test/test.dart';

void main() {
  const id = 'stube:photos:asset:01a26f42-61de-7532-a567-24ef9be60008';

  group('PhotosUpdateAlbum cover', () {
    test('left out sends no cover key', () {
      expect(const PhotosUpdateAlbum(title: 'Alps').toJson(), {
        'title': 'Alps',
      });
      expect(const PhotosUpdateAlbum().toJson(), isEmpty);
    });

    test('set sends the photo id', () {
      final body = const PhotosUpdateAlbum(cover: Patch.set(id)).toJson();

      expect(body, {'cover': id});
    });

    test('clear sends an explicit null, which is told apart from left out', () {
      final cleared = const PhotosUpdateAlbum(cover: Patch.clear()).toJson();
      final left = const PhotosUpdateAlbum(title: 'Alps').toJson();

      expect(cleared, {'cover': null});
      expect(cleared.containsKey('cover'), isTrue);
      expect(left.containsKey('cover'), isFalse);
      expect(jsonEncode(cleared), '{"cover":null}');
    });

    test('the other fields keep their omit-when-null shape beside a cover', () {
      final body = const PhotosUpdateAlbum(
        title: 'Alps',
        sort: 'taken_asc',
        cover: Patch.clear(),
      ).toJson();

      expect(body, {'title': 'Alps', 'sort': 'taken_asc', 'cover': null});
    });

    test('fromJson reads left out, null and a value back', () {
      final left = PhotosUpdateAlbum.fromJson({'title': 'Alps'});
      final cleared = PhotosUpdateAlbum.fromJson({'cover': null});
      final set = PhotosUpdateAlbum.fromJson({'cover': id});

      expect(left.cover, isNull);
      expect(cleared.cover, const Patch<String>.clear());
      expect(set.cover, const Patch.set(id));
      expect(cleared.toJson(), {'cover': null});
      expect(set.toJson(), {'cover': id});
      expect(left.toJson(), {'title': 'Alps'});
    });
  });
}
