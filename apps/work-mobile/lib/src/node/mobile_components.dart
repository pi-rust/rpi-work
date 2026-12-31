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
