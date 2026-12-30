import 'package:http/http.dart' as http;
import 'package:stube_core/stube_core.dart';
import 'package:stube_module/module_web_view.dart'
    show UiManifestClient, UiManifestException, UiManifestFailure;
import 'package:stube_module/stube_module.dart';

import 'files_link.dart';
import 'texts/hub_texts.dart';

/// Opens a pasted Files link in the Files page (mobile-apps task 26.1a).
///
/// Everything is decided for the account and household [session] holds when [open] starts. The
/// link is checked on its own first, then against the server's UI manifest (Files is on, the
/// session may read it, the server declares the link's route), then the household's own lookup
/// (`POST /objects/resolve`) must show that exact folder or file. Only then is [showRoute] called.
/// The account's token goes to its own server for those two reads and nowhere else; the link is
/// never loaded, fetched or forwarded.
final class FilesLinkOpener {
  /// Creates the opener for [session].
  FilesLinkOpener({
    required this.session,
    required this.httpClient,
    required this.isCurrent,
    required this.onAuthenticationFailure,
    required this.showRoute,
    required this.says,
  });

  /// The words for a link that does not open.
  final HubTexts says;

  /// The signed-in account.
  final AccountSession session;

  /// The client every request goes through.
  final http.Client httpClient;

  /// Whether the screen that asked still stands; false drops the answer.
  final bool Function() isCurrent;

  /// Ends the account when the server confirmed it no longer accepts it.
  final Future<void> Function(AccountSession session) onAuthenticationFailure;

  /// Shows the module-relative [path] in Files; called once, only for a link that passed. False
  /// when Files can no longer be shown.
  final Future<bool> Function(String path) showRoute;

  /// Opens [text] and returns null, or the words that say why it was not opened. [pasted] is
  /// false when another app handed the link over, which only changes how a refusal is worded.
  /// [onRefusal] hears why before the words are returned, for a caller that sends some refusals
  /// elsewhere.
  Future<String?> open(
    String text, {
    bool pasted = true,
    void Function(FilesLinkRefusal refusal)? onRefusal,
  }) async {
    final host = session.server.origin.host;
    String message(FilesLinkRefusal refusal, [String? household]) {
      onRefusal?.call(refusal);
      return says.linkRefused(
        refusal,
        host: host,
        household: household,
        pasted: pasted,
      );
    }

    final (link, refused) = FilesLink.parse(text, session.server.origin);
    if (link == null) return message(refused!);

    final household = session.tokens.household;
    if (household == null) return message(FilesLinkRefusal.unavailable);
    bool same() => isCurrent() && session.tokens.household == household;

    final Map<String, Object?> json;
    try {
      json = await UiManifestClient.forSession(
        session,
        httpClient: httpClient,
        isCurrent: same,
      ).read();
    } on UiManifestException catch (e) {
      return message(switch (e.failure) {
        UiManifestFailure.signInAgain => FilesLinkRefusal.signInAgain,
        UiManifestFailure.forbidden => FilesLinkRefusal.denied,
        UiManifestFailure.unavailable ||
        UiManifestFailure.superseded => FilesLinkRefusal.unavailable,
      });
    } on Object {
      return message(FilesLinkRefusal.unavailable);
    }
    if (!same()) return message(FilesLinkRefusal.unavailable);

    final UiManifest manifest;
    final String? name;
    try {
      manifest = UiManifest.fromJson(json);
      final about = json['household']! as Map<String, Object?>;
      if (about['id'] != household) {
        return message(FilesLinkRefusal.unavailable);
      }
      name = about['name'] as String?;
    } on Object {
      return message(FilesLinkRefusal.unavailable);
    }
    final unfit = checkFilesLink(link, manifest);
    if (unfit != null) return message(unfit, name);

    final List<ObjectRef> found;
    try {
      found = await sessionObjectResolver(
        session,
        httpClient: httpClient,
        isCurrent: isCurrent,
        onAuthenticationFailure: onAuthenticationFailure,
      )([link.id]);
    } on StubeProblem catch (problem) {
      return message(switch (problem.status) {
        401 => FilesLinkRefusal.signInAgain,
        403 => FilesLinkRefusal.denied,
        _ => FilesLinkRefusal.unavailable,
      }, name);
    } on Object {
      return message(FilesLinkRefusal.unavailable, name);
    }
    if (!same()) return message(FilesLinkRefusal.unavailable, name);
    if (!answersLink(link, found)) {
      return message(FilesLinkRefusal.notFound, name);
    }

    if (!await showRoute(link.modulePath)) {
      return message(FilesLinkRefusal.filesOff, name);
    }
    return null;
  }
}
