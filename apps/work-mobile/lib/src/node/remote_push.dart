part of 'work_node.dart';

/// A complete replacement for the notification preferences of one login.
/// The transport never stores the device token in these preferences.
final class RemotePushPreferences {
  RemotePushPreferences({
    required this.language,
    required Set<String> mutedProjectIds,
    this.sound = false,
  }) : mutedProjectIds = Set.unmodifiable(mutedProjectIds);

  final String language;
  final Set<String> mutedProjectIds;
  final bool sound;
}

// Registration is per login. Remember only the last acknowledged choices in
// memory, including muted projects temporarily missing from the catalog.
final _pushLogins = Expando<Object>();
final _pushChoices = Expando<RemotePushPreferences>();
final _pushWrites = Expando<bool>();

/// A short-lived handle for a consent dialog or notification tap. Reopen after a reconnect.
final class RemotePushConnection {
  RemotePushConnection._(this._node, this._generation) : _grant = _node._grant;

  final WorkNode _node;
  final Object _grant;
  final Object _generation;

  /// Never reuse a permission prompt or token across connections or logins.
  bool get current => _generation == _node._pushGeneration;

  /// A 401 can invalidate the transport itself. Ignore it after a new login.
  bool get authorizationLost =>
      !_node._closed &&
      identical(_grant, _node._grant) &&
      _node.needsAuthorization;

  /// Last choices for this grant only, not proof of continued delivery.
  RemotePushPreferences? get previous => current ? _pushChoices[_grant] : null;

  // Limits and formats mirror work-node-service/src/push/mod.rs v1.
  static const _maxMuted = 256;
  static const _maxProjectBytes = 256;
  static const _maxBodyBytes = 32 * 1024;
  static const _maxReplyBytes = 1024;
  static final _apns = RegExp(r'^(?:[0-9a-f]{2}){16,256}$');
  static final _fcm = RegExp(r'^[a-zA-Z0-9_:.-]{32,4096}$');
  static final _control = RegExp(r'[\x00-\x1f\x7f-\x9f]');

  /// Resolve only the opaque v1 event ID. The node checks its binding to this
  /// owner login. A missing or expired binding must never prompt a new login.
  Future<({String projectId, String sessionId})?> resolveTap(
    String eventId,
  ) async {
    if (!current || !_secretPattern.hasMatch(eventId)) return null;
    final target = await _node._request(
      'POST',
      ['push', 'resolve'],
      body: {'eventId': eventId},
      recoverCookie: false,
      markForbiddenAsAuthorizationLost: false,
      responseLimit: _maxReplyBytes,
      isCurrent: () => current,
      acceptResponse: (response) =>
          current && (response.statusCode == 200 || response.statusCode >= 300),
      decode: (data) {
        final value = _object(data);
        if (value.length != 2) throw const FormatException();
        String identifier(String key) {
          final id = _string(value[key]);
          if (!_validRealtimeId(id) ||
              id == '.' ||
              id == '..' ||
              id.contains('/') ||
              id.contains(r'\') ||
              id.runes.any((r) => r >= 0xd800 && r <= 0xdfff)) {
            throw const FormatException();
          }
          return id;
        }

        return (
          projectId: identifier('projectId'),
          sessionId: identifier('sessionId'),
        );
      },
    );
    return current ? target : null;
  }

  /// Submit once after explicit consent. Never retry a write on a new login.
  Future<void> register({
    required String provider,
    required String token,
    required RemotePushPreferences preferences,
    required bool Function() isCurrent,
  }) async {
    final valid = switch (provider) {
      'apns' => _apns.hasMatch(token),
      'fcm' => _fcm.hasMatch(token),
      _ => false,
    };
    final muted = preferences.mutedProjectIds;
    if (!valid ||
        !const {'en', 'zh-CN'}.contains(preferences.language) ||
        muted.length > _maxMuted ||
        muted.any(
          (id) =>
              id.trim().isEmpty ||
              utf8.encode(id).length > _maxProjectBytes ||
              _control.hasMatch(id),
        )) {
      throw const FormatException();
    }
    final Json body = {
      'provider': provider,
      'token': token,
      'kinds': ['completed', 'failed', 'approval', 'question'],
      'mutedProjectIds': muted.toList()..sort(),
      'language': preferences.language,
      'sound': preferences.sound,
    };
    if (utf8.encode(jsonEncode(body)).length > _maxBodyBytes) {
      throw const FormatException();
    }
    await _send(body, preferences, isCurrent);
  }

  /// Revoke even when this build cannot obtain a token or permission was denied.
  Future<void> revoke({required bool Function() isCurrent}) =>
      _send({}, null, isCurrent);

  Future<void> _send(
    Json body,
    RemotePushPreferences? choices,
    bool Function() isCurrent,
  ) async {
    bool active() => current && isCurrent();
    if (!active() || _pushWrites[_grant] == true) {
      throw const NodeException(_invalidResponse);
    }
    _pushWrites[_grant] = true;
    try {
      await _node._request<void>(
        'POST',
        ['push', choices == null ? 'revoke' : 'register'],
        body: body,
        mutation: true,
        recoverCookie: false,
        markForbiddenAsAuthorizationLost: false,
        responseLimit: _maxReplyBytes,
        isCurrent: active,
        acceptResponse: (response) =>
            current &&
            (response.statusCode == 200 || response.statusCode >= 300),
        decode: (data) {
          if (_object(data).length != 1) throw const FormatException();
          _requireOk(data);
        },
      );
      if (!current) {
        throw const NodeException(_invalidResponse, outcomeUnknown: true);
      }
      _pushChoices[_grant] = choices;
    } finally {
      _pushWrites[_grant] = null;
    }
  }
}

/// Push is available only on a verified, pinned, non-delegated connection.
/// The server independently verifies unrestricted ownership on each POST.
extension WorkNodeRemotePush on WorkNode {
  Object? get _pushGeneration {
    if (recovery._reset == null ||
        !usesAppTls ||
        origin.scheme != 'https' ||
        recovery.waiting) {
      return null;
    }
    final connection = mobileComponentGeneration;
    if (connection == null) return null;
    // Compare cookie identity without retaining a retired login credential.
    return (connection, _pushLogins[_cookie!] ??= Object(), _generation);
  }

  /// Capture the current connection before showing the registration prompt.
  RemotePushConnection? get remotePush {
    final generation = _pushGeneration;
    return generation == null ? null : RemotePushConnection._(this, generation);
  }
}
