import UIKit
import UniformTypeIdentifiers

// Accept provider-owned representations in order. File URLs embedded in text
// or URL objects are never opened. No networking or automatic app launch.
final class ShareViewController: UIViewController {
  private var started = false
  private var finished = false
  private var pending: Progress?
  private var providers: [NSItemProvider] = []
  private var batch = SharedInbox()
  private static let timeout: TimeInterval = 25

  override func viewDidAppear(_ animated: Bool) {
    super.viewDidAppear(animated)
    guard !started else { return }
    started = true
    let spinner = UIActivityIndicatorView(style: .large)
    spinner.center = CGPoint(x: view.bounds.midX, y: view.bounds.midY)
    spinner.autoresizingMask = [.flexibleWidth, .flexibleHeight]
    view.addSubview(spinner)
    spinner.startAnimating()
    guard SharedInbox.location != nil, let items = extensionContext?.inputItems as? [NSExtensionItem],
          items.count <= SharedInbox.maxItems else { fail(); return }
    for item in items {
      let attachments = item.attachments ?? []
      guard attachments.count <= SharedInbox.maxItems - providers.count else { fail(); return }
      providers += attachments
      if attachments.isEmpty, let text = item.attributedContentText?.string { append(text) }
    }
    DispatchQueue.main.asyncAfter(deadline: .now() + Self.timeout) { [weak self] in self?.fail() }
    next()
  }

  private func append(_ text: String) {
    guard batch.text.utf8.count + text.utf8.count <= SharedInbox.maxText else { fail(); return }
    if !batch.text.isEmpty { batch.text.append("\n") }
    batch.text.append(text)
  }

  private func next() {
    guard !finished else { return }
    guard !providers.isEmpty else {
      guard let url = SharedInbox.location else { fail(); return }
      do {
        try batch.publish(to: url)
        finished = true
        extensionContext?.completeRequest(returningItems: nil)
      } catch { fail() }
      return
    }
    let provider = providers.removeFirst()
    if provider.hasItemConformingToTypeIdentifier(UTType.url.identifier),
       !provider.hasItemConformingToTypeIdentifier(UTType.fileURL.identifier) {
      pending = provider.loadObject(ofClass: NSURL.self) { [weak self] object, _ in
        DispatchQueue.main.async {
          guard let self, !self.finished else { return }
          guard let url = object as? URL, let scheme = url.scheme?.lowercased(),
                ["http", "https"].contains(scheme), url.host?.isEmpty == false
          else { self.fail(); return }
          self.append(url.absoluteString)
          self.next()
        }
      }
      return
    }
    let name = provider.suggestedName ?? ""
    let supported: [UTType] = [.png, .jpeg, .plainText, .json, .text]
    let type = supported.first { provider.hasItemConformingToTypeIdentifier($0.identifier) }
    let logFile = ["log", "txt", "json"].contains((name as NSString).pathExtension.lowercased())
    guard let type = type ?? (logFile ? UTType.data : nil), name.utf8.count <= SharedInbox.maxName
    else { fail(); return }
    let inline = type.conforms(to: .text) && !logFile && !provider.hasItemConformingToTypeIdentifier(UTType.fileURL.identifier)
    let limit = inline ? SharedInbox.maxText : batch.remaining
    pending = provider.loadFileRepresentation(forTypeIdentifier: type.identifier) { [weak self] url, _ in
      // The temporary copy exists only during this completion callback.
      let bytes = url.flatMap { representation -> Data? in
        let temp = FileManager.default.temporaryDirectory.resolvingSymlinksInPath().path
        guard representation.isFileURL, !representation.path.utf8.contains(0),
              representation.resolvingSymlinksInPath().path.hasPrefix(temp + "/") else { return nil }
        return try? SharedInbox.read(representation, limit: limit)
      }
      DispatchQueue.main.async {
        guard let self, !self.finished else { return }
        guard let bytes else { self.fail(); return }
        if inline {
          guard let text = String(data: bytes, encoding: .utf8) else { self.fail(); return }
          self.append(text)
        } else {
          self.batch.files.append(.init(name: name, bytes: bytes))
        }
        self.next()
      }
    }
  }

  private func fail() {
    guard !finished else { return }
    finished = true
    pending?.cancel()
    extensionContext?.cancelRequest(withError: SharedInbox.Failure.invalid)
  }
}
