import 'map_words.dart';

/// German, with "du" or, when [formal], with "Sie".
class GermanMapWords extends MapWords {
  /// Creates the words.
  const GermanMapWords({this.formal = false});

  /// Whether the person is addressed with "Sie".
  final bool formal;

  @override
  String get title => 'Karte';
  @override
  String get loading => 'Karte wird geladen';
  @override
  String get failed => 'Die Karte konnte nicht geladen werden';
  @override
  String get map => 'Karte ${formal ? 'Ihrer' : 'deiner'} Fotos';
  @override
  String get zoomIn => 'Vergrößern';
  @override
  String get zoomOut => 'Verkleinern';
  @override
  String get world => 'Ganze Welt zeigen';
  @override
  String get somewhere => 'Verschiedene Orte';
  @override
  String cluster(String place, int photos, String shown) =>
      '$place, ${photos == 1 ? '1 Foto' : '$shown Fotos'}';
  @override
  String get stale => 'Die Fotos hier konnten nicht geladen werden.';
  @override
  String get tryAgain => 'Noch einmal versuchen';
  @override
  String get none => 'Noch kein Foto hat einen Ort';
  @override
  String get noneMeaning =>
      'Hier erscheinen Fotos, die ihren Aufnahmeort enthalten. Kameras und '
      'Handys speichern ihn nur, wenn der Standort eingeschaltet ist.';
  @override
  String get back => 'Zurück zur Karte';
  @override
  String get area => 'Fotos auf der Karte';
}
