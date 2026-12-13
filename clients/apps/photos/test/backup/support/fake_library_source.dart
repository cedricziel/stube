import 'package:photos/backup/library_source.dart';

/// A library the test controls; counts how often content is opened.
final class FakeLibrarySource implements LibrarySource {
  FakeLibrarySource(
    this.library, {
    this.level = LibraryAccess.full,
    this.failure,
    this.failAfter = 0,
    this.accessFailure,
  });

  /// Newest first, as the contract requires.
  List<LibraryAsset> library;
  LibraryAccess level;
  Object? failure;

  /// How many assets are yielded before [failure] is thrown.
  int failAfter;
  Object? accessFailure;
  int opens = 0;
  int enumerations = 0;

  @override
  Future<LibraryAccess> access() async {
    final f = accessFailure;
    if (f != null) throw f;
    return level;
  }

  @override
  Stream<LibraryAsset> assets() async* {
    enumerations++;
    var yielded = 0;
    for (final asset in library) {
      final f = failure;
      if (f != null && yielded >= failAfter) throw f;
      yield asset;
      yielded++;
    }
  }

  @override
  Stream<List<int>> open(String localId, String resource) {
    opens++;
    return const Stream.empty();
  }
}
