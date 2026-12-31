import 'package:stube_core/stube_core.dart' show StepUpProblem;

import 'members_texts.dart';

/// German, with "du" or, when [formal], with "Sie".
class GermanMembersTexts extends MembersTexts {
  /// Creates the texts.
  const GermanMembersTexts({this.formal = false});

  /// Whether the person is addressed with "Sie".
  final bool formal;

  String _say(String informal, String polite) => formal ? polite : informal;

  String get _unanswered => 'Es kam keine Bestätigung.';

  @override
  String get title => 'Mitglieder des Haushalts';
  @override
  String get loading => 'Mitglieder werden geladen';
  @override
  String get notLoaded =>
      'Die Mitglieder des Haushalts konnten nicht geladen werden.';
  @override
  String get deniedHousehold => _say(
    'Kein Zugriff. Prüfe deinen Haushalt.',
    'Kein Zugriff. Prüfen Sie Ihren Haushalt.',
  );
  @override
  String get deniedRole => _say(
    'Kein Zugriff. Prüfe deine Rolle im Haushalt.',
    'Kein Zugriff. Prüfen Sie Ihre Rolle im Haushalt.',
  );
  @override
  String get rolesAdvice =>
      'Diese Rollen gelten nur in diesem Haushalt. Die Verwaltung des Servers ist davon getrennt.';
  @override
  String get reload => 'Neu laden';
  @override
  String get cancel => 'Abbrechen';
  @override
  String get done => 'Fertig';
  @override
  String role(String role) => switch (role) {
    'owner' => 'Haushaltsleitung',
    'admin' => 'Admin',
    'member' => 'Mitglied',
    'guest' => 'Gast',
    _ => role,
  };
  @override
  String memberRole(String role, {required bool self}) {
    final name = role == 'admin' ? 'Admin des Haushalts' : this.role(role);
    return self ? '$name (${_say('du', 'Sie')})' : name;
  }

  @override
  String onlyOwner(String house) => _say(
    'Nur du leitest „$house“. Deshalb kannst du den Haushalt nicht verlassen. Gib dafür zuerst im Web unter „Verwaltung“ jemand anderem die Haushaltsleitung.',
    'Nur Sie leiten „$house“. Deshalb können Sie den Haushalt nicht verlassen. Geben Sie dafür zuerst im Web unter „Verwaltung“ jemand anderem die Haushaltsleitung.',
  );
  @override
  String gone(String name, String house, {required bool self}) => self
      ? '${_say('Du bist', 'Sie sind')} kein Mitglied von „$house“ mehr.'
      : '$name ist kein Mitglied von „$house“ mehr.';
  @override
  String roleChanged(String name, {required bool self}) => self
      ? _say(
          'Deine Rolle hat sich geändert, und du bist weiter Mitglied. Prüfe die Rolle und versuche es noch einmal.',
          'Ihre Rolle hat sich geändert, und Sie sind weiter Mitglied. Prüfen Sie die Rolle und versuchen Sie es noch einmal.',
        )
      : 'Die Rolle von $name hat sich geändert. Deshalb wurde nichts entfernt. $_checkRole';

  String get _checkRole => _say(
    'Prüfe sie und versuche es noch einmal.',
    'Prüfen Sie sie und versuchen Sie es noch einmal.',
  );

  @override
  String removed(String name, String house, {required bool self}) => self
      ? _say(
          'Du hast „$house“ verlassen. Melde dich neu an, um fortzufahren.',
          'Sie haben „$house“ verlassen. Melden Sie sich neu an, um fortzufahren.',
        )
      : '$name wurde aus „$house“ entfernt.';
  @override
  String removalUnconfirmed(String name, {required bool self}) {
    final what = self
        ? 'ob ${_say('du noch Mitglied bist', 'Sie noch Mitglied sind')}'
        : 'ob $name noch Mitglied ist';
    return '$_unanswered ${_say('Versuche', 'Versuchen Sie')} es noch einmal, um zu prüfen, $what.';
  }

  @override
  String remove([String? name]) =>
      name == null ? 'Entfernen' : '$name entfernen';
  @override
  String removeQuestion(String name, String house, {required bool self}) =>
      self ? '„$house“ verlassen?' : '$name aus „$house“ entfernen?';
  @override
  String removeEffect(String name, String house, {required bool self}) => self
      ? _say(
          'Du verlierst sofort den Zugriff auf „$house“, und deine App-Passwörter und Zugriffstoken dafür werden gelöscht. Deine eigenen Dateien und Fotos bleiben auf dem Server, wo andere Mitglieder sie nicht öffnen können. Wenn du nicht wieder beitrittst, werden nach 30 Tagen dein privater Kalender, deine privaten Kontakte, deine private Aufgabenliste und alle weiteren, die nur du sehen kannst, gelöscht. Was du davon teilst, bleibt für alle, die es sehen können. Was du sonst mit anderen geteilt hast, bleibt geteilt. Stube Hub meldet dich ab. Melde dich neu an, um einen anderen Haushalt zu verwenden.',
          'Sie verlieren sofort den Zugriff auf „$house“, und Ihre App-Passwörter und Zugriffstoken dafür werden gelöscht. Ihre eigenen Dateien und Fotos bleiben auf dem Server, wo andere Mitglieder sie nicht öffnen können. Wenn Sie nicht wieder beitreten, werden nach 30 Tagen Ihr privater Kalender, Ihre privaten Kontakte, Ihre private Aufgabenliste und alle weiteren, die nur Sie sehen können, gelöscht. Was Sie davon teilen, bleibt für alle, die es sehen können. Was Sie sonst mit anderen geteilt haben, bleibt geteilt. Stube Hub meldet Sie ab. Melden Sie sich neu an, um einen anderen Haushalt zu verwenden.',
        )
      : '$name verliert sofort den Zugriff auf „$house“, und die App-Passwörter und Zugriffstoken dieses Kontos dafür werden gelöscht. '
            'Eigene Dateien und Fotos bleiben auf dem Server, wo andere Mitglieder sie nicht öffnen können. '
            'Wenn $name nicht wieder beitritt, werden nach 30 Tagen der private Kalender, die privaten Kontakte, die private Aufgabenliste und alle weiteren, die nur $name sehen kann, gelöscht. '
            'Was davon geteilt ist, bleibt für alle, die es sehen können. Was $name sonst mit anderen geteilt hat, bleibt geteilt.';
  @override
  String removing({required bool self}) =>
      self ? 'Haushalt wird verlassen' : 'Mitglied wird entfernt';
  @override
  String confirmRemoval({required bool self, required bool again}) =>
      switch ((self, again)) {
        (true, false) => 'Haushalt verlassen',
        (true, true) => 'Noch einmal verlassen',
        (false, false) => 'Mitglied entfernen',
        (false, true) => 'Noch einmal entfernen',
      };
  @override
  String signOutNotSent(String name) =>
      'Die Rolle von $name hat sich geändert. Deshalb wurde die Anfrage nicht gesendet. $_checkRole';
  @override
  String signedOut(String name, String house) =>
      '$name wurde auf allen Geräten von „$house“ abgemeldet.';
  @override
  String mayBeSignedOut(String name) =>
      'Eine frühere Anfrage hat $name vielleicht abgemeldet.';
  @override
  String mayBeSignedIn(String name) =>
      '$name ist vielleicht noch angemeldet. ${_say('Versuche', 'Versuchen Sie')} es noch einmal, um sicher zu sein.';
  @override
  String notSignedOut(String name) => '$name wurde nicht abgemeldet.';
  @override
  String get memberNotFound =>
      'Der Server konnte dieses Mitglied nicht finden.';
  @override
  String get stillAsksForSignIn =>
      'Der Server verlangt weiter eine neuere Anmeldung.';
  @override
  String get notConfirmed => 'Der Server hat das nicht bestätigt.';
  @override
  String signOut([String? name]) => name == null
      ? 'Auf allen Geräten abmelden'
      : '$name auf allen Geräten abmelden';
  @override
  String signOutQuestion(String name) => '$name auf allen Geräten abmelden?';
  @override
  String signOutEffect(String name, String house) =>
      'Browser, Apps und verbundene Geräte, etwa die Sicherung eines Handys, verlieren den Zugriff auf „$house“, bis $name sich neu anmeldet. '
      '$name bleibt Mitglied, und nichts wird gelöscht. Andere Haushalte sind nicht betroffen. '
      '${_say('Vielleicht musst du dich vorher selbst neu anmelden.', 'Vielleicht müssen Sie sich vorher selbst neu anmelden.')}';
  @override
  String revokeToo(String house) =>
      'Auch App-Passwörter und Zugriffstoken für „$house“ widerrufen';
  @override
  String get otherwiseKept => 'Sonst funktionieren sie weiter.';
  @override
  String get waitingForSignIn =>
      _say('Hub wartet auf deine Anmeldung', 'Hub wartet auf Ihre Anmeldung');
  @override
  String get signingOut => 'Wird abgemeldet';
  @override
  String confirmSignOut({required bool again}) =>
      again ? 'Noch einmal abmelden' : 'Abmelden';
  @override
  String stepUp(StepUpProblem problem, {String? house}) => switch (problem) {
    StepUpProblem.cancelled => _say(
      'Du hast die Anmeldung nicht abgeschlossen.',
      'Sie haben die Anmeldung nicht abgeschlossen.',
    ),
    StepUpProblem.denied => _say(
      'Diese Anmeldung wurde nicht zugelassen. Verwende dein eigenes Konto für ${house == null ? 'diesen Haushalt' : '„$house“'}.',
      'Diese Anmeldung wurde nicht zugelassen. Verwenden Sie Ihr eigenes Konto für ${house == null ? 'diesen Haushalt' : '„$house“'}.',
    ),
    StepUpProblem.otherAccount => _say(
      'Jemand anderes hat sich angemeldet. Deshalb wurde die Anmeldung nicht verwendet. Du bist weiter mit deinem eigenen Konto angemeldet.',
      'Jemand anderes hat sich angemeldet. Deshalb wurde die Anmeldung nicht verwendet. Sie sind weiter mit Ihrem eigenen Konto angemeldet.',
    ),
    StepUpProblem.otherHousehold => 'Die Anmeldung war für einen anderen Haushalt. Deshalb wurde sie nicht verwendet.',
    StepUpProblem.abandoned => _say(
      'Dein Haushalt oder deine Anmeldung hat sich geändert.',
      'Ihr Haushalt oder Ihre Anmeldung hat sich geändert.',
    ),
    StepUpProblem.failed => _say(
      'Die neue Anmeldung hat nicht funktioniert. Prüfe deine Verbindung und versuche es noch einmal.',
      'Die neue Anmeldung hat nicht funktioniert. Prüfen Sie Ihre Verbindung und versuchen Sie es noch einmal.',
    ),
  };
  @override
  String get invitations => 'Offene Einladungen';
  @override
  String get invitationsNotLoaded =>
      'Die Einladungen konnten nicht geladen werden.';
  @override
  String get noInvitations => 'Keine offenen Einladungen.';
  @override
  String invitationState(
    String expires, {
    required int uses,
    required int of,
  }) => 'Gültig bis $expires · $uses von $of verwendet';
  @override
  String get revoke => 'Widerrufen';
  @override
  String revokeOne(String role, String expires) =>
      'Einladung als ${this.role(role)}, gültig bis $expires, widerrufen';
  @override
  String revokeQuestion(String role, String expires) =>
      'Die Einladung als ${this.role(role)} widerrufen, die bis $expires gültig ist? Ihr Link funktioniert dann nicht mehr.';
  @override
  String get revoking => 'Einladung wird widerrufen';
  @override
  String confirmRevoke({required bool again}) =>
      again ? 'Noch einmal widerrufen' : 'Einladung widerrufen';
  @override
  String get revoked => 'Die Einladung wurde widerrufen.';
  @override
  String get invitationGone =>
      'Diese Einladung ist nicht mehr offen. Vielleicht wurde sie verwendet oder widerrufen, oder sie ist abgelaufen. ${_say('Sieh', 'Sehen Sie')} in der Liste der Mitglieder nach.';
  @override
  String get revokeUnconfirmed =>
      '$_unanswered ${_say('Versuche', 'Versuchen Sie')} es noch einmal, um diese Einladung zu prüfen.';
  @override
  String get invite => 'Mitglied einladen';
  @override
  String inviteQuestion(String house) => 'Ein Mitglied zu „$house“ einladen?';
  @override
  String get inviteEffect =>
      'Wer den Link hat, kann damit innerhalb von sieben Tagen einmal als Mitglied beitreten.';
  @override
  String confirmInvite({required bool again}) =>
      again ? 'Einladung noch einmal versuchen' : 'Einladung erstellen';
  @override
  String get inviting => 'Einladung wird erstellt';
  @override
  String get shareAdvice => _say(
    'Schick diesen Link nur der Person, die du einlädst. Er funktioniert einmal und gilt sieben Tage, wenn ihn niemand vorher widerruft.',
    'Schicken Sie diesen Link nur der Person, die Sie einladen. Er funktioniert einmal und gilt sieben Tage, wenn ihn niemand vorher widerruft.',
  );
  @override
  String get shareInvitation => 'Einladung teilen';
  @override
  String get linkUnverified =>
      'Der Link der Einladung konnte nicht geprüft werden.';
  @override
  String get inviteUnconfirmed =>
      '$_unanswered ${_say('Versuche', 'Versuchen Sie')} es noch einmal, um dieselbe Einladung zu bekommen.';
  @override
  String get inviteTooLate =>
      'Für einen sicheren neuen Versuch ist es zu spät. Die erste Einladung ist vielleicht noch gültig.';
}
