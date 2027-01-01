part of 'work_node.dart';

// Wire limits shared with work_node_api::api::handoff.
const _handoffCapacity = 32;
const _presenceAction = 'handoff.presence.v1';
// Presence.otherPhones is a u16 in work-node-api.
const _maxHandoffPhones = 0xffff;
const _presenceReplyLimit = 256;

/// One read of live subscriptions. No device names or activity history.
typedef HandoffPresence = ({bool desktopConnected, int otherPhones});
const _handoffTextBytes = 32 * 1024;
const _handoffPathBytes = 4096;
const _handoffImageSide = 2000;
const _handoffImageBytes = 1024 * 1024;
const _handoffBase64Length = ((_handoffImageBytes + 2) ~/ 3) * 4;
const _handoffBodyLimit = _handoffBase64Length + 6 * _handoffTextBytes + 4096;
final _handoffId = RegExp(r'^[0-9a-f]{32}$');

/// A receipt confirms delivery to the other device, not prompt submission.
enum HandoffState { pending, accepted }

/// The three payload types supported by handoff.v1.
enum HandoffKind { session, file, draft }

void _checkHandoff(bool valid) {
  if (!valid) throw const FormatException();
}

bool _handoffUnicode(String value) =>
    !value.runes.any((r) => r >= 0xd800 && r <= 0xdfff);

String _handoffIdentifier(Object? value) {
  final id = _string(value);
  _checkHandoff(_validRealtimeId(id) && _handoffUnicode(id));
  return id;
}

String _handoffPath(Object? value) {
  final path = _string(value);
  _checkHandoff(
    utf8.encode(path).length <= _handoffPathBytes &&
        _handoffUnicode(path) &&
        isProjectRelativePath(path) &&
        !path.startsWith('~') &&
        !path
            .split('/')
            .any((part) => part.endsWith('.') || part.endsWith(' ')),
  );
  return path;
}

/// One optional draft image. The transport carries canonical base64 only.
final class HandoffImage {
  HandoffImage._(this.name, this._data);
  final String name;
  final String _data;
  Uint8List get bytes => base64Decode(_data);

  /// Check the display label, type and size before offering a local attachment.
  static bool supported(String name, Uint8List bytes) {
    if (!_validRealtimeId(name) ||
        !_handoffUnicode(name) ||
        utf8.encode(name).length > 240 ||
        name.trim() != name ||
        name.startsWith('.') ||
        name.startsWith('~') ||
        name.endsWith('.') ||
        name.contains(RegExp(r'[/\\:<>"|?*]')) ||
        bytes.length > _handoffImageBytes) {
      return false;
    }
    final ext = name.contains('.') ? name.split('.').last.toLowerCase() : null;
    return switch (RasterImageFormat.detect(bytes)) {
      RasterImageFormat.png => ext == null || ext == 'png',
      RasterImageFormat.jpeg => ext == null || ext == 'jpeg' || ext == 'jpg',
      _ => false,
    };
  }

  // Mirror Rust's container and pixel bounds before invoking a raster decoder.
  static bool _side(int n) => n > 0 && n <= _handoffImageSide;

  static bool _png(ByteData data) {
    var pos = 8;
    var payload = false;
    while (pos + 12 <= data.lengthInBytes) {
      final size = data.getUint32(pos);
      final end = pos + size + 12;
      if (end > data.lengthInBytes) return false;
      var crc = 0xffffffff;
      for (var i = pos + 4; i < end - 4; i++) {
        crc ^= data.getUint8(i);
        for (var bit = 0; bit < 8; bit++) {
          crc = (crc >> 1) ^ (crc.isOdd ? 0xedb88320 : 0);
        }
      }
      if ((crc ^ 0xffffffff) != data.getUint32(end - 4)) return false;
      final type = data.getUint32(pos + 4);
      if (pos == 8) {
        if (type != 0x49484452 ||
            size != 13 || // IHDR
            !_side(data.getUint32(16)) ||
            !_side(data.getUint32(20)) ||
            data.getUint16(26) != 0 ||
            data.getUint8(28) > 1) {
          return false;
        }
        final depth = data.getUint8(24);
        final valid = switch (data.getUint8(25)) {
          0 => const {1, 2, 4, 8, 16}.contains(depth),
          3 => const {1, 2, 4, 8}.contains(depth),
          2 || 4 || 6 => depth == 8 || depth == 16,
          _ => false,
        };
        if (!valid) return false;
      } else if (const {
        0x49484452,
        0x6163544c,
        0x6663544c,
        0x66644154,
      }.contains(type)) {
        return false; // Reject duplicate IHDR and APNG chunks.
      } else if (type == 0x49444154 && size > 0) {
        payload = true; // IDAT
      } else if (type == 0x49454e44) {
        return size == 0 && payload && end == data.lengthInBytes; // IEND
      }
      pos = end;
    }
    return false;
  }

  static bool _jpeg(ByteData data) {
    var pos = 2;
    var frame = false, scan = false, table = false;
    final end = data.lengthInBytes;
    while (pos < end && data.getUint8(pos) == 0xff) {
      while (pos < end && data.getUint8(pos) == 0xff) {
        pos++;
      }
      if (pos == end) return false;
      final marker = data.getUint8(pos++);
      if (marker == 0xd9) return scan && pos == end;
      if (pos + 2 > end) return false;
      final start = pos;
      final size = data.getUint16(start);
      pos += size;
      if (size < 2 || pos > end) return false;
      switch (marker) {
        case >= 0xc0 && <= 0xc2:
          if (frame ||
              size < 11 ||
              data.getUint8(start + 2) != 8 ||
              !_side(data.getUint16(start + 3)) ||
              !_side(data.getUint16(start + 5)) ||
              !const {1, 3, 4}.contains(data.getUint8(start + 7)) ||
              size != 8 + 3 * data.getUint8(start + 7)) {
            return false;
          }
          frame = true;
        case 0xdb when size >= 67:
          table = true;
        case 0xda when frame && table && size >= 8:
          if (size != 6 + 2 * data.getUint8(start + 2)) return false;
          final payload = pos;
          while (pos + 1 < end) {
            if (data.getUint8(pos) != 0xff) {
              pos++;
              continue;
            }
            final next = data.getUint8(pos + 1);
            if (next != 0 && (next < 0xd0 || next > 0xd7)) break;
            pos += 2;
          }
          if (pos == payload) return false;
          scan = true;
        case 0xc4 || 0xdd || (>= 0xe0 && <= 0xef) || 0xfe:
          break;
        default:
          return false;
      }
    }
    return false;
  }

  factory HandoffImage(String name, Uint8List bytes) {
    _checkHandoff(supported(name, bytes));
    final view = ByteData.sublistView(bytes);
    _checkHandoff(bytes.first == 0xff ? _jpeg(view) : _png(view));
    return HandoffImage._(name, base64Encode(bytes));
  }

  factory HandoffImage._decode(Object? value) {
    final map = _object(value);
    final data = _string(map['data']);
    _checkHandoff(map.length == 2 && data.length <= _handoffBase64Length);
    final result = HandoffImage(_string(map['name']), base64Decode(data));
    _checkHandoff(result._data == data);
    return result;
  }
}

/// A validated preview from one specific inbox, without private draft data.
final class HandoffSummary {
  HandoffSummary._(
    this._client,
    this.id,
    this.kind,
    this.projectId,
    this.sessionId,
    this.path,
  );
  final HandoffClient _client;
  final String id;
  final HandoffKind kind;
  final String projectId;
  final String? sessionId;
  final String? path;

  factory HandoffSummary._decode(HandoffClient client, Object? value) {
    final map = _object(value);
    final id = _string(map['id']);
    _checkHandoff(map.length == 4 && _handoffId.hasMatch(id));
    final kind = switch (map['kind']) {
      'file' => HandoffKind.file,
      'session' => HandoffKind.session,
      'draft' => HandoffKind.draft,
      _ => throw const FormatException(),
    };
    return HandoffSummary._(
      client,
      id,
      kind,
      _handoffIdentifier(map['projectId']),
      kind == HandoffKind.file ? null : _handoffIdentifier(map['sessionId']),
      kind == HandoffKind.file ? _handoffPath(map['path']) : null,
    );
  }
}

/// Validated location or draft. Never interpret a file reference as a local path.
final class HandoffItem {
  HandoffItem._(
    this.kind,
    this.projectId, {
    this.sessionId,
    this.messageId,
    this.path,
    this.line,
    this.text,
    this.image,
  });
  final HandoffKind kind;
  final String projectId;
  final String? sessionId;
  final String? messageId;
  final String? path;
  final int? line;
  final String? text;
  final HandoffImage? image;

  factory HandoffItem.session(
    String project,
    String session, {
    String? messageId,
  }) => HandoffItem._(
    HandoffKind.session,
    _handoffIdentifier(project),
    sessionId: _handoffIdentifier(session),
    messageId: messageId == null ? null : _handoffIdentifier(messageId),
  );

  factory HandoffItem.file(String project, String path, {int? line}) {
    _checkHandoff(line == null || (line > 0 && line <= 0xffffffff));
    return HandoffItem._(
      HandoffKind.file,
      _handoffIdentifier(project),
      path: _handoffPath(path),
      line: line,
    );
  }

  factory HandoffItem.draft(
    String project,
    String session,
    String text, {
    HandoffImage? image,
  }) {
    _checkHandoff(
      (text.trim().isNotEmpty || image != null) &&
          !text.contains('\x00') &&
          _handoffUnicode(text) &&
          utf8.encode(text).length <= _handoffTextBytes,
    );
    return HandoffItem._(
      HandoffKind.draft,
      _handoffIdentifier(project),
      sessionId: _handoffIdentifier(session),
      text: text,
      image: image,
    );
  }

  Json get _wire => {
    'kind': kind.name,
    'projectId': projectId,
    'sessionId': ?sessionId,
    'messageId': ?messageId,
    'path': ?path,
    'line': ?line,
    'text': ?text,
    if (image case final picture?)
      'image': {'name': picture.name, 'data': picture._data},
  };

  factory HandoffItem._decode(HandoffSummary expected, Object? value) {
    final data = _object(value);
    _checkHandoff(
      data['kind'] == expected.kind.name &&
          data['projectId'] == expected.projectId &&
          data['sessionId'] == expected.sessionId &&
          data['path'] == expected.path,
    );
    final project = expected.projectId;
    final result = switch (expected.kind) {
      HandoffKind.session => HandoffItem.session(
        project,
        expected.sessionId!,
        messageId: _optionalString(data['messageId']),
      ),
      HandoffKind.file => HandoffItem.file(
        project,
        expected.path!,
        line: data['line'] == null ? null : _integer(data['line']),
      ),
      HandoffKind.draft => HandoffItem.draft(
        project,
        expected.sessionId!,
        _string(data['text']),
        image: data['image'] == null
            ? null
            : HandoffImage._decode(data['image']),
      ),
    };
    _checkHandoff(result._wire.length == data.length);
    return result;
  }
}

// Compare cookie identities across renewals without retaining retired credentials.
final _handoffLogins = Expando<Object>();
final _handoffClients = Expando<HandoffClient>();
final _handoffReads = Expando<Object>();

/// Handoff is advertised by the Rust listener only to unrestricted paired
/// owners. Also require a locally saved, non-delegated device and pinned TLS.
extension WorkNodeHandoff on WorkNode {
  Object? get _handoffGeneration {
    if (recovery._reset == null ||
        !usesAppTls ||
        !usesPairing ||
        !bindingSaved ||
        _device?.delegated != false ||
        origin.scheme != 'https') {
      return null;
    }
    final connection = mobileComponentGeneration;
    if (connection == null) return null;
    return (connection, _handoffLogins[_cookie!] ??= Object(), _generation);
  }

  /// Never reuse discovery across grants, cookie renewals or reconnects.
  HandoffClient? get handoff {
    final client = _handoffClients[this];
    return client != null && client.active ? client : null;
  }

  /// Whether a current capability check authorizes showing the entry.
  bool get handoffAvailable => handoff != null;

  /// Invalidate discovery when the paired login or transport changes.
  Object? get handoffScope => _handoffGeneration;

  /// Discover the optional capability. Older or unavailable nodes stay hidden.
  Future<bool> refreshHandoff() async {
    final request = _handoffReads[this] = Object();
    final generation = _handoffGeneration;
    if (generation == null) {
      _handoffClients[this]?._invalidate();
      _handoffClients[this] = null;
      return false;
    }
    bool current() =>
        request == _handoffReads[this] && generation == _handoffGeneration;
    try {
      final actions = await _request(
        'GET',
        ['capabilities'],
        isCurrent: current,
        responseLimit: _handoffBodyLimit,
        markForbiddenAsAuthorizationLost: false,
        decode: (value) => _array(_object(value)['supportedActions'], _string),
      );
      if (!current()) return false;
      final supported = actions.contains('handoff.v1');
      final presence = actions.contains(_presenceAction);
      final previous = handoff;
      if (!supported) {
        _handoffClients[this] = null;
      } else if (previous == null || previous._presence != presence) {
        _handoffClients[this] = HandoffClient._(this, generation, presence)
          .._lastId = previous?._lastId;
      }
      if (previous != null && !previous.active) previous._invalidate();
      return supported;
    } on NodeException {
      if (request == _handoffReads[this]) {
        _handoffClients[this]?._invalidate();
        _handoffClients[this] = null;
      }
      return false;
    }
  }
}

/// One pinned login. A write is never replayed, even after a timeout.
final class HandoffClient {
  HandoffClient._(this.node, this._generation, this._presence);
  final bool _presence;
  final _invalidated = StreamController<void>.broadcast();

  /// Notify an open panel when discovery or an authorization error retires it.
  Stream<void> get invalidated => _invalidated.stream;
  void _invalidate() {
    if (!_invalidated.isClosed) {
      _invalidated.add(null);
      unawaited(_invalidated.close());
    }
  }

  bool get supportsPresence => active && _presence;
  final WorkNode node;
  final Object _generation;
  String? _lastId;
  bool get active =>
      _handoffClients[node] == this && node._handoffGeneration == _generation;
  bool get hasReceipt => active && _lastId != null;

  Future<T> _post<T>(
    Json body,
    bool Function() isCurrent,
    T Function(Json) decode,
  ) async {
    bool current() => active && isCurrent();
    const stale = NodeException(_invalidResponse);
    if (!current()) throw stale;
    try {
      final result = await node._request(
        'POST',
        ['handoff'],
        body: body,
        mutation: body['op'] == 'send' || body['op'] == 'accept',
        isCurrent: current,
        recoverCookie: false,
        markForbiddenAsAuthorizationLost: false,
        responseLimit: body['op'] == 'presence'
            ? _presenceReplyLimit
            : _handoffBodyLimit,
        acceptResponse: (response) =>
            current() &&
            (response.statusCode >= 300 ||
                (response.statusCode == HttpStatus.ok &&
                    response.headers.contentType?.mimeType ==
                        'application/json')),
        decode: (value) => decode(_object(value)),
      );
      if (!current()) throw stale;
      return result;
    } on NodeException catch (error) {
      if (error.authorizationLost && _handoffClients[node] == this) {
        _handoffClients[node] = null;
        _handoffReads[node] = null;
        _invalidate();
      }
      rethrow;
    }
  }

  /// Read only the currently subscribed conversation, without opening it.
  Future<HandoffPresence> presence(
    String project,
    String session, {
    required bool Function() isCurrent,
  }) async {
    if (!supportsPresence) throw const NodeException(_invalidResponse);
    return _post(
      {
        'op': 'presence',
        'projectId': _handoffIdentifier(project),
        'sessionId': _handoffIdentifier(session),
      },
      isCurrent,
      (data) {
        final count = data['otherPhones'];
        final desktop = data['desktopConnected'];
        if (data.length != 3 ||
            data['op'] != 'presence' ||
            desktop is! bool ||
            count is! int ||
            count < 0 ||
            count > _maxHandoffPhones) {
          throw const FormatException();
        }
        return (desktopConnected: desktop, otherPhones: count);
      },
    );
  }

  /// Read previews without consuming them.
  Future<List<HandoffSummary>> inbox({required bool Function() isCurrent}) =>
      _post({'op': 'inbox'}, isCurrent, (data) {
        final items = data['items'];
        _checkHandoff(
          data.length == 2 &&
              data['op'] == 'inbox' &&
              items is List &&
              items.length <= _handoffCapacity,
        );
        final result = _array(
          items,
          (item) => HandoffSummary._decode(this, item),
        );
        _checkHandoff(
          result.map((item) => item.id).toSet().length == result.length,
        );
        return result;
      });

  /// Consume a confirmed preview and verify its exact target before delivery.
  Future<HandoffItem> accept(
    HandoffSummary summary, {
    required bool Function() isCurrent,
  }) async {
    if (summary._client != this) throw const NodeException(_invalidResponse);
    return _post({'op': 'accept', 'id': summary.id}, isCurrent, (data) {
      _checkHandoff(
        data.length == 3 && data['op'] == 'accept' && data['id'] == summary.id,
      );
      return HandoffItem._decode(summary, data['item']);
    });
  }

  /// Generate a fresh ID for each explicit send. Keep it for manual readback
  /// even when the node may have committed before a response was lost.
  Future<HandoffState> send(
    HandoffItem item, {
    required bool Function() isCurrent,
  }) async {
    if (!active || !isCurrent()) throw const NodeException(_invalidResponse);
    final random = Random.secure();
    final id = _hex(List.generate(16, (_) => random.nextInt(256)));
    _lastId = id;
    return _receipt(id, isCurrent, item: item);
  }

  /// Query only the most recent outgoing receipt on this login.
  Future<HandoffState> status({required bool Function() isCurrent}) async {
    final id = _lastId;
    if (id == null) throw const NodeException(_invalidResponse);
    return _receipt(id, isCurrent);
  }

  Future<HandoffState> _receipt(
    String id,
    bool Function() current, {
    HandoffItem? item,
  }) => _post(
    {'op': item == null ? 'status' : 'send', 'id': id, 'item': ?item?._wire},
    () => current() && _lastId == id,
    (data) {
      _checkHandoff(
        data.length == 3 && data['op'] == 'status' && data['id'] == id,
      );
      return switch (data['state']) {
        'pending' => HandoffState.pending,
        'accepted' => HandoffState.accepted,
        _ => throw const FormatException(),
      };
    },
  );
}
