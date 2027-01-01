import AVFoundation
import Flutter
import Speech
import UIKit

final class MobileInput: NSObject, FlutterSceneLifeCycleDelegate {
  private let io = DispatchQueue(label: "rpi_work.mobile_input")
  private var channel: FlutterMethodChannel?
  private var voice: Dictation?
  private var documents: [[URL]] = []
  private static let maxPending = 4
  private static let maxExport = 128 * 1024

  func register(with registrar: FlutterPluginRegistrar) {
    voice?.cancel()
    channel?.setMethodCallHandler(nil)
    registrar.addSceneDelegate(self)
    let bridge = FlutterMethodChannel(name: "rpi_work/mobile_input", binaryMessenger: registrar.messenger())
    channel = bridge
    bridge.setMethodCallHandler { [weak self] call, reply in
      guard let self else { reply(Self.error("unavailable")); return }
      switch call.method {
      case "takeShare": self.take(reply)
      case "shareText": self.export(call.arguments as? String, from: registrar.viewController, reply)
      case "dictate":
        guard self.voice == nil else { reply(Self.error("busy")); return }
        let voice = Dictation { [weak self] value in
          self?.voice = nil
          reply(value)
        }
        self.voice = voice
        voice.start()
      case "stopDictation": self.voice?.stop(); reply(nil)
      case "cancelDictation": self.voice?.cancel(); reply(nil)
      default: reply(FlutterMethodNotImplemented)
      }
    }
  }

  static func error(_ code: String) -> FlutterError {
    FlutterError(code: code, message: nil, details: nil)
  }

  func sceneDidEnterBackground(_ scene: UIScene) { voice?.cancel() }
  func sceneDidDisconnect(_ scene: UIScene) { voice?.cancel() }

  func sceneDidBecomeActive(_ scene: UIScene) {
    // The share extension cannot open its containing app. Pick up its handoff
    // on return, including when Runner was already running in the background.
    if let url = SharedInbox.location, FileManager.default.fileExists(atPath: url.path) {
      channel?.invokeMethod("incoming", arguments: nil)
    }
  }

  func scene(_ scene: UIScene, willConnectTo session: UISceneSession,
             options connectionOptions: UIScene.ConnectionOptions?) -> Bool {
    receive(connectionOptions?.urlContexts ?? [])
  }

  func scene(_ scene: UIScene, openURLContexts contexts: Set<UIOpenURLContext>) -> Bool {
    receive(contexts)
  }

  private func receive(_ contexts: Set<UIOpenURLContext>) -> Bool {
    guard contexts.contains(where: { $0.url.isFileURL }) else { return false }
    guard documents.count < Self.maxPending else { return true }
    // iOS Open In copies go exclusively to Documents/Inbox. No security scoped
    // URLs or external requests to read another part of Runner's sandbox.
    let urls = contexts.count <= SharedInbox.maxItems ? contexts.map(\.url) : []
    documents.append(urls)
    channel?.invokeMethod("incoming", arguments: nil)
    return true
  }

  private static func readDocuments(_ urls: [URL]) throws -> SharedInbox {
    let manager = FileManager.default
    let root = try manager.url(for: .documentDirectory, in: .userDomainMask, appropriateFor: nil, create: false)
      .appendingPathComponent("Inbox", isDirectory: true)
    var item = SharedInbox()
    for url in urls {
      guard url.isFileURL, !url.path.utf8.contains(0),
            url.deletingLastPathComponent().resolvingSymlinksInPath().path == root.resolvingSymlinksInPath().path,
            url.resolvingSymlinksInPath().deletingLastPathComponent().path == root.resolvingSymlinksInPath().path
      else { throw SharedInbox.Failure.invalid }
      let data = try SharedInbox.read(url, limit: item.remaining)
      item.files.append(.init(name: url.lastPathComponent, bytes: data))
    }
    try item.validate()
    for url in urls { try manager.removeItem(at: url) }
    return item
  }

  private func take(_ reply: @escaping FlutterResult) {
    let urls = documents.isEmpty ? nil : documents.removeFirst()
    let location = SharedInbox.location
    let bridge = channel
    io.async {
      let result: Any?
      do {
        let item: SharedInbox?
        if let urls { item = try Self.readDocuments(urls) }
        else if let location { item = try SharedInbox.take(from: location) }
        else { item = nil }
        result = item.map { batch -> [String: Any] in
          let files: [[String: Any]] = batch.files.map {
            ["name": $0.name, "bytes": FlutterStandardTypedData(bytes: $0.bytes)]
          }
          return ["text": batch.text, "files": files]
        }
      } catch { result = Self.error("invalid_share") }
      DispatchQueue.main.async { [weak self] in
        guard let self, self.channel === bridge else { reply(Self.error("unavailable")); return }
        reply(result)
        if urls != nil && (!self.documents.isEmpty || location != nil) {
          bridge?.invokeMethod("incoming", arguments: nil)
        }
      }
    }
  }

  private func export(_ text: String?, from presenter: UIViewController?, _ reply: @escaping FlutterResult) {
    guard let text, !text.isEmpty, text.utf8.count <= Self.maxExport, !text.utf8.contains(0)
    else { reply(Self.error("invalid_text")); return }
    guard let presenter, presenter.presentedViewController == nil,
          let view = presenter.viewIfLoaded, view.window != nil
    else { reply(Self.error("unavailable")); return }
    let sheet = UIActivityViewController(activityItems: [text], applicationActivities: nil)
    sheet.popoverPresentationController?.sourceView = view
    sheet.popoverPresentationController?.sourceRect = CGRect(x: view.bounds.midX, y: view.bounds.midY, width: 1, height: 1)
    presenter.present(sheet, animated: true) { reply(nil) }
  }
}

// One object per request. Late permissions, timers and speech callbacks cannot
// resolve or begin recording for a later call.
private final class Dictation {
  private static let recordingSeconds: TimeInterval = 50
  private static let finalSeconds: TimeInterval = 6
  private let audio = AVAudioSession.sharedInstance()
  private let engine = AVAudioEngine()
  private let recognizer = SFSpeechRecognizer()
  private let request = SFSpeechAudioBufferRecognitionRequest()
  private var task: SFSpeechRecognitionTask?
  private var reply: FlutterResult?
  private var previousAudio: (AVAudioSession.Category, AVAudioSession.Mode, AVAudioSession.CategoryOptions)?
  private var activated = false
  private var tapped = false
  private var stopping = false

  init(reply: @escaping FlutterResult) { self.reply = reply }

  func start() {
    guard recognizer?.isAvailable == true else { finish(MobileInput.error("unavailable")); return }
    SFSpeechRecognizer.requestAuthorization { [weak self] status in
      DispatchQueue.main.async {
        guard let self, self.reply != nil else { return }
        guard status == .authorized else { self.finish(MobileInput.error("denied")); return }
        self.audio.requestRecordPermission { [weak self] granted in
          DispatchQueue.main.async {
            guard let self, self.reply != nil else { return }
            guard granted else { self.finish(MobileInput.error("denied")); return }
            self.record()
          }
        }
      }
    }
  }

  private var authorized: Bool {
    audio.recordPermission == .granted && SFSpeechRecognizer.authorizationStatus() == .authorized
  }

  private func record() {
    guard authorized else { finish(MobileInput.error("denied")); return }
    guard UIApplication.shared.applicationState != .background, let recognizer, recognizer.isAvailable
    else { finish(MobileInput.error("unavailable")); return }
    do {
      previousAudio = (audio.category, audio.mode, audio.categoryOptions)
      try audio.setCategory(.record, mode: .measurement)
      try audio.setActive(true)
      activated = true
      guard audio.isInputAvailable else { finish(MobileInput.error("unavailable")); return }
      let input = engine.inputNode
      let format = input.outputFormat(forBus: 0)
      guard format.channelCount > 0, format.sampleRate > 0
      else { finish(MobileInput.error("unavailable")); return }
      request.shouldReportPartialResults = false
      request.requiresOnDeviceRecognition = recognizer.supportsOnDeviceRecognition
      task = recognizer.recognitionTask(with: request) { [weak self] value, error in
        DispatchQueue.main.async {
          guard let self, self.reply != nil else { return }
          if !self.authorized { self.finish(MobileInput.error("denied")) }
          else if let value, value.isFinal { self.finish(value.bestTranscription.formattedString) }
          else if error != nil { self.finish(MobileInput.error("unavailable")) }
        }
      }
      input.installTap(onBus: 0, bufferSize: 1024, format: format) { [request] buffer, _ in
        request.append(buffer)
      }
      tapped = true
      engine.prepare()
      try engine.start()
      DispatchQueue.main.asyncAfter(deadline: .now() + Self.recordingSeconds) { [weak self] in self?.stop() }
    } catch { finish(MobileInput.error("unavailable")) }
  }

  func stop() {
    guard !stopping else { return }
    guard task != nil else { cancel(); return }
    stopping = true
    stopAudio()
    request.endAudio()
    DispatchQueue.main.asyncAfter(deadline: .now() + Self.finalSeconds) { [weak self] in
      self?.finish(MobileInput.error("unavailable"))
    }
  }

  func cancel() { finish(nil) }

  private func stopAudio() {
    if tapped {
      engine.stop()
      engine.inputNode.removeTap(onBus: 0)
      tapped = false
    }
    if activated {
      try? audio.setActive(false, options: .notifyOthersOnDeactivation)
      activated = false
    }
    if let (category, mode, options) = previousAudio {
      previousAudio = nil
      try? audio.setCategory(category, mode: mode, options: options)
    }
  }

  private func finish(_ value: Any?) {
    guard let reply else { return }
    self.reply = nil
    stopAudio()
    task?.cancel()
    task = nil
    reply(value)
  }
}
