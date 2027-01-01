part of 'work_node.dart';

/// Changes the owner may review locally. The client cannot approve changes.
enum MobileReviewOperation { install, remove, grants }

/// A package name or a reduction pinned to one authorized package snapshot.
final class MobileReviewRequest {
  MobileReviewRequest._(this.operation, this.plugin, this._entry, this.items);

  final MobileReviewOperation operation;
  final String plugin;
  final ({String sha256, String generation})? _entry;
  final List<String> items;

  /// Accept exactly the component ID grammar, never a URL or file path.
  static bool validPlugin(String id) =>
      id != '.' && id != '..' && MobileComponent._id.hasMatch(id);

  /// Only the owner can select the actual package and grants.
  factory MobileReviewRequest.install(String plugin) {
    if (!validPlugin(plugin)) throw const FormatException();
    return MobileReviewRequest._(
      MobileReviewOperation.install,
      plugin,
      null,
      const [],
    );
  }

  /// With no [keep], request removal. An empty [keep] revokes all mobile grants.
  factory MobileReviewRequest.pinned(
    List<MobileComponent> entries, {
    List<String>? keep,
  }) {
    if (entries.isEmpty || entries.length > MobileComponent._maxItems) {
      throw const FormatException();
    }
    final first = entries.first;
    final allowed = <String>{};
    for (final item in entries) {
      if (item.plugin != first.plugin ||
          item.sha256 != first.sha256 ||
          item.generation != first.generation ||
          !allowed.add(item.id)) {
        throw const FormatException();
      }
    }
    if (keep != null &&
        (keep.length >= allowed.length ||
            keep.any((id) => !allowed.remove(id)))) {
      throw const FormatException();
    }
    return MobileReviewRequest._(
      keep == null
          ? MobileReviewOperation.remove
          : MobileReviewOperation.grants,
      first.plugin,
      (sha256: first.sha256, generation: first.generation),
      List.unmodifiable(keep ?? const <String>[]),
    );
  }

  Json get _body => {
    'operation': operation.name,
    'plugin': plugin,
    if (_entry case final entry?) ...{
      'sha256': entry.sha256,
      'generation': entry.generation,
      'items': items,
    },
  };
}

/// Pending means queued only. The live catalog remains authoritative.
enum MobileReviewState { pending, approved, rejected, expired }

/// One ephemeral review receipt. Only an exact ID match can update it.
final class MobileReviewReceipt {
  const MobileReviewReceipt._(this.id, this.state);
  final String id;
  final MobileReviewState state;
  // Node review IDs are serialized as 16 bytes of lowercase hex.
  static final _id = RegExp(r'^[0-9a-f]{32}$');

  /// A submission must always be acknowledged as pending.
  factory MobileReviewReceipt.decode(
    Object? raw, {
    MobileReviewReceipt? previous,
  }) {
    final data = _object(raw);
    final id = _string(data['reviewId']);
    final state = MobileReviewState.values
        .where((v) => v.name == data['state'])
        .firstOrNull;
    if (data.length != 2 ||
        !_id.hasMatch(id) ||
        state == null ||
        (previous == null
            ? state != MobileReviewState.pending
            : previous.id != id ||
                  previous.state != MobileReviewState.pending)) {
      throw const FormatException();
    }
    return MobileReviewReceipt._(id, state);
  }
}

/// A volatile node snapshot pinned to this exact connection and catalog.
/// Empty values mean that no live owner has published for this catalog.
final class MobileVisibility {
  MobileVisibility._(
    this._connection,
    this._catalog,
    this._revision,
    this.values,
  );

  final Object _connection;
  final List<MobileComponent> _catalog;
  final String _revision;
  final Map<MobileComponent, bool> values;

  static MobileVisibility _decode(
    Object? raw,
    Object connection,
    List<MobileComponent> catalog,
  ) {
    final data = _object(raw);
    final revision = _string(data['revision']);
    final entries = data['items'];
    if (data.length != 3 ||
        data['generation'] != catalog.first.generation ||
        !MobileComponent._digest.hasMatch(revision) ||
        entries is! List ||
        (entries.isNotEmpty && entries.length != catalog.length)) {
      throw const FormatException();
    }
    final allowed = {for (final i in catalog) (i.plugin, i.id, i.sha256): i};
    final values = <MobileComponent, bool>{};
    for (final rawEntry in entries) {
      final entry = _object(rawEntry);
      final item = allowed.remove((
        _string(entry['plugin']),
        _string(entry['id']),
        _string(entry['sha256']),
      ));
      final visible = entry['visible'];
      if (item == null || entry.length != 4 || visible is! bool) {
        throw const FormatException();
      }
      values[item] = visible;
    }
    return MobileVisibility._(
      connection,
      catalog,
      revision,
      Map.unmodifiable(values),
    );
  }
}

/// Manual, owner-only visibility sharing. No settings, contents or credentials
/// can be included in either request body.
extension MobileVisibilitySync on WorkNode {
  /// Pull after a user gesture. Supplying [previous] checks for conflicts before
  /// applying the selected differences locally.
  Future<MobileVisibility> readMobileVisibility(
    Object connection,
    List<MobileComponent> items, {
    MobileVisibility? previous,
    required bool Function() isCurrent,
  }) => _visibilityRequest(connection, items, isCurrent, previous: previous);

  /// Replace the reviewed revision only, with one boolean per granted item.
  Future<MobileVisibility> publishMobileVisibility(
    Object connection,
    List<MobileComponent> items,
    MobileVisibility previous,
    Map<MobileComponent, bool> values, {
    required bool Function() isCurrent,
  }) => _visibilityRequest(
    connection,
    items,
    isCurrent,
    previous: previous,
    values: Map<MobileComponent, bool>.of(values),
  );

  Future<MobileVisibility> _visibilityRequest(
    Object connection,
    List<MobileComponent> items,
    bool Function() isCurrent, {
    MobileVisibility? previous,
    Map<MobileComponent, bool>? values,
  }) async {
    bool current() => connection == mobileComponentGeneration && isCurrent();
    const stale = NodeException(_invalidResponse);
    if (!current() ||
        items.isEmpty ||
        items.length > MobileComponent._maxItems ||
        items.any((i) => i.generation != items.first.generation) ||
        items.map((i) => (i.plugin, i.id)).toSet().length != items.length ||
        (previous != null &&
            (previous._connection != connection ||
                !listEquals(previous._catalog, items))) ||
        (values != null &&
            (previous == null ||
                values.length != items.length ||
                !items.every(values.containsKey)))) {
      throw stale;
    }
    final catalog = List<MobileComponent>.unmodifiable(items);
    final result = await _request(
      'POST',
      [
        'components',
        'mobile',
        'visibility',
        values == null ? 'read' : 'publish',
      ],
      body: {
        'generation': catalog.first.generation,
        if (values != null) ...{
          'revision': previous!._revision,
          'items': [
            for (final item in catalog)
              {
                'plugin': item.plugin,
                'id': item.id,
                'sha256': item.sha256,
                'visible': values[item],
              },
          ],
        },
      },
      mutation: values != null,
      markForbiddenAsAuthorizationLost: false,
      recoverCookie: false,
      isCurrent: current,
      acceptResponse: (response) =>
          current() &&
          (response.statusCode == HttpStatus.ok ||
              response.statusCode >= HttpStatus.multipleChoices),
      // Node v1 maximum: 64 bounded identities and two revision pins.
      responseLimit: 24 * 1024,
      decode: (raw) => MobileVisibility._decode(raw, connection, catalog),
    );
    if (!current() || !listEquals(catalog, items)) throw stale;
    if (previous != null) {
      final same = result._revision == previous._revision;
      final expected = values ?? previous.values;
      if (same != (values == null) ||
          result.values.length != expected.length ||
          expected.entries.any((e) => result.values[e.key] != e.value)) {
        if (values == null) throw _httpError(HttpStatus.conflict);
        throw stale;
      }
    }
    return result;
  }
}
