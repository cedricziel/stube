import 'contract.dart';
import 'contract_range.dart';
import 'module_routes.dart';
import 'ui_manifest.dart';

/// How the app runs one enabled module (mobile-apps design D9).
sealed class ModuleHost {
  const ModuleHost(this.module);

  /// The manifest entry the choice is for.
  final UiModule module;
}

/// A compiled-in Flutter module whose contract range admits the server's.
final class NativeHost extends ModuleHost {
  /// Hosts [module] natively through [native].
  const NativeHost(super.module, this.native);

  /// The compiled-in module.
  final NativeModule native;
}

/// The module's web bundle in a webview.
final class WebHost extends ModuleHost {
  /// Hosts [module] through [bundle].
  const WebHost(super.module, this.bundle);

  /// The bundle to load.
  final WebBundleInfo bundle;
}

/// No UI the app can run: the module is listed as "Open in browser".
final class BrowserHost extends ModuleHost {
  /// Offers [module] in the platform browser.
  const BrowserHost(super.module);
}

/// The session may not use the module, whatever UI it has.
final class ForbiddenHost extends ModuleHost {
  /// Marks [module] as not allowed for this session.
  const ForbiddenHost(super.module);
}

/// Chooses native, web or browser for each enabled module.
class ModuleHostRegistry {
  /// A registry over the compiled-in [nativeModules], at most one per id.
  ModuleHostRegistry(Iterable<NativeModule> nativeModules)
    : _native = _byId(nativeModules);

  final Map<String, NativeModule> _native;

  static Map<String, NativeModule> _byId(Iterable<NativeModule> modules) {
    final byId = <String, NativeModule>{};
    for (final module in modules) {
      if (byId.containsKey(module.id)) {
        throw ArgumentError.value(
          module.id,
          'nativeModules',
          'two native modules share this id',
        );
      }
      byId[module.id] = module;
    }
    return byId;
  }

  /// The host of every module of [manifest], in manifest order.
  ///
  /// A module the session may not read is [ForbiddenHost]. Else a compiled-in
  /// module whose `contract` admits the server's web contract is
  /// [NativeHost]; else a bridge-compatible web bundle is [WebHost]; else [BrowserHost].
  List<ModuleHost> select(UiManifest manifest) => [
    for (final module in manifest.modules) _hostFor(module, manifest.contract),
  ];

  /// Whether the module can take completed uploads at its module-relative
  /// [path] in this app, so a share is only uploaded when someone will claim it.
  ///
  /// True only for an authorized, web-hosted module whose bundle declares a
  /// contract range that starts at [uploadsContractVersion] (a bundle that
  /// reads `Intent.uploads` says so) and whose manifest lists `/<module><path>`
  /// as a share target. A compiled-in native module takes no claims.
  bool acceptsUploads(UiManifest manifest, String moduleId, String path) {
    final String route;
    try {
      route = appRoute(moduleId, path);
    } on ArgumentError {
      return false;
    }
    final qualified = route.substring('/app'.length);
    for (final module in manifest.modules) {
      if (module.id != moduleId) continue;
      final host = _hostFor(module, manifest.contract);
      return host is WebHost &&
          contractStartsAt(host.bundle.contract, uploadsContractVersion) &&
          module.surface.shareTargets.any((t) => t.route == qualified);
    }
    return false;
  }

  ModuleHost _hostFor(UiModule module, String serverContract) {
    if (!module.authorized) return ForbiddenHost(module);
    final native = _native[module.id];
    if (native != null && satisfiesContract(native.contract, serverContract)) {
      return NativeHost(module, native);
    }
    final bundle = module.bundle;
    if (bundle == null ||
        !satisfiesContract(bundle.contract, webContractVersion)) {
      return BrowserHost(module);
    }
    return WebHost(module, bundle);
  }
}
