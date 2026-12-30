// From macos, run bash Tests/file-chooser.sh
import Cocoa
import WebKit

/// Stands for the delegate of the web view plugin.
final class PluginDelegate: NSObject, WKUIDelegate {
  var heard: [String] = []

  func webView(
    _ webView: WKWebView, createWebViewWith configuration: WKWebViewConfiguration,
    for navigationAction: WKNavigationAction, windowFeatures: WKWindowFeatures
  ) -> WKWebView? {
    heard.append("window")
    return nil
  }

  func webView(
    _ webView: WKWebView, runJavaScriptAlertPanelWithMessage message: String,
    initiatedByFrame frame: WKFrameInfo, completionHandler: @escaping () -> Void
  ) {
    heard.append("alert \(message)")
    completionHandler()
  }

  func webView(
    _ webView: WKWebView, runJavaScriptConfirmPanelWithMessage message: String,
    initiatedByFrame frame: WKFrameInfo, completionHandler: @escaping (Bool) -> Void
  ) {
    heard.append("confirm \(message)")
    completionHandler(true)
  }

  func webView(
    _ webView: WKWebView, runJavaScriptTextInputPanelWithPrompt prompt: String,
    defaultText: String?, initiatedByFrame frame: WKFrameInfo,
    completionHandler: @escaping (String?) -> Void
  ) {
    heard.append("prompt \(prompt)")
    completionHandler("typed")
  }

  func webView(
    _ webView: WKWebView, requestMediaCapturePermissionFor origin: WKSecurityOrigin,
    initiatedByFrame frame: WKFrameInfo, type: WKMediaCaptureType,
    decisionHandler: @escaping (WKPermissionDecision) -> Void
  ) {
    heard.append("media")
    decisionHandler(.deny)
  }
}

@main
struct FileChooserTest {
  static func wait(_ what: String, _ done: () -> Bool) {
    let end = Date().addingTimeInterval(10)
    while !done() {
      precondition(Date() < end, "Nothing came: \(what)")
      RunLoop.main.run(until: Date().addingTimeInterval(0.01))
    }
  }

  /// A page with a field for one file, one for several and one for a folder.
  final class Page {
    let view = WKWebView(frame: NSRect(x: 0, y: 0, width: 400, height: 300))
    let plugin = PluginDelegate()
    var current = true
    var asked = 0
    var shown: [(several: Bool, folders: Bool)] = []
    var close: (([URL]?) -> Void)?

    init() {
      FileChooser(
        plugin: plugin,
        ask: { [unowned self] answer in
          asked += 1
          answer(current)
        },
        show: { [unowned self] _, several, folders, done in
          shown.append((several, folders))
          close = done
        }
      ).attach(to: view)
      view.configuration.preferences.javaScriptCanOpenWindowsAutomatically = true
      view.loadHTMLString(
        """
        <input id=one type=file><input id=many type=file multiple>
        <input id=folder type=file webkitdirectory>
        <script>
          log = [];
          for (const field of document.querySelectorAll("input")) {
            field.oncancel = () => log.push("cancel");
            field.onchange = async () => {
              const got = [];
              for (const file of field.files) {
                const name = file.webkitRelativePath || file.name;
                got.push(name + "=" + await file.text().catch(() => "unreadable"));
              }
              log.push(got.sort().join(" "));
              field.value = "";
            };
          }
        </script>
        """, baseURL: URL(string: "https://stube.example"))
      wait("the page") { self.run("typeof log") as? String == "object" }
    }

    @discardableResult
    func run(_ script: String) -> Any? {
      var answer: Any??
      view.evaluateJavaScript(script) { value, _ in answer = .some(value) }
      wait(script) { answer != nil }
      return answer ?? nil
    }

    var log: [String] { run("log") as? [String] ?? [] }
    /// A script of the app counts as a click of the person.
    func click(_ field: String) { run("document.getElementById('\(field)').click()") }
    func opens(_ field: String) {
      let before = shown.count
      click(field)
      wait("a window for \(field)") { self.shown.count == before + 1 }
    }
    func gets(_ entry: String) {
      let before = log.count
      wait(entry) { self.log.count > before || self.log.last == entry }
      precondition(log.last == entry, "\(log) instead of \(entry)")
    }
  }

  static func main() throws {
    NSApplication.shared.setActivationPolicy(.prohibited)
    let manager = FileManager.default
    let root = manager.temporaryDirectory.appendingPathComponent(UUID().uuidString)
    let folder = root.appendingPathComponent("Trip")
    let sub = folder.appendingPathComponent("Days")
    try manager.createDirectory(at: sub, withIntermediateDirectories: true)
    defer { try? manager.removeItem(at: root) }
    func file(_ url: URL, _ text: String) throws -> URL {
      try text.write(to: url, atomically: true, encoding: .utf8)
      return url
    }
    let a = try file(root.appendingPathComponent("a.txt"), "A")
    let b = try file(root.appendingPathComponent("b.txt"), "B")
    _ = try file(folder.appendingPathComponent("in.txt"), "in")
    _ = try file(sub.appendingPathComponent("deep.txt"), "deep")

    let page = Page()

    // One file, several and a folder, as the page asks, and it can read them.
    page.opens("one")
    precondition(page.shown.last! == (false, false))
    page.close?([a])
    page.gets("a.txt=A")
    page.opens("many")
    precondition(page.shown.last! == (true, false))
    page.close?([a, b])
    page.gets("a.txt=A b.txt=B")
    page.opens("folder")
    precondition(page.shown.last!.folders)
    page.close?([folder])
    page.gets("Trip/Days/deep.txt=deep Trip/in.txt=in")

    // Cancel tells the page once, and a second try works.
    var before = page.log.count
    page.opens("one")
    page.close?(nil)
    wait("cancel") { page.log.count == before + 1 }
    precondition(page.log.last == "cancel")
    page.opens("one")
    page.close?([b])
    page.gets("b.txt=B")

    // One window at a time, also for another page, whose guard is its own.
    let other = Page()
    page.opens("one")
    other.click("one")
    wait("the other page") { other.log == ["cancel"] }
    precondition(other.shown.isEmpty && other.asked == 0)
    page.close?([a])
    page.gets("a.txt=A")
    other.current = false
    page.opens("one")
    page.close?([b])
    page.gets("b.txt=B")

    // No window for a page that is not verified, and no late answer after it ended.
    other.click("one")
    wait("the page that is not verified") { other.log == ["cancel", "cancel"] }
    precondition(other.shown.isEmpty && other.asked == 1)
    page.opens("one")
    page.current = false
    before = page.log.count
    page.close?([a])
    wait("the late answer") { page.log.count == before + 1 }
    precondition(page.log.last == "cancel")
    page.current = true
    page.opens("one")
    page.close?([a])
    page.gets("a.txt=A")

    // A web view that is gone while the window is open keeps nobody else from choosing.
    var gone: Page? = Page()
    gone?.opens("one")
    let late = gone?.close
    gone?.current = false
    late?([a])
    gone = nil
    page.opens("one")
    page.close?([b])
    page.gets("b.txt=B")

    // Everything else is still answered by the plugin.
    page.run("alert('a')")
    precondition(page.run("confirm('b')") as? Bool == true)
    precondition(page.run("prompt('c')") as? String == "typed")
    page.run("window.open('https://stube.example/new'); 0")
    wait("a new window") { page.plugin.heard.contains("window") }
    precondition(page.plugin.heard == ["alert a", "confirm b", "prompt c", "window"])
    let media = #selector(
      WKUIDelegate.webView(_:requestMediaCapturePermissionFor:initiatedByFrame:type:decisionHandler:))
    let chooser = page.view.uiDelegate as! FileChooser
    precondition(chooser.responds(to: media) && chooser.forwardingTarget(for: media) as? PluginDelegate === page.plugin)
    let close = #selector(WKUIDelegate.webViewDidClose(_:))
    precondition(!chooser.responds(to: close), "Claims what the plugin does not answer")

    // What a page gets of a folder with links. WebKit walks the folder, here as in Safari.
    let linked = root.appendingPathComponent("Linked")
    try manager.createDirectory(at: linked, withIntermediateDirectories: true)
    _ = try file(linked.appendingPathComponent("own.txt"), "own")
    func link(_ name: String, _ to: String) throws {
      try manager.createSymbolicLink(
        atPath: linked.appendingPathComponent(name).path, withDestinationPath: to)
    }
    try link("file-out", a.path)
    try link("folder-out", folder.path)
    try link("broken", root.appendingPathComponent("missing").path)
    try link("circle", linked.path)
    page.opens("folder")
    before = page.log.count
    page.close?([linked])
    wait("the folder with links") { page.log.count == before + 1 }
    print("A folder with links gives: \(page.log.last ?? "")")
    print("ok")
  }
}
