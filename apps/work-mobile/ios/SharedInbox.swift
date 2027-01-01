import Foundation

// Only the system-provided file representation is read. Names and shared
// text (even file:// strings) are never converted to paths.
struct SharedInbox: Codable {
  enum Failure: Error { case invalid }
  struct File: Codable {
    let name: String
    let bytes: Data
  }

  static let maxItems = 8
  static let maxText = 32 * 1024
  static let maxBytes = 16 * 1024 * 1024
  static let maxName = 1024
  private static let maxEnvelope = maxBytes + maxText + 64 * 1024
  private static let lifetime: TimeInterval = 24 * 60 * 60
  var text = ""
  var files: [File] = []

  static var location: URL? {
    guard let group = Bundle.main.object(forInfoDictionaryKey: "WorkShareGroup") as? String,
          group.hasPrefix("group."),
          let folder = FileManager.default.containerURL(forSecurityApplicationGroupIdentifier: group)
    else { return nil }
    return folder.appendingPathComponent("incoming.plist")
  }

  var remaining: Int { files.reduce(Self.maxBytes) { $0 - $1.bytes.count } }

  func validate() throws {
    guard text.utf8.count <= Self.maxText, !text.utf8.contains(0), files.count <= Self.maxItems,
          !text.isEmpty || !files.isEmpty, remaining >= 0,
          files.allSatisfy({ !$0.bytes.isEmpty && $0.name.utf8.count <= Self.maxName })
    else { throw Failure.invalid }
  }

  // Reject links, devices, directories, remote file URLs and unexpectedly large
  // representations before allocation. Also bound the read if the file grows.
  static func read(_ url: URL, limit: Int) throws -> Data {
    guard url.isFileURL, (url.host ?? "").isEmpty, limit > 0 else { throw Failure.invalid }
    let fd = open(url.path, O_RDONLY | O_NOFOLLOW | O_NONBLOCK)
    guard fd >= 0 else { throw Failure.invalid }
    let handle = FileHandle(fileDescriptor: fd, closeOnDealloc: true)
    defer { try? handle.close() }
    var info = stat()
    guard fstat(fd, &info) == 0, info.st_mode & S_IFMT == S_IFREG, info.st_nlink == 1,
          info.st_size > 0, info.st_size <= limit,
          let bytes = try handle.read(upToCount: limit + 1), bytes.count == info.st_size
    else { throw Failure.invalid }
    return bytes
  }

  // The extension and Runner publish/consume a single protected envelope. A
  // second sender cannot silently replace an unclaimed share.
  func publish(to url: URL) throws {
    try validate()
    let data = try PropertyListEncoder().encode(self)
    guard data.count <= Self.maxEnvelope else { throw Failure.invalid }
    let temp = url.deletingLastPathComponent().appendingPathComponent(UUID().uuidString)
    defer { try? FileManager.default.removeItem(at: temp) }
    #if os(macOS)
    // Standalone Foundation tests run outside the iOS data protection domain.
    try data.write(to: temp, options: .withoutOverwriting)
    try FileManager.default.setAttributes([.posixPermissions: 0o600], ofItemAtPath: temp.path)
    #else
    try data.write(to: temp, options: [.withoutOverwriting, .completeFileProtection])
    #endif
    var destination = temp
    var values = URLResourceValues()
    values.isExcludedFromBackup = true
    try destination.setResourceValues(values)
    try FileManager.default.moveItem(at: temp, to: url)
  }

  // Runner serializes calls. A protected file which cannot be read while
  // locked stays pending for the next activation.
  static func take(from url: URL) throws -> SharedInbox? {
    let manager = FileManager.default
    guard manager.fileExists(atPath: url.path) else { return nil }
    let modified = try manager.attributesOfItem(atPath: url.path)[.modificationDate] as? Date
    guard let modified, Date().timeIntervalSince(modified) < lifetime else {
      try manager.removeItem(at: url)
      throw Failure.invalid
    }
    let bytes = try read(url, limit: maxEnvelope)
    try manager.removeItem(at: url)
    let item = try PropertyListDecoder().decode(Self.self, from: bytes)
    try item.validate()
    return item
  }
}
