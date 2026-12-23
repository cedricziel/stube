import Combine
import SwiftUI
import UIKit

/// The Share extension's entry point: hosts the sheet and ends the request when the model says so.
final class ShareViewController: UIViewController, UIAdaptivePresentationControllerDelegate {
  private var model: ShareSheetModel?
  private var locks: AnyCancellable?

  override func viewDidLoad() {
    super.viewDidLoad()
    let providers = (extensionContext?.inputItems as? [NSExtensionItem] ?? [])
      .flatMap { $0.attachments ?? [] }
      .map { SystemProvider(provider: $0) as SharedProvider }
    let group = ShareIntake.systemGroup()
    let model = ShareSheetModel(
      intake: ShareIntake(group: group), stager: group.map { ShareStager(group: $0) },
      providers: providers,
      finish: { [weak self] completed in self?.end(completed: completed) },
      voiceOverRunning: { UIAccessibility.isVoiceOverRunning },
      announce: { UIAccessibility.post(notification: .announcement, argument: $0) })
    self.model = model
    locks = model.$adding.sink { [weak self] adding in self?.isModalInPresentation = adding }

    let host = UIHostingController(rootView: ShareSheetView(model: model))
    addChild(host)
    host.view.translatesAutoresizingMaskIntoConstraints = false
    view.addSubview(host.view)
    NSLayoutConstraint.activate([
      host.view.leadingAnchor.constraint(equalTo: view.leadingAnchor),
      host.view.trailingAnchor.constraint(equalTo: view.trailingAnchor),
      host.view.topAnchor.constraint(equalTo: view.topAnchor),
      host.view.bottomAnchor.constraint(equalTo: view.bottomAnchor),
    ])
    host.didMove(toParent: self)
  }

  override func viewDidAppear(_ animated: Bool) {
    super.viewDidAppear(animated)
    presentationController?.delegate = self
  }

  /// A swipe down before Add is Cancel: the copies are deleted.
  func presentationControllerDidDismiss(_ presentationController: UIPresentationController) {
    Task { @MainActor in self.model?.cancel() }
  }

  /// Whatever takes the sheet away, nothing the person did not confirm stays behind.
  override func viewDidDisappear(_ animated: Bool) {
    super.viewDidDisappear(animated)
    Task { @MainActor in self.model?.cancel() }
  }

  private func end(completed: Bool) {
    if completed {
      extensionContext?.completeRequest(returningItems: nil)
    } else {
      extensionContext?.cancelRequest(
        withError: NSError(domain: NSCocoaErrorDomain, code: NSUserCancelledError))
    }
  }
}
