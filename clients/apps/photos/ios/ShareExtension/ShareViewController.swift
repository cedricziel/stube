import UIKit

/// The Share extension's entry point.
///
/// For now it takes nothing from the host app and ends the request at once; the sheet, the
/// snapshot check and the copy into the App Group folder follow (photos-share-import 5.3).
final class ShareViewController: UIViewController {
  override func viewDidLoad() {
    super.viewDidLoad()
    extensionContext?.completeRequest(returningItems: nil)
  }
}
