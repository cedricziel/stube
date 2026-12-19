import 'package:flutter/foundation.dart';
import 'package:flutter/services.dart';

/// Links that reach the app from outside while it runs or starts (mobile-apps task 26.1d): one
/// slot between the system and the signed-in shell.
///
/// It keeps no history. The newest link replaces an older one that nobody took yet; a link equal
/// to the one waiting or being checked is the same link and is dropped; a link nobody takes
/// within [lifetime], or that was waiting when [clear] ran, opens nothing. The text of a link is
/// never logged or shown from here.
class IncomingLinks extends ChangeNotifier {
  /// Creates an empty slot; a test passes its own [now].
  IncomingLinks({
    this.lifetime = const Duration(seconds: 60),
    DateTime Function()? now,
  }) : _now = now ?? DateTime.now;

  /// How long a link may wait for a signed-in shell with its modules loaded.
  final Duration lifetime;

  final DateTime Function() _now;
  String? _waiting;
  DateTime? _arrivedAt;
  String? _checking;

  /// Offers [link]. Returns false when it is the link that already waits or is being checked.
  bool offer(String link) {
    if (link == _waiting || link == _checking) return false;
    _waiting = link;
    _arrivedAt = _now();
    notifyListeners();
    return true;
  }

  /// Takes the waiting link, or null when none waits or it waited longer than [lifetime]. The
  /// link counts as being checked until [done], so an equal link offered meanwhile is a
  /// duplicate.
  String? take() {
    final link = _waiting;
    final arrived = _arrivedAt;
    _waiting = null;
    _arrivedAt = null;
    if (link == null || arrived == null) return null;
    if (_now().difference(arrived) > lifetime) return null;
    _checking = link;
    return link;
  }

  /// The check of [link] ended, whatever came of it.
  void done(String link) {
    if (_checking == link) _checking = null;
  }

  /// Drops what waits and forgets what is being checked: the account or household the link was
  /// meant for is going away.
  void clear() {
    _waiting = null;
    _arrivedAt = null;
    _checking = null;
  }
}

/// Where outside links come from on this platform.
abstract interface class LinkSource {
  /// Calls [onLink] with each link, first with any that arrived before this call.
  Future<void> listen(void Function(String link) onLink);
}

/// The iOS Runner's `dev.stube.general/private_link` channel: the system's private-use link,
/// kept by the Runner until Dart listens. A platform without the Runner's side has no links.
final class PrivateLinkChannel implements LinkSource {
  /// Creates the source; a test passes a channel it answers itself.
  const PrivateLinkChannel({
    this.channel = const MethodChannel('dev.stube.general/private_link'),
  });

  /// The platform channel.
  final MethodChannel channel;

  @override
  Future<void> listen(void Function(String link) onLink) async {
    channel.setMethodCallHandler((call) async {
      final link = call.arguments;
      if (call.method == 'link' && link is String) onLink(link);
      return null;
    });
    try {
      final waiting = await channel.invokeMethod<String>('ready');
      if (waiting != null) onLink(waiting);
    } on MissingPluginException {
      // This platform has no private-use link.
    } on PlatformException {
      // The Runner refused; there is nothing to hand over.
    }
  }
}
