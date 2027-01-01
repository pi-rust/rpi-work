import Flutter
import UIKit
import UserNotifications

/// TaskNotifications and the cold-start scene share a single main-thread inbox.
final class RemotePush: NSObject, FlutterPlugin, FlutterSceneLifeCycleDelegate {
  static let shared = RemotePush()
  private let enabled = Bundle.main.object(forInfoDictionaryKey: "WorkRemotePush") as? Bool == true
  private var channel: FlutterMethodChannel?
  private var tap: String?
  private var lastEvent: String?
  private static let tokenTimeout: TimeInterval = 30
  private var reply: FlutterResult?
  private var waitingForToken = false
  private var timeout: DispatchWorkItem?

  static func register(with registrar: FlutterPluginRegistrar) {
    let channel = FlutterMethodChannel(name: "rpi_work/remote_push", binaryMessenger: registrar.messenger())
    shared.channel = channel
    registrar.addMethodCallDelegate(shared, channel: channel)
    registrar.addApplicationDelegate(shared)
    registrar.addSceneDelegate(shared)
  }

  func scene(_ scene: UIScene, willConnectTo session: UISceneSession,
             options connectionOptions: UIScene.ConnectionOptions?) -> Bool {
    guard let response = connectionOptions?.notificationResponse else { return false }
    return receive(response)
  }

  @discardableResult
  func receive(_ response: UNNotificationResponse) -> Bool {
    let request = response.notification.request
    // Only a default APNs tap, never a local alert, dismissal or custom action.
    // Relay v1 eventId is a random 32-byte value encoded as lowercase hex.
    guard enabled, response.actionIdentifier == UNNotificationDefaultActionIdentifier,
      request.trigger is UNPushNotificationTrigger,
      let id = request.content.userInfo["eventId"] as? String,
      id.utf8.count == 64, id.utf8.allSatisfy({ (48...57).contains($0) || (97...102).contains($0) })
    else { return false }
    // A single cold-start response can also arrive through the center delegate.
    guard id != lastEvent else { return true }
    lastEvent = id
    tap = id
    channel?.invokeMethod("incoming", arguments: nil)
    return true
  }

  func handle(_ call: FlutterMethodCall, result: @escaping FlutterResult) {
    switch call.method {
    case "takeTap":
      let id = tap
      tap = nil
      result(id)
    case "provider": result(enabled ? "apns" : nil)
    case "token":
      guard enabled, reply == nil else { result(Self.unavailable()); return }
      reply = result
      let center = UNUserNotificationCenter.current()
      center.requestAuthorization(options: [.alert, .sound]) { [weak self] granted, _ in
        center.getNotificationSettings { settings in
          let allowed = granted && settings.authorizationStatus == .authorized &&
            (settings.notificationCenterSetting == .enabled || settings.alertSetting == .enabled)
          DispatchQueue.main.async {
            guard let self = self, self.reply != nil else { return }
            guard allowed else { self.finish(nil); return }
            self.waitingForToken = true
            // APNs can defer both registration callbacks while offline.
            let timeout = DispatchWorkItem { [weak self] in self?.finish(Self.unavailable()) }
            self.timeout = timeout
            DispatchQueue.main.asyncAfter(deadline: .now() + Self.tokenTimeout, execute: timeout)
            UIApplication.shared.registerForRemoteNotifications()
          }
        }
      }
    default: result(FlutterMethodNotImplemented)
    }
  }

  func application(_ application: UIApplication, didRegisterForRemoteNotificationsWithDeviceToken token: Data) {
    guard waitingForToken else { return }
    finish(token.map { String(format: "%02x", $0) }.joined())
  }

  func application(_ application: UIApplication, didFailToRegisterForRemoteNotificationsWithError error: Error) {
    guard waitingForToken else { return }
    finish(Self.unavailable())
  }

  private static func unavailable() -> FlutterError {
    FlutterError(code: "push_unavailable", message: nil, details: nil)
  }

  private func finish(_ value: Any?) {
    timeout?.cancel()
    timeout = nil
    waitingForToken = false
    let result = reply
    reply = nil
    result?(value)
  }
}
