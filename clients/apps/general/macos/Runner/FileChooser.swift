import Cocoa
import FlutterMacOS
import ObjectiveC
import WebKit
import webview_flutter_wkwebview

/// Opens the file window of macOS for a file field in a module's page. A web view opens none by
/// itself, and the delegate of the web view plugin has no answer for it. Everything else that
/// delegate answers still goes to it.
final class FileChooser: NSObject, WKUIDelegate {
  /// Asks whether the page is the verified one of the active account now.
  typealias Ask = (@escaping (Bool) -> Void) -> Void
  /// Shows the window for one or several files, or for folders. `nil` is Cancel.
  typealias Show = (
    _ window: NSWindow?, _ several: Bool, _ folders: Bool, _ done: @escaping ([URL]?) -> Void
  ) -> Void

  private static var key = 0
  /// One window at a time, whichever page asks.
  private static var open = false

  private let plugin: NSObject & WKUIDelegate
  private let ask: Ask
  private let show: Show

  init(plugin: NSObject & WKUIDelegate, ask: @escaping Ask, show: @escaping Show = FileChooser.sheet) {
    self.plugin = plugin
    self.ask = ask
    self.show = show
  }

  /// Takes the place of the plugin's delegate. A web view keeps its delegate only weakly.
  func attach(to view: WKWebView) {
    objc_setAssociatedObject(view, &Self.key, self, .OBJC_ASSOCIATION_RETAIN_NONATOMIC)
    view.uiDelegate = self
  }

  override func responds(to selector: Selector!) -> Bool {
    super.responds(to: selector) || plugin.responds(to: selector)
  }

  override func forwardingTarget(for selector: Selector!) -> Any? {
    plugin.responds(to: selector) ? plugin : super.forwardingTarget(for: selector)
  }

  func webView(
    _ webView: WKWebView, runOpenPanelWith parameters: WKOpenPanelParameters,
    initiatedByFrame frame: WKFrameInfo, completionHandler: @escaping ([URL]?) -> Void
  ) {
    guard !Self.open else { return completionHandler(nil) }
    Self.open = true
    // WebKit wants exactly one answer.
    let answer = { (urls: [URL]?) in
      Self.open = false
      completionHandler(urls)
    }
    let several = parameters.allowsMultipleSelection
    let folders = parameters.allowsDirectories
    ask { [ask, show, weak webView] current in
      guard current, let webView else { return answer(nil) }
      show(webView.window, several, folders) { urls in
        guard let urls, !urls.isEmpty else { return answer(nil) }
        // The person may have changed the account or the page while the window was open.
        ask { current in answer(current ? urls : nil) }
      }
    }
  }

  private static func sheet(
    _ window: NSWindow?, _ several: Bool, _ folders: Bool, _ done: @escaping ([URL]?) -> Void
  ) {
    guard let window else { return done(nil) }
    let panel = NSOpenPanel()
    panel.canChooseFiles = !folders
    panel.canChooseDirectories = folders
    panel.allowsMultipleSelection = several
    panel.beginSheetModal(for: window) { done($0 == .OK ? panel.urls : nil) }
  }
}

extension FileChooser {
  /// Hub names the web view of a page, and answers for it whether that page may choose files.
  static func register(_ messenger: FlutterBinaryMessenger, views: FlutterPluginRegistry) {
    let channel = FlutterMethodChannel(
      name: "dev.stube.general/file_chooser", binaryMessenger: messenger)
    channel.setMethodCallHandler { [weak views] call, result in
      guard call.method == "attach", let id = call.arguments as? NSNumber, let views,
        let view = FWFWebViewFlutterWKWebViewExternalAPI.webView(
          forIdentifier: id.int64Value, withPluginRegistry: views),
        let plugin = view.uiDelegate as? NSObject & WKUIDelegate, !(plugin is FileChooser)
      else { return result(false) }
      FileChooser(plugin: plugin) { answer in
        channel.invokeMethod("mayChoose", arguments: id) { answer($0 as? Bool ?? false) }
      }.attach(to: view)
      result(true)
    }
  }
}
