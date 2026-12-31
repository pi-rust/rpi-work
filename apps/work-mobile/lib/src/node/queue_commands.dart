part of 'work_node.dart';

class QueuedMessage {
  const QueuedMessage._(
    this.entryId,
    this.queue,
    this.text,
    this.status,
    this._message,
  );

  final String entryId;
  final String queue;
  final String text;
  final String? status;
  final Object? _message;

  bool get isPending => switch (status?.toLowerCase()) {
    null || 'queued' || 'pending' => true,
    _ => false,
  };

  Object? get _payload => switch (_message) {
    {'message': Json message} => message,
    _ => _message,
  };

  // Extensions share the node queue with user messages. Their pending work
  // still affects dispatch, but it must not appear in the user's draft list.
  bool get isUserMessage {
    final message = _payload;
    if (message is! Json) return true;
    final role = message['role'] ?? message['kind'];
    return role == null || role == 'user';
  }

  // A queue preview may be truncated. Preserve the original message and
  // never withdraw a mixed-content item to send just its visible text.
  String? get editableText {
    if (!isUserMessage) return null;
    Object? value = _payload;
    if (value is Json && value.containsKey('content')) value = value['content'];
    final original = switch (value) {
      null => text,
      String body => body,
      {'type': 'text', 'text': String body} => body,
      [{'type': 'text', 'text': String body}] => body,
      _ => null,
    };
    return original != null && original.trim().isNotEmpty ? original : null;
  }

  bool get canEdit => editableText != null;
}

enum QueueCancellation { cancelled, alreadyCleared, alreadyConsumed }

class ReclaimedQueueImage {
  const ReclaimedQueueImage._(this.mediaType, this.data);

  final String mediaType;
  final String data;

  factory ReclaimedQueueImage._fromJson(Json image) => ReclaimedQueueImage._(
    _string(image['mediaType']),
    _string(image['data']),
  );
}

class ReclaimedQueueMessage {
  const ReclaimedQueueMessage._(this.text, this.images);

  final String text;
  final List<ReclaimedQueueImage> images;

  factory ReclaimedQueueMessage._fromJson(Json message) =>
      ReclaimedQueueMessage._(
        _string(message['text']),
        _array(message['images'] ?? const [], (value) {
          return ReclaimedQueueImage._fromJson(_object(value));
        }),
      );
}

/// Messages explicitly handed back by the node in this stop acknowledgement.
/// A pending resume or a changed queue snapshot supplies no draft content.
class QueueStopRecovery {
  QueueStopRecovery._(Iterable<ReclaimedQueueMessage> messages)
    : messages = List.unmodifiable(messages);

  factory QueueStopRecovery._fromAbort(Json data) => QueueStopRecovery._([
    for (final queue in ['steer', 'followUp'])
      ..._array(data[queue] ?? const [], (value) {
        return ReclaimedQueueMessage._fromJson(_object(value));
      }),
  ]);

  final List<ReclaimedQueueMessage> messages;

  String prependTo(String draft) => [
    for (final message in messages)
      if (message.text.isNotEmpty) message.text,
    if (draft.isNotEmpty) draft,
  ].join('\n\n');
}

extension WorkNodeQueueCommands on WorkNode {
  /// Use in place of [WorkNode.abort] to receive the reclaimed messages once.
  /// This acknowledges the stop request. Run settlement still arrives separately.
  Future<QueueStopRecovery> abortWithQueueRecovery(String id) => _queueCommand(
    id,
    'abort',
    const {},
    mutation: true,
    allowMissingData: true,
    decode: (data) {
      if (data['accepted'] == false || data['aborted'] == false) {
        throw const NodeException('节点拒绝了停止操作。');
      }
      return QueueStopRecovery._fromAbort(data);
    },
  );

  Future<bool> resumePending(String id) => _queueCommand(
    id,
    'resume_pending',
    const {},
    mutation: true,
    decode: (data) => switch ((data['accepted'], data['resumed'])) {
      (true, null) => true,
      (null || false, false) => false,
      (false, null) => throw const NodeException('节点拒绝恢复会话。'),
      _ => throw const FormatException(),
    },
  );

  Future<T> _queueCommand<T>(
    String id,
    String command,
    Json fields, {
    required bool mutation,
    required T Function(Json) decode,
    bool allowMissingData = false,
  }) async => _request(
    'POST',
    _session(id, 'commands'),
    mutation: mutation,
    body: {
      'type': command,
      ...fields,
      if (command == 'queue_message')
        ...?await _clientProfiles[id]?.forSubmission(),
    },
    decode: (value) {
      final reply = _object(value);
      if (reply['type'] != 'response' || reply['command'] != command) {
        throw const FormatException();
      }
      if (!_boolean(reply['success'])) {
        throw const NodeException('节点拒绝了队列操作。');
      }
      final data = reply['data'];
      return decode(
        data == null && allowMissingData ? const {} : _object(data),
      );
    },
  );
}

/// The node reserved a queue operation, but its acknowledgement was lost.
/// [read] checks that original reference only, without executing a command.
class QueueOperationPending extends NodeException {
  const QueueOperationPending(this.read)
    : super(_invalidResponse, outcomeUnknown: true);

  final Future<bool?> Function(WorkNode node, String session) read;
}

// Operation references are embedded as individual HTTP path segments.
String _queueReference(Object? value) {
  final id = _string(value);
  if (!_validRealtimeId(id) ||
      id == '.' ||
      id == '..' ||
      id.contains('/') ||
      id.contains('\\')) {
    throw const FormatException();
  }
  return id;
}

bool? _queueAcceptance(Object? status, String delivery) {
  if (status case {
    'state': 'knownResult',
    'outcome': {'status': 'failed', 'error': {'code': String code}},
  }) {
    return code == 'outcomeUnknown' ? null : false;
  }
  if (status case {
    'state': 'knownResult',
    'outcome': {'status': 'succeeded', 'value': Json reply},
  }) {
    if (reply['type'] != 'response' || reply['command'] != 'queue_message') {
      return null;
    }
    if (!_boolean(reply['success'])) return false;
    final data = _object(reply['data']);
    if (!_boolean(data['accepted'])) return false;
    // Follow-ups historically acknowledge with just accepted:true. Steering
    // requires both the target queue and its entry ID, as in enqueueMessage.
    final steer = delivery == 'steer';
    if ((steer || data.containsKey('queue')) && data['queue'] != delivery) {
      return null;
    }
    if ((steer || data.containsKey('entryId')) &&
        !_validRealtimeId(_string(data['entryId']))) {
      return null;
    }
    return true;
  }
  return null;
}

extension QueueSubmission on WorkNode {
  /// Reserve one realtime v1 operation for the active owner. Nodes without a
  /// realtime identity use the original HTTP command once, with no replay.
  Future<bool> enqueueWithReceipt(
    String id,
    String text, {
    required bool steer,
    required bool Function() canExecute,
  }) async {
    final epoch = recovery.ownerEpoch;
    final delivery = steer ? 'steer' : 'followUp';
    if (!canExecute()) throw _realtimeDisconnected;
    if (epoch == null) return enqueueMessage(id, text, deliverAs: delivery);
    _session(id);
    final revision = recovery.revision;
    final transport = _transport;
    void check() {
      _requireTransport(transport, revision: revision);
      if (recovery.ownerEpoch != epoch) throw _realtimeDisconnected;
    }

    // The live subscription owns its stream. Use a short-lived authenticated
    // command socket so events and command replies cannot consume each other.
    WebSocket? opened;
    StreamIterator<dynamic>? incoming;
    QueueOperationPending? pending;
    _writes++;
    try {
      final profile = await _clientProfiles[id]?.forSubmission();
      final discovery = await _request(
        'GET',
        ['transports'],
        decode: (value) {
          final data = _object(value);
          if (data['path'] != _realtimePath ||
              data['subprotocol'] != _realtimeProtocol) {
            throw const FormatException();
          }
          return _realtimeIdentity(this, data);
        },
      );
      check();
      if (_queueReference(discovery.ownerEpoch) != epoch) {
        throw _realtimeDisconnected;
      }
      final (socket, responded) = await _upgradeRealtime(
        this,
        recoverCookie: false,
      );
      opened = socket;
      check();
      _sockets[socket] = null;
      final frames = incoming = StreamIterator<dynamic>(socket);
      Future<Json> receive(String type, [String? request]) async {
        if (!await frames.moveNext().timeout(_timeout)) {
          throw _realtimeDisconnected;
        }
        check();
        final raw = _string(frames.current);
        if (utf8.encode(raw).length > _maxRealtimeBytes) {
          throw const FormatException();
        }
        final frame = _object(jsonDecode(raw));
        if (_integer(frame['version']) != _realtimeVersion ||
            frame['type'] != type ||
            frame['requestId'] != request) {
          throw const FormatException();
        }
        responded?.call();
        return frame;
      }

      final hello = _object((await receive('hello'))['hello']);
      if (_realtimeIdentity(this, hello) != discovery ||
          !_validRealtimeId(_string(hello['connectionId']))) {
        throw const FormatException();
      }
      socket.add(
        jsonEncode({
          'type': 'reserve',
          'version': _realtimeVersion,
          'requestId': 'reserve',
          'sessionId': id,
          'kind': 'sessionCommand',
          'clientInstanceId': _AppClientProfile._randomHex(16),
        }),
      );
      final reserved = await receive('reserved', 'reserve');
      final reference = _object(reserved['operation']);
      if (reference['ownerEpoch'] != epoch) throw const FormatException();
      final operation = _queueReference(reference['operationId']);
      final execute = jsonEncode({
        'type': 'execute',
        'version': _realtimeVersion,
        'requestId': 'execute',
        'operation': {'ownerEpoch': epoch, 'operationId': operation},
        'payload': {
          'type': 'queue_message',
          'message': text,
          'deliverAs': delivery,
          ...?profile,
        },
      });
      if (utf8.encode(execute).length > _maxRealtimeBytes) {
        throw const FormatException();
      }
      check();
      if (!canExecute()) throw _realtimeDisconnected;
      pending = QueueOperationPending((node, session) async {
        if (!identical(node, this) ||
            session != id ||
            recovery.ownerEpoch != epoch) {
          return null;
        }
        return _request(
          'GET',
          ['realtime', 'operations', epoch, operation],
          decode: (status) => recovery.ownerEpoch == epoch
              ? _queueAcceptance(status, delivery)
              : null,
        );
      });
      socket.add(execute);
      final reply = await receive('status', 'execute');
      final ref = _object(reply['operation']);
      if (ref['ownerEpoch'] != epoch || ref['operationId'] != operation) {
        throw pending;
      }
      return _queueAcceptance(reply['status'], delivery) ?? (throw pending);
    } on NodeException catch (error) {
      throw pending ?? error;
    } on FormatException {
      throw pending ?? const NodeException(_invalidResponse);
    } on TimeoutException {
      throw pending ?? _realtimeDisconnected;
    } on IOException {
      throw pending ?? _realtimeDisconnected;
    } on StateError {
      throw pending ?? _realtimeDisconnected;
    } finally {
      _writes--;
      incoming?.cancel().ignore();
      if (opened != null) {
        _sockets.remove(opened);
        unawaited(_closeSocket(opened));
      }
    }
  }
}
