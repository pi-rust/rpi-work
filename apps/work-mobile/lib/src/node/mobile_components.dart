part of 'work_node.dart';

/// Host surfaces supported by version 1 of the mobile component protocol.
enum MobileSlot {
  composerActions('mobile.composer.actions'),
  composerContext('mobile.composer.context.items'),
  messageActions('mobile.message.actions'),
  messageFooter('mobile.message.footer'),
  sessionActions('mobile.session.actions'),
  sessionDecorations('mobile.session.decorations'),
  workspaceCards('mobile.workspace.cards'),
  notifications('mobile.notification.items'),
  settings('mobile.settings.sections'),
  bottomSheet('mobile.bottom.sheet');

  const MobileSlot(this.wire);
  final String wire;
}

/// Declarative operations only. The node never receives editor or session data.
enum MobileOperation { show, context, health }

/// A validated installation and authorization snapshot. Only decoded entries
/// can be used to construct an invocation.
final class MobileComponent {
  const MobileComponent._(
    this.plugin,
    this.id,
    this.slot,
    this.title,
    this.sha256,
    this.generation,
    this.operation,
  );

  final String plugin;
  final String id;
  final MobileSlot slot;
  final String title;
  final String sha256;
  final String generation;
  final MobileOperation operation;

  // work_component_api::valid_id and the v1 mobile wire limits.
  static final _id = RegExp(r'^[A-Za-z0-9._-]{1,96}$');
  static final _digest = RegExp(r'^[a-f0-9]{64}$');
  static const _maxItems = 64;
  static const _titleBytes = 120;
  static const _textBytes = 4096;
  // Bound the HTTP stream before JSON decoding, including escaped strings.
  static const _bodyBytes = 128 * 1024;
  static final _unsafe = RegExp(
    r'[\x00-\x08\x0b-\x1f\x7f-\x9f\u061c\u200e\u200f\u202a-\u202e\u2066-\u2069\ud800-\udfff]',
    unicode: true,
  );

  static String _plain(Object? raw, {bool title = false}) {
    final value = _string(raw);
    if (value.trim().isEmpty ||
        _unsafe.hasMatch(value) ||
        (title && (value.contains('\n') || value.contains('\t'))) ||
        utf8.encode(value).length > (title ? _titleBytes : _textBytes)) {
      throw const FormatException();
    }
    return value;
  }

  static MobileComponent _parse(Object? raw) {
    final item = _object(raw);
    final plugin = _string(item['plugin']);
    final id = _string(item['id']);
    final slot = MobileSlot.values
        .where((s) => s.wire == item['slot'])
        .firstOrNull;
    final operation = MobileOperation.values
        .where((op) => op.name == item['operation'])
        .firstOrNull;
    final hash = _string(item['sha256']);
    final generation = _string(item['generation']);
    bool valid(String s) => s != '.' && s != '..' && _id.hasMatch(s);
    if (item.length != 7 ||
        !valid(plugin) ||
        !valid(id) ||
        slot == null ||
        operation == null ||
        (operation == MobileOperation.context &&
            slot != MobileSlot.composerContext) ||
        !_digest.hasMatch(hash) ||
        !_digest.hasMatch(generation)) {
      throw const FormatException();
    }
    return MobileComponent._(
      plugin,
      id,
      slot,
      _plain(item['title'], title: true),
      hash,
      generation,
      operation,
    );
  }

  /// Reject the complete list on an unknown schema, malformed or duplicate entry.
  static List<MobileComponent> decodeList(Object? raw) {
    final data = _object(raw);
    final items = data['items'];
    if (data.length != 2 ||
        data['schemaVersion'] is! int ||
        data['schemaVersion'] != 1 ||
        items is! List ||
        items.length > _maxItems) {
      throw const FormatException();
    }
    final seen = <(String, String)>{};
    return List.unmodifiable(
      items.map((raw) {
        final item = _parse(raw);
        if (!seen.add((item.plugin, item.id))) throw const FormatException();
        return item;
      }),
    );
  }

  Json get _body => {
    'plugin': plugin,
    'id': id,
    'slot': slot.wire,
    'title': title,
    'sha256': sha256,
    'generation': generation,
    'operation': operation.name,
  };

  String _decodeReply(Object? raw) {
    final data = _object(raw);
    final echo = _parse(data['item'])._body;
    if (data.length != 2 || _body.entries.any((e) => echo[e.key] != e.value)) {
      throw const FormatException();
    }
    return _plain(data['text']);
  }
}

/// A missing revision identifies a legacy one-shot response. A null list is
/// the unchanged acknowledgement of a bounded wait, never an empty catalog.
typedef MobileSnapshot = ({String? revision, List<MobileComponent>? items});

/// One cancellable catalog GET. Holds no session, draft or message information.
final class MobileCatalogRead {
  MobileCatalogRead({this.after});
  final String? after;
  static const _header = 'x-work-mobile-revision';
  HttpClientRequest? _pending;
  bool _cancelled = false;
  bool _used = false;
  String? _revision;

  /// Abort only this read, leaving shared transports and writes alone.
  void cancel() {
    _cancelled = true;
    _pending?.abort();
    _pending = null;
  }

  bool get cancelled => _cancelled;

  bool _accept(HttpClientResponse response) {
    final values = response.headers[_header];
    if (values == null) return true;
    if (values.length != 1 ||
        !MobileComponent._digest.hasMatch(values.single)) {
      return false;
    }
    _revision = values.single;
    return true;
  }

  MobileSnapshot _decode(Object? raw) {
    final revision = _revision;
    if (after != null) {
      if (revision == null) throw const FormatException();
      if (revision == after) {
        final body = _object(raw);
        if (body.length != 1 || body['unchanged'] != true) {
          throw const FormatException();
        }
        return (revision: revision, items: null);
      }
    }
    final items = MobileComponent.decodeList(raw);
    if (revision != null && items.any((i) => i.generation != revision)) {
      throw const FormatException();
    }
    return (revision: revision, items: items);
  }
}

/// A node-generated audit view, bound to the exact visible installation.
final class MobileTaskAccess {
  const MobileTaskAccess._(this.item, this.canStart, this.canCancel);
  final MobileComponent item;
  final bool canStart;
  final bool canCancel;
  static const _status = 'audit.status';
  static const _start = 'audit.start';
  static const _cancel = 'audit.cancel';

  /// A plain v1 details view cannot grant access. The server also verifies
  /// the original audit declaration and current grants on every task request.
  static MobileTaskAccess? resolve(
    MobileComponent selected,
    MobileView view,
    List<MobileComponent> visible,
  ) {
    if (!visible.contains(selected) ||
        !const {_status, _start, _cancel}.contains(selected.id) ||
        selected.slot != MobileSlot.settings ||
        selected.operation != MobileOperation.show ||
        view.blocks.length != 1) {
      return null;
    }
    final marker = view.blocks.single;
    if (marker is! MobileDetails ||
        marker.label != selected.id ||
        marker.body != selected.generation) {
      return null;
    }
    MobileComponent? grant(String id) => visible
        .where(
          (i) =>
              i.plugin == selected.plugin &&
              i.sha256 == selected.sha256 &&
              i.generation == selected.generation &&
              i.slot == selected.slot &&
              i.operation == selected.operation &&
              i.id == id,
        )
        .firstOrNull;
    final status = grant(_status);
    return status == null
        ? null
        : MobileTaskAccess._(
            status,
            grant(_start) != null,
            grant(_cancel) != null,
          );
  }
}

/// Terminal states never turn back into running in a single subscription.
enum MobileTaskState { idle, running, completed, cancelled, failed }

/// Small, payload-free installation audit snapshot.
final class MobileTaskProgress {
  const MobileTaskProgress._(
    this._item,
    this.taskId,
    this.state,
    this.completed,
    this.total,
  );
  final MobileComponent _item;
  final String taskId;
  final MobileTaskState state;
  final int completed;
  final int total;
  bool get running => state == MobileTaskState.running;
  static final _id = RegExp(r'^[a-f0-9]{32}$');
  // Schema 1 allows at most 32 manifest actions per component.
  static const _maxChecks = 32;

  /// Reject malformed, misbound, regressing and inconsistent replies.
  static MobileTaskProgress decode(
    MobileTaskAccess access,
    Object? raw, {
    MobileTaskProgress? previous,
  }) {
    final data = _object(raw);
    final item = access.item;
    final id = _string(data['taskId']);
    final state = MobileTaskState.values
        .where((s) => s.name == data['state'])
        .firstOrNull;
    final done = data['completed'];
    final total = data['total'];
    if (data.length != 6 ||
        data['plugin'] != item.plugin ||
        data['generation'] != item.generation ||
        state == null ||
        done is! int ||
        total is! int ||
        done < 0 ||
        done > total ||
        total > _maxChecks ||
        (state == MobileTaskState.idle
            ? (id.isNotEmpty || total != 0)
            : (!_id.hasMatch(id) ||
                  total == 0 ||
                  (done == total) != (state == MobileTaskState.completed))) ||
        (previous != null &&
            (!previous.running ||
                previous._item != item ||
                previous.taskId != id ||
                previous.total != total ||
                done < previous.completed))) {
      throw const FormatException();
    }
    return MobileTaskProgress._(item, id, state, done, total);
  }
}

/// One abortable status subscription read. Writes are never replayed or aborted.
final class MobileTaskRead {
  HttpClientRequest? _pending;
  bool _cancelled = false;
  bool _used = false;
  void cancel() {
    _cancelled = true;
    _pending?.abort();
    _pending = null;
  }
}

/// Owner-only, pinned node operations. No session content is sent.
extension MobileTasks on WorkNode {
  /// Read immediately or wait for progress of one known running task.
  Future<MobileTaskProgress> readMobileTask(
    Object generation,
    MobileTaskAccess access,
    MobileTaskRead read, {
    MobileTaskProgress? previous,
    required bool Function() isCurrent,
  }) => _taskRequest(
    generation,
    access,
    'status',
    isCurrent,
    previous: previous,
    read: read,
  );

  /// Start only in response to the owner's explicit choice.
  Future<MobileTaskProgress> startMobileTask(
    Object generation,
    MobileTaskAccess access, {
    required bool Function() isCurrent,
  }) => _taskRequest(generation, access, 'start', isCurrent);

  /// Stop only the exact task reviewed by the owner.
  Future<MobileTaskProgress> cancelMobileTask(
    Object generation,
    MobileTaskAccess access,
    MobileTaskProgress previous, {
    required bool Function() isCurrent,
  }) =>
      _taskRequest(generation, access, 'cancel', isCurrent, previous: previous);

  Future<MobileTaskProgress> _taskRequest(
    Object generation,
    MobileTaskAccess access,
    String action,
    bool Function() isCurrent, {
    MobileTaskProgress? previous,
    MobileTaskRead? read,
  }) async {
    bool current() =>
        generation == mobileComponentGeneration &&
        read?._cancelled != true &&
        isCurrent();
    const stale = NodeException(_invalidResponse);
    if (!current() ||
        read?._used == true ||
        (action == 'start' && !access.canStart) ||
        (action == 'cancel' && (!access.canCancel || previous == null)) ||
        (previous != null &&
            (!previous.running || previous._item != access.item))) {
      throw stale;
    }
    read?._used = true;
    try {
      final result = await _request(
        'POST',
        ['components', 'mobile', 'tasks', action],
        body: action == 'start'
            ? access.item._body
            : {
                'item': access.item._body,
                'taskId': previous?.taskId ?? '',
                if (read != null) 'after': previous?.completed ?? 0,
              },
        mutation: read == null,
        markForbiddenAsAuthorizationLost: false,
        isCurrent: current,
        onRequest: read == null ? null : (request) => read._pending = request,
        acceptResponse: (response) =>
            current() &&
            (response.statusCode == HttpStatus.ok ||
                response.statusCode >= HttpStatus.multipleChoices),
        responseLimit: MobileComponent._textBytes,
        decode: (raw) {
          final data = MobileTaskProgress.decode(
            access,
            raw,
            previous: previous,
          );
          if ((action == 'start' && (!data.running || data.completed != 0)) ||
              (action == 'cancel' && data.running)) {
            throw const FormatException();
          }
          return data;
        },
      );
      if (!current()) throw stale;
      return result;
    } finally {
      read?._pending = null;
    }
  }
}

/// A declarative shortcut to the owner's native project task view. A matching
/// display marker is only a hint. The node must verify the typed declaration.
extension MobileTaskBoardAccess on MobileComponent {
  static const _boardId = 'tasks.board';
  bool get _boardCandidate =>
      slot == MobileSlot.workspaceCards &&
      id == _boardId &&
      operation == MobileOperation.show;

  /// Match the projected v1 details view for this exact installation.
  bool offersTaskBoard(MobileView view) {
    if (!_boardCandidate || view.blocks.length != 1) return false;
    final marker = view.blocks.single;
    return marker is MobileDetails &&
        marker.label == id &&
        marker.body == generation;
  }
}
