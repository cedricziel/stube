import 'package:flutter/widgets.dart' show BuildContext;
import 'package:stube_ui/stube_ui.dart';

import 'map_words_de.dart';

/// The words of the map and of the photos of one place, as on the web.
abstract class MapWords {
  /// For the languages.
  const MapWords();

  /// The words in the language of the screen around [context].
  static MapWords of(BuildContext context) =>
      switch (StubeTranslated.languageOf(context)) {
        StubeLanguage.english => const EnglishMapWords(),
        StubeLanguage.german => const GermanMapWords(),
        StubeLanguage.germanFormal => const GermanMapWords(formal: true),
      };

  /// The page, and the row that opens it.
  String get title;

  /// While it is read.
  String get loading;

  /// It could not be read.
  String get failed;

  /// The map itself, for a screen reader.
  String get map;

  /// Comes closer.
  String get zoomIn;

  /// Goes further away.
  String get zoomOut;

  /// Goes as far away as it can.
  String get world;

  /// In place of a name for photos that share no place.
  String get somewhere;

  /// A cluster for a screen reader: [shown] is [photos] as it is written.
  String cluster(String place, int photos, String shown);

  /// The map is there, and the photos of this part are not.
  String get stale;

  /// Does it once more.
  String get tryAgain;

  /// No photo says where it was taken.
  String get none;

  /// What makes a photo appear.
  String get noneMeaning;

  /// Returns to the map.
  String get back;

  /// Above the photos of an area without a name.
  String get area;

  /// Whose data the map is.
  String get credit => 'GeoNames, Natural Earth';
}

/// English.
class EnglishMapWords extends MapWords {
  /// Creates the words.
  const EnglishMapWords();

  @override
  String get title => 'Map';
  @override
  String get loading => 'Loading the map';
  @override
  String get failed => 'The map could not be loaded';
  @override
  String get map => 'Map of your photos';
  @override
  String get zoomIn => 'Zoom in';
  @override
  String get zoomOut => 'Zoom out';
  @override
  String get world => 'Show the whole world';
  @override
  String get somewhere => 'Different places';
  @override
  String cluster(String place, int photos, String shown) =>
      '$place, ${photos == 1 ? '1 photo' : '$shown photos'}';
  @override
  String get stale => 'The photos here could not be loaded.';
  @override
  String get tryAgain => 'Try again';
  @override
  String get none => 'No photo has a place yet';
  @override
  String get noneMeaning =>
      'Photos appear here when they say where they were taken. Cameras and '
      'phones save that only with the location turned on.';
  @override
  String get back => 'Back to the map';
  @override
  String get area => 'Photos on the map';
}
