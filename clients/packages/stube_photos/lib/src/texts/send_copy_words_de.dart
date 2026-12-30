import '../photos_send_copy.dart' show PhotosSendCopyStatus;
import '../photos_send_copy_panel.dart' show PhotosCopyAction;
import 'send_copy_words.dart';

/// [device] after "diesem": an iPhone or iPad by its name, any other as "Gerät".
String germanDevice(String device) => device.startsWith('i') ? device : 'Gerät';

/// German, with "du" or, when [formal], with "Sie".
class GermanSendCopyWords extends SendCopyWords {
  /// Creates the words.
  const GermanSendCopyWords({this.formal = false});

  /// Whether the person is addressed with "Sie".
  final bool formal;

  String _say(String informal, String polite) => formal ? polite : informal;

  String get _library => _say('deiner Fotomediathek', 'Ihrer Fotomediathek');
  String get _untilChosen => _say(
    'Gesendet wird erst, wenn du im nächsten Schritt eine App oder eine Person auswählst.',
    'Gesendet wird erst, wenn Sie im nächsten Schritt eine App oder eine Person auswählen.',
  );

  @override
  String save(
    String device, {
    required bool video,
    required bool again,
    required SavedMotion motion,
  }) {
    final what = again ? 'eine weitere Kopie des Originals' : 'das Original';
    final motionToo = switch (motion) {
      SavedMotion.none => '',
      SavedMotion.livePhoto => ', mit seiner Bewegung als Live Photo,',
      SavedMotion.video => ', dazu seine Bewegung als Video,',
    };
    return 'Fügt $what unverändert$motionToo zu $_library auf diesem '
        '${germanDevice(device)} hinzu. Darin kann stehen, wo und wann das '
        '${video ? 'Video' : 'Foto'} aufgenommen wurde.';
  }

  @override
  String sendOriginal({required bool video}) =>
      'Das sendet die Originaldatei, unverändert. Darin kann stehen, wo und '
      'wann das ${video ? 'Video' : 'Foto'} aufgenommen wurde. $_untilChosen';
  @override
  String get sendPreview =>
      'Das sendet eine Kopie in Bildschirmgröße. Sie kann Metadaten enthalten. $_untilChosen';
  @override
  String get sendCleaned =>
      'Das sendet statt des Originals eine Kopie des Fotos ohne Metadaten. '
      'Entfernt werden: wo, wann und von wem es aufgenommen wurde, die Kamera '
      'und ihre Einstellungen, dazu Bildtext und Bewertung. Erhalten bleiben '
      'das Bild selbst, unverändert, und seine Ausrichtung. Was auf dem Bild '
      'zu sehen ist, etwa Orte, Schilder oder Menschen, bleibt sichtbar. Das '
      'geht nur bei unterstützten JPEG-Fotos. Andere Formate wie HEIC gehen '
      'nicht, und viele Handyfotos enthalten einen Bewegungsclip, eine '
      'Tiefenkarte, eine HDR-Gain-Map oder ein ungewöhnliches Farbprofil, die '
      'die App nicht sicher umschreiben kann. Dann wird nichts gesendet. '
      '$_untilChosen';
  @override
  String get original => 'Original';
  @override
  String get preview => 'Vorschau';
  @override
  String get removeMetadata => 'Metadaten entfernen (nur JPEG)';
  @override
  String get cancel => 'Abbrechen';
  @override
  String saveTo(String device) =>
      'Auf diesem ${germanDevice(device)} speichern';
  @override
  String get saveAgain => 'Noch einmal speichern';
  @override
  String get chooseWhere => 'Ziel auswählen';
  @override
  String preparing({required bool preview}) => preview
      ? 'Eine Vorschau wird vorbereitet'
      : 'Eine Kopie des Originals wird vorbereitet';
  @override
  String get saving => 'Wird in $_library gespeichert';
  @override
  String get dismiss => 'OK';
  @override
  String saved(SavedMotion motion) => switch (motion) {
    SavedMotion.none => 'Unverändert in $_library gespeichert.',
    SavedMotion.livePhoto =>
      'Unverändert als Live Photo in $_library gespeichert.',
    SavedMotion.video =>
      'Unverändert in $_library gespeichert: das Foto und daneben seine Bewegung als Video.',
  };
  @override
  String get savedWithoutMotion =>
      'Das Foto wurde in $_library gespeichert, aber ohne seine Bewegung.';

  @override
  String? failure(
    PhotosSendCopyStatus status,
    String device, {
    required bool preview,
    required PhotosCopyAction action,
    required bool video,
  }) {
    final send = action == PhotosCopyAction.send;
    final nothing = send
        ? 'Nichts wurde geteilt.'
        : 'Nichts wurde gespeichert.';
    final kind = video ? 'Video' : 'Foto';
    final dem = germanDevice(device);
    return switch (status) {
      PhotosSendCopyStatus.metadataNotRemoved =>
        'Die Metadaten ließen sich aus diesem Foto nicht entfernen, deshalb '
            'wurde nichts geteilt. Das geht nur bei unterstützten JPEG-Fotos: '
            'Andere Formate und Fotos mit einem Bewegungsclip, einer '
            'Tiefenkarte, einer HDR-Gain-Map oder einem ungewöhnlichen '
            'Farbprofil lassen sich nicht sicher umschreiben. '
            '${_say('Schalte', 'Schalten Sie')} „Metadaten entfernen“ aus, um '
            'stattdessen das Original zu senden.',
      PhotosSendCopyStatus.unsupported when video => _say(
        'Dein $dem kann diese Art Video nicht speichern. Sende stattdessen eine Kopie.',
        'Ihr $dem kann diese Art Video nicht speichern. Senden Sie stattdessen eine Kopie.',
      ),
      PhotosSendCopyStatus.tooLarge when video =>
        'Dieses Video ist zu groß, um es hier zu ${send ? 'senden' : 'speichern'}. '
            '${_say('Öffne', 'Öffnen Sie')} Stube in einem Browser, um es '
            'herunterzuladen.',
      PhotosSendCopyStatus.tooLarge =>
        'Dieses Foto ist zu groß, um es ${send ? 'als Kopie zu senden' : 'zu speichern'}. $nothing',
      PhotosSendCopyStatus.unavailable =>
        '${preview ? 'Die Vorschau' : 'Das Original'} ist gerade nicht verfügbar. $nothing',
      PhotosSendCopyStatus.failed =>
        'Die Kopie ließ sich nicht vorbereiten. $nothing '
            '${_say('Versuche', 'Versuchen Sie')} es noch einmal.',
      PhotosSendCopyStatus.permissionDenied =>
        'Photos darf nichts zu $_library hinzufügen. $nothing '
            '${_say('Erlaube es in den Einstellungen und versuche', 'Erlauben Sie es in den Einstellungen und versuchen Sie')} '
            'es dann noch einmal.',
      PhotosSendCopyStatus.noSpace =>
        'Auf diesem $dem ist nicht genug Platz. $nothing',
      PhotosSendCopyStatus.unconfirmed when !send =>
        '${_say('Dein', 'Ihr')} $dem hat nicht gemeldet, ob das $kind '
            'gespeichert wurde. ${_say('Sieh', 'Sehen Sie')} in $_library nach, '
            'bevor ${_say('du es noch einmal versuchst', 'Sie es noch einmal versuchen')}.',
      PhotosSendCopyStatus.unsupported =>
        'Dieses $dem kann diese Art $kind nicht speichern. $nothing',
      _ => null,
    };
  }
}
