import 'package:stube_module/stube_module.dart';

import 'shared_uploads_host.dart';

/// Shows [handoff] in the module's hosted page and says whether the page will be given the
/// claims. Never called for a module [HostedUploadsHost] was not made for.
typedef DeliverUploads = Future<bool> Function(UploadsHandoff handoff);

/// The shell's [SharedUploadsHost]: hands a finished share to a web-hosted module as upload
/// claims (web contract 1.3.0, mobile-apps amendment A19).
///
/// It decides nothing about the page itself. [accepts] asks [ModuleHostRegistry.acceptsUploads],
/// so a share is only uploaded for a module whose bundle reads claims and lists the route as a
/// share target; [receive] refuses what [deliver] must not see (another household, claims that
/// are about to lapse, no claims) and gives the claims their five fields: no upload id, no path.
final class HostedUploadsHost implements SharedUploadsHost {
  /// A host for the account [accountId] that delivers through [deliver].
  HostedUploadsHost({
    required this.accountId,
    required this.registry,
    required this.hostedModules,
    required this.isCurrent,
    required this.deliver,
    this._now = DateTime.now,
  });

  /// The signed-in account's global id.
  final String accountId;

  /// Decides, from the manifest, whether a module can take claims.
  final ModuleHostRegistry registry;

  /// The modules this app runs as web content right now.
  final Set<String> hostedModules;

  /// Whether the account is still signed in to [householdId] and no change is under way.
  final bool Function(String householdId) isCurrent;

  /// Shows the module's route and gives its page the claims.
  final DeliverUploads deliver;

  final DateTime Function() _now;

  @override
  bool accepts(Map<String, Object?> manifest, String moduleId, String path) {
    if (!hostedModules.contains(moduleId)) return false;
    final UiManifest parsed;
    try {
      parsed = UiManifest.fromJson(manifest);
    } on Object {
      return false;
    }
    return registry.acceptsUploads(parsed, moduleId, path);
  }

  @override
  Future<bool> receive(SharedUploadsHandoff handoff) async {
    if (!hostedModules.contains(handoff.moduleId) ||
        handoff.uploads.isEmpty ||
        !isCurrent(handoff.householdId)) {
      return false;
    }
    final usableUntil = _now().add(uploadClaimMargin);
    if (handoff.uploads.any((u) => !u.claimExpiresAt.isAfter(usableUntil))) {
      return false;
    }
    return deliver(
      UploadsHandoff(
        accountId: accountId,
        householdId: handoff.householdId,
        moduleId: handoff.moduleId,
        path: handoff.path,
        claims: [
          for (final upload in handoff.uploads)
            UploadClaim(
              name: upload.name,
              type: upload.type,
              blake3: upload.blake3,
              size: upload.size,
              claimExpiresAt: upload.claimExpiresAt,
            ),
        ],
      ),
    );
  }
}
