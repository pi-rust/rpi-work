part of 'mobile_components.dart';

typedef _Identity = (String, String, String, String);
_Identity _identity(MobileComponent item) =>
    (item.plugin, item.id, item.sha256, item.generation);

enum _ReviewError { unsupported, denied, unknown, failed, changed }

// Allocated only on user entry. No disk storage, polling or optimistic grants.
class _Management {
  final hidden = <_Identity>{};
  List<MobileComponent>? order;
  bool twoColumns = false;
  final reviews =
      <String, ({MobileReviewRequest request, MobileReviewReceipt receipt})>{};
  // Keep the last result per plugin without silently discarding pending IDs.
  static const _limit = 32;
  bool busy = false;
  _ReviewError? error;

  void update(List<MobileComponent> items) {
    order = null;
    twoColumns = false;
    hidden.retainAll(items.map(_identity));
  }

  bool canSubmit(String plugin) =>
      !busy &&
      reviews[plugin]?.receipt.state != MobileReviewState.pending &&
      (reviews.length < _limit ||
          reviews.values.any(
            (r) => r.receipt.state != MobileReviewState.pending,
          ));

  Future<void> send(
    MobileCatalog catalog,
    MobileReviewRequest request, {
    MobileReviewReceipt? previous,
    required bool Function() current,
  }) async {
    if (!current() ||
        busy ||
        (previous == null && !canSubmit(request.plugin)) ||
        (previous != null && reviews[request.plugin]?.receipt != previous)) {
      return;
    }
    final node = catalog._node!;
    final generation = catalog._generation!;
    final items = catalog._items;
    bool valid() => current() && (previous != null || items == catalog._items);
    busy = true;
    error = null;
    catalog._managementChanged(this);
    try {
      final receipt = await (previous == null
          ? node.requestMobileReview(generation, request, isCurrent: valid)
          : node.readMobileReview(generation, previous, isCurrent: valid));
      if (!valid()) return;
      if (previous == null &&
          reviews.values.any((r) => r.receipt.id == receipt.id)) {
        error = _ReviewError.unknown;
        return;
      }
      reviews.remove(request.plugin);
      if (reviews.length >= _limit) {
        reviews.remove(
          reviews.keys.firstWhere(
            (k) => reviews[k]!.receipt.state != MobileReviewState.pending,
          ),
        );
      }
      reviews[request.plugin] = (request: request, receipt: receipt);
    } on NodeException catch (e) {
      if (!valid()) return;
      error = switch (e.status) {
        404 || 405 || 501 => _ReviewError.unsupported,
        401 || 403 => _ReviewError.denied,
        _ =>
          previous == null && (e.outcomeUnknown || e.status == null)
              ? _ReviewError.unknown
              : _ReviewError.failed,
      };
    } finally {
      busy = false;
      if (catalog._management == this) {
        if (current() && !valid()) error = _ReviewError.changed;
        catalog._managementChanged(this);
      }
    }
  }
}

String _operation(
  BuildContext context,
  MobileReviewOperation operation,
) => switch (operation) {
  MobileReviewOperation.install => context.tr('申请安装', 'Request installation'),
  MobileReviewOperation.remove => context.tr('申请卸载', 'Request removal'),
  MobileReviewOperation.grants => context.tr('申请缩小授权', 'Request fewer grants'),
};

class _ManagementPage extends StatefulWidget {
  const _ManagementPage({
    required this.catalog,
    required this.management,
    required this.current,
  });
  final MobileCatalog catalog;
  final _Management? management;
  final bool Function() current;

  @override
  State<_ManagementPage> createState() => _ManagementPageState();
}

enum _SyncAction { publish, apply }

enum _SyncResult {
  published,
  applied,
  conflict,
  unsupported,
  denied,
  unknown,
  failed,
}

class _ManagementPageState extends State<_ManagementPage> {
  bool _syncing = false;
  _SyncResult? _syncResult;
  List<MobileComponent>? _syncItems;

  final _plugin = TextEditingController();
  final _scroll = ScrollController();
  final _revoke = <MobileComponent>{};
  MobileCatalog get catalog => widget.catalog;
  _Management get management => widget.management!;

  @override
  void dispose() {
    _scroll.dispose();
    _plugin.dispose();
    super.dispose();
  }

  void _preferences() {
    final items = catalog._items;
    bool current() =>
        mounted &&
        widget.current() &&
        catalog._tracked &&
        items == catalog._items &&
        items.isNotEmpty;
    if (!current()) return;
    Navigator.of(context).push<void>(
      MaterialPageRoute(
        builder: (_) => _PreferencesPage(catalog: catalog, current: current),
      ),
    );
  }

  Future<void> _sync() async {
    final items = catalog._items;
    final request = catalog._request;
    final route = ModalRoute.of(context);
    bool live() =>
        mounted &&
        widget.current() &&
        items == catalog._items &&
        request == catalog._request &&
        route?.isActive == true;
    if (_syncing || !live() || items.isEmpty) return;
    final node = catalog._node!;
    final connection = catalog._generation!;
    final local = {for (final item in items) item: catalog._visible(item)};
    final selected = <MobileComponent>{};
    var publishing = false;
    setState(() {
      _syncing = true;
      _syncResult = null;
      _syncItems = items;
    });
    try {
      final snapshot = await node.readMobileVisibility(
        connection,
        items,
        isCurrent: live,
      );
      if (!mounted || !live() || route?.isCurrent != true) return;
      final action = await showDialog<_SyncAction>(
        context: context,
        builder: (context) => ListenableBuilder(
          listenable: catalog,
          builder: (context, _) => !live()
              ? AlertDialog(content: Text(_unavailable(context)))
              : StatefulBuilder(
                  builder: (context, refresh) {
                    final tr = context.tr;
                    String label(bool visible) =>
                        visible ? tr('显示', 'Visible') : tr('隐藏', 'Hidden');
                    final differences = snapshot.values.entries.where(
                      (e) => local[e.key] != e.value,
                    );
                    return AlertDialog(
                      scrollable: true,
                      title: Text(tr('同步插件可见性', 'Sync plugin visibility')),
                      content: Column(
                        crossAxisAlignment: CrossAxisAlignment.start,
                        children: [
                          if (snapshot.values.isEmpty)
                            Text(tr('节点暂无快照。', 'No snapshot on this node.'))
                          else if (differences.isEmpty)
                            Text(
                              tr('本机与节点一致。', 'This device matches the node.'),
                            )
                          else ...[
                            Text(
                              tr(
                                '本机 → 节点。勾选要在本机应用的差异。',
                                'Device → node. Select changes to apply locally.',
                              ),
                            ),
                            for (final e in differences)
                              CheckboxListTile(
                                contentPadding: EdgeInsets.zero,
                                title: Text('${e.key.plugin} / ${e.key.id}'),
                                subtitle: Text(
                                  '${label(local[e.key]!)} → ${label(e.value)}',
                                ),
                                value: selected.contains(e.key),
                                onChanged: (value) => refresh(() {
                                  if (value == true) {
                                    selected.add(e.key);
                                  } else {
                                    selected.remove(e.key);
                                  }
                                }),
                              ),
                          ],
                          Text(
                            tr(
                              '上传会用本机全部已授权项的显示或隐藏状态替换节点内存快照。其他已授权的节点所有者可读取。',
                              'Uploading replaces the in-memory snapshot with visibility for all granted items on this device. Other authorized node owners can read it.',
                            ),
                          ),
                        ],
                      ),
                      actions: [
                        TextButton(
                          onPressed: () => Navigator.pop(context),
                          child: Text(tr('取消', 'Cancel')),
                        ),
                        TextButton(
                          onPressed: selected.isEmpty
                              ? () =>
                                    Navigator.pop(context, _SyncAction.publish)
                              : null,
                          child: Text(
                            tr(
                              '确认上传全部可见性',
                              'Upload all visibility preferences',
                            ),
                          ),
                        ),
                        FilledButton(
                          onPressed: selected.isNotEmpty
                              ? () => Navigator.pop(context, _SyncAction.apply)
                              : null,
                          child: Text(
                            tr('核对并应用所选', 'Recheck and apply selected'),
                          ),
                        ),
                      ],
                    );
                  },
                ),
        ),
      );
      if (!live() || action == null) return;
      if (action == _SyncAction.publish) {
        publishing = true;
        await node.publishMobileVisibility(
          connection,
          items,
          snapshot,
          local,
          isCurrent: live,
        );
        if (live()) _syncResult = _SyncResult.published;
      } else {
        await node.readMobileVisibility(
          connection,
          items,
          previous: snapshot,
          isCurrent: live,
        );
        if (!live()) return;
        catalog._applyDisplay({
          for (final item in selected) item: snapshot.values[item]!,
        });
        _syncResult = _SyncResult.applied;
      }
    } on NodeException catch (error) {
      if (!live()) return;
      _syncResult = switch (error.status) {
        404 || 405 || 501 => _SyncResult.unsupported,
        401 || 403 => _SyncResult.denied,
        409 => _SyncResult.conflict,
        _ =>
          publishing && (error.outcomeUnknown || error.status == null)
              ? _SyncResult.unknown
              : _SyncResult.failed,
      };
    } finally {
      if (mounted) setState(() => _syncing = false);
    }
  }

  String _syncMessage(BuildContext context, _SyncResult result) {
    final tr = context.tr;
    return switch (result) {
      _SyncResult.published => tr('已上传可见性快照。', 'Visibility snapshot uploaded.'),
      _SyncResult.applied => tr(
        '已在本机应用所选差异。',
        'Selected changes applied locally.',
      ),
      _SyncResult.conflict => tr(
        '快照或授权已变化，请重新读取。',
        'Snapshot or access changed. Read again.',
      ),
      _SyncResult.unsupported => tr(
        '此节点不支持可见性同步。',
        'This node does not support visibility sync.',
      ),
      _SyncResult.denied => tr('没有节点所有者权限。', 'Node owner access required.'),
      _SyncResult.unknown => tr(
        '上传结果未知，请手动读取快照核对。',
        'Upload outcome unknown. Read the snapshot to check.',
      ),
      _SyncResult.failed => tr(
        '无法核对可见性快照。',
        'Could not verify the visibility snapshot.',
      ),
    };
  }

  Future<void> _confirm(
    MobileReviewRequest request,
    List<MobileComponent> entries,
  ) async {
    final items = catalog._items;
    final current = widget.current;
    bool valid() =>
        current() && items == catalog._items && entries.every(items.contains);
    if (!valid() || !management.canSubmit(request.plugin)) return;
    final accepted = await showDialog<bool>(
      context: context,
      builder: (context) => ListenableBuilder(
        listenable: catalog,
        builder: (context, _) => !valid()
            ? AlertDialog(content: Text(_unavailable(context)))
            : AlertDialog(
                scrollable: true,
                title: Text(_operation(context, request.operation)),
                content: Column(
                  crossAxisAlignment: CrossAxisAlignment.start,
                  children: [
                    Text(request.plugin),
                    if (entries.isNotEmpty)
                      Text('SHA-256\n${entries.first.sha256}'),
                    for (final item in entries)
                      Text(
                        '${request.items.contains(item.id) ? context.tr('保留', 'Keep') : context.tr('撤销', 'Revoke')} · ${item.id}',
                      ),
                    Text(
                      context.tr(
                        '提交后等待节点所有者在本机审核。',
                        'The node owner must review this on the node.',
                      ),
                    ),
                  ],
                ),
                actions: [
                  TextButton(
                    onPressed: () => Navigator.pop(context, false),
                    child: Text(context.tr('取消', 'Cancel')),
                  ),
                  FilledButton(
                    onPressed: () => Navigator.pop(context, true),
                    child: Text(context.tr('提交审核', 'Submit for review')),
                  ),
                ],
              ),
      ),
    );
    if (accepted != true || !mounted || !valid()) return;
    FocusScope.of(context).unfocus();
    if (_scroll.hasClients) _scroll.jumpTo(0);
    await management.send(catalog, request, current: current);
  }

  @override
  Widget build(BuildContext context) => Scaffold(
    appBar: AppBar(title: Text(context.tr('管理移动插件', 'Manage mobile plugins'))),
    body: SafeArea(
      child: ListenableBuilder(
        listenable: catalog,
        builder: (context, _) {
          if (!widget.current()) {
            return Padding(
              padding: const EdgeInsets.all(16),
              child: Text(
                widget.management == null
                    ? context.tr(
                        '清单不可用。请检查节点版本、连接与授权后重新打开。',
                        'Catalog unavailable. Check the node version, connection and access, then reopen.',
                      )
                    : _unavailable(context),
              ),
            );
          }
          final groups = <String, List<MobileComponent>>{};
          for (final item in catalog._ordered) {
            (groups[item.plugin] ??= []).add(item);
          }
          _revoke.retainAll(catalog._items);
          final tr = context.tr;
          final plugin = _plugin.text;
          final valid = MobileReviewRequest.validPlugin(plugin);
          return SingleChildScrollView(
            controller: _scroll,
            padding: const EdgeInsets.all(16),
            child: Column(
              crossAxisAlignment: CrossAxisAlignment.stretch,
              children: [
                Text(
                  tr(
                    '隐藏只影响本机本次连接。更改节点需所有者在节点上确认。',
                    'Hiding applies only to this connection on this device. Node changes need local owner approval.',
                  ),
                ),
                if (groups.isNotEmpty) ...[
                  OutlinedButton(
                    onPressed: _syncing || management.busy ? null : _sync,
                    child: Text(tr('读取节点可见性', 'Read node visibility')),
                  ),
                  if (catalog._tracked)
                    OutlinedButton(
                      onPressed: _syncing || management.busy
                          ? null
                          : _preferences,
                      child: Text(_preferencesTitle(context)),
                    ),
                  if (_syncItems == catalog._items && _syncResult != null)
                    Text(_syncMessage(context, _syncResult!)),
                ],
                TextField(
                  controller: _plugin,
                  autocorrect: false,
                  enableSuggestions: false,
                  decoration: InputDecoration(
                    labelText: tr('插件 ID', 'Plugin ID'),
                    errorText: plugin.isNotEmpty && !valid
                        ? tr(
                            '请输入有效的插件 ID，不能使用网址或路径。',
                            'Enter a plugin ID without a URL or path.',
                          )
                        : null,
                    errorMaxLines: 3,
                  ),
                  onChanged: (_) => setState(() {}),
                ),
                OutlinedButton(
                  onPressed:
                      valid &&
                          management.canSubmit(plugin) &&
                          !groups.containsKey(plugin)
                      ? () => _confirm(
                          MobileReviewRequest.install(plugin),
                          const [],
                        )
                      : null,
                  child: Text(
                    _operation(context, MobileReviewOperation.install),
                  ),
                ),
                if (management.busy) const LinearProgressIndicator(),
                if (management.error case final error?)
                  Semantics(
                    liveRegion: true,
                    child: Text(switch (error) {
                      _ReviewError.unsupported => tr(
                        '节点不支持审核或收据已失效。请联系节点所有者。',
                        'Reviews are unsupported or the receipt is unavailable. Contact the node owner.',
                      ),
                      _ReviewError.denied => tr(
                        '节点拒绝了请求，请检查授权。',
                        'Request denied. Check access.',
                      ),
                      _ReviewError.unknown || _ReviewError.changed => tr(
                        '无法确认审核结果，请先向节点所有者核实，避免重复提交。',
                        'Review outcome unknown. Check with the node owner before submitting again.',
                      ),
                      _ReviewError.failed => tr(
                        '审核请求失败，请检查节点状态。',
                        'Review request failed. Check the node.',
                      ),
                    }),
                  ),
                for (final review
                    in management.reviews.values.toList().reversed)
                  ListTile(
                    contentPadding: EdgeInsets.zero,
                    title: Text(
                      '${_operation(context, review.request.operation)} · ${review.request.plugin}\n${review.receipt.id}',
                    ),
                    subtitle: Text(switch (review.receipt.state) {
                      MobileReviewState.pending => tr(
                        '等待所有者审核',
                        'Pending owner review',
                      ),
                      MobileReviewState.approved => tr(
                        '审核通过，以节点清单为准',
                        'Approved. Check the node catalog.',
                      ),
                      MobileReviewState.rejected => tr('已拒绝', 'Rejected'),
                      MobileReviewState.expired => tr('已过期', 'Expired'),
                    }),
                    trailing: review.receipt.state != MobileReviewState.pending
                        ? null
                        : IconButton(
                            tooltip: tr('刷新收据', 'Refresh receipt'),
                            icon: const Icon(Icons.refresh),
                            onPressed: management.busy
                                ? null
                                : () => management.send(
                                    catalog,
                                    review.request,
                                    previous: review.receipt,
                                    current: widget.current,
                                  ),
                          ),
                  ),
                const Divider(),
                Text(
                  tr('节点已授权条目', 'Granted by the node'),
                  style: Theme.of(context).textTheme.titleMedium,
                ),
                if (groups.isEmpty) Text(tr('暂无已授权条目', 'No granted items')),
                for (final entries in groups.values) _package(context, entries),
              ],
            ),
          );
        },
      ),
    ),
  );

  Widget _package(BuildContext context, List<MobileComponent> entries) {
    final first = entries.first;
    final tr = context.tr;
    final allowed =
        management.canSubmit(first.plugin) &&
        entries.every(
          (i) => i.sha256 == first.sha256 && i.generation == first.generation,
        );
    final keep = [
      for (final item in entries)
        if (!_revoke.contains(item)) item.id,
    ];
    return Card(
      child: Padding(
        padding: const EdgeInsets.all(12),
        child: Column(
          crossAxisAlignment: CrossAxisAlignment.stretch,
          children: [
            Text(first.plugin, style: Theme.of(context).textTheme.titleMedium),
            Text(
              'SHA-256\n${first.sha256}',
              style: Theme.of(context).textTheme.bodySmall,
            ),
            for (final item in entries) ...[
              const Divider(),
              Text(item.title, style: Theme.of(context).textTheme.titleSmall),
              Text('node.mobile.${item.id}'),
              Text(
                '${_label(context, item.slot)} · ${switch (item.operation) {
                  MobileOperation.show => tr('展示内容', 'Display content'),
                  MobileOperation.context => tr('确认后追加到草稿', 'Append to draft after confirmation'),
                  MobileOperation.health => tr('查看安装状态', 'Read installation status'),
                }}',
              ),
              Wrap(
                children: [
                  if (catalog._visible(item))
                    TextButton(
                      onPressed: catalog.action(context, [
                        item,
                      ], current: widget.current),
                      child: Text(tr('查看内容', 'View content')),
                    ),
                  TextButton(
                    onPressed: () =>
                        catalog._setVisible(item, !catalog._visible(item)),
                    child: Text(
                      catalog._visible(item)
                          ? tr('在本机隐藏', 'Hide locally')
                          : tr('已隐藏 · 恢复显示', 'Hidden · Restore'),
                    ),
                  ),
                ],
              ),
              CheckboxListTile(
                contentPadding: EdgeInsets.zero,
                title: Text(tr('申请撤销此项授权', 'Request revocation')),
                value: _revoke.contains(item),
                onChanged: allowed
                    ? (value) => setState(() {
                        if (value == true) {
                          _revoke.add(item);
                        } else {
                          _revoke.remove(item);
                        }
                      })
                    : null,
              ),
            ],
            OutlinedButton(
              onPressed: allowed && keep.length < entries.length
                  ? () => _confirm(
                      MobileReviewRequest.pinned(entries, keep: keep),
                      entries,
                    )
                  : null,
              child: Text(_operation(context, MobileReviewOperation.grants)),
            ),
            TextButton(
              onPressed: allowed
                  ? () => _confirm(MobileReviewRequest.pinned(entries), entries)
                  : null,
              child: Text(_operation(context, MobileReviewOperation.remove)),
            ),
          ],
        ),
      ),
    );
  }
}
