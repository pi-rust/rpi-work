part of 'mobile_components.dart';

String _preferencesTitle(BuildContext context) =>
    context.tr('插件显示偏好', 'Plugin display preferences');

String _visibilityLabel(BuildContext context, bool visible) =>
    visible ? context.tr('显示', 'Visible') : context.tr('隐藏', 'Hidden');

String _layoutLabel(BuildContext context, bool twoColumns) => twoColumns
    ? context.tr('双列', 'Two columns')
    : context.tr('单列', 'One column');

// Allow variable height rows and fall back to a list on narrow sheets.
class _DisplayGrid extends StatelessWidget {
  const _DisplayGrid({required this.twoColumns, required this.children});
  final bool twoColumns;
  final List<Widget> children;
  static const _minColumnWidth = 240.0;

  @override
  Widget build(BuildContext context) => LayoutBuilder(
    builder: (context, constraints) {
      if (!twoColumns ||
          children.length < 2 ||
          constraints.maxWidth < 2 * _minColumnWidth) {
        return Column(
          mainAxisSize: MainAxisSize.min,
          crossAxisAlignment: CrossAxisAlignment.stretch,
          children: children,
        );
      }
      return Wrap(
        children: [
          for (final child in children)
            SizedBox(width: constraints.maxWidth / 2, child: child),
        ],
      );
    },
  );
}

// Only identities from the live node catalog can enter this format. Array
// order gives relative rank without revealing positions of excluded entries.
class _DisplaySelection {
  const _DisplaySelection(this.visibility, this.twoColumns);
  final Map<MobileComponent, bool> visibility;
  final bool? twoColumns;

  // v1 fits 64 catalog rows with two 96-byte IDs and a SHA-256 each.
  static const _maxBytes = 24 * 1024;
  static const _prefix = 'workrpi-display/1';

  String encode() {
    final data = {
      'generation': visibility.keys.first.generation,
      if (twoColumns != null) 'twoColumns': twoColumns,
      'items': [
        for (final e in visibility.entries)
          {
            'plugin': e.key.plugin,
            'id': e.key.id,
            'sha256': e.key.sha256,
            'visible': e.value,
          },
      ],
    };
    final payload = jsonEncode(data);
    // Corruption check only. The clipboard never establishes authorization.
    return '$_prefix\n${sha256.convert(utf8.encode(payload))}\n$payload';
  }

  static _DisplaySelection decode(String? raw, List<MobileComponent> live) {
    const invalid = FormatException();
    if (raw == null ||
        raw.length > _maxBytes ||
        !raw.startsWith('$_prefix\n') ||
        utf8.encode(raw).length > _maxBytes) {
      throw invalid;
    }
    final lines = raw.split('\n');
    if (lines.length != 3) throw invalid;
    final data = jsonDecode(lines.last);
    if (data is! Json || data['items'] is! List) throw invalid;
    final rows = data['items'] as List;
    final columns = data['twoColumns'];
    if (rows.isEmpty ||
        rows.length > live.length ||
        (columns != null && columns is! bool)) {
      throw invalid;
    }
    final selected = <MobileComponent, bool>{};
    for (final row in rows) {
      if (row is! Json || row['visible'] is! bool) throw invalid;
      final item = live
          .where(
            (i) =>
                i.plugin == row['plugin'] &&
                i.id == row['id'] &&
                i.sha256 == row['sha256'] &&
                i.generation == data['generation'],
          )
          .firstOrNull;
      if (item == null || selected.containsKey(item)) throw invalid;
      selected[item] = row['visible'] as bool;
    }
    final result = _DisplaySelection(selected, columns as bool?);
    // Require the exact canonical encoding, rejecting duplicate or extra keys,
    // explicit nulls, unknown versions and mismatched checksums as a whole.
    if (raw != result.encode()) throw invalid;
    return result;
  }

  void apply(MobileCatalog catalog) {
    final remaining = visibility.keys.iterator;
    final order = catalog._ordered.toList();
    for (var i = 0; i < order.length; i++) {
      if (visibility.containsKey(order[i]) && remaining.moveNext()) {
        order[i] = remaining.current;
      }
    }
    catalog._applyDisplay(visibility, order: order, twoColumns: twoColumns);
  }
}

enum _TransferResult { copied, applied, invalid, unavailable }

class _PreferencesPage extends StatefulWidget {
  const _PreferencesPage({required this.catalog, required this.current});
  final MobileCatalog catalog;
  final bool Function() current;

  @override
  State<_PreferencesPage> createState() => _PreferencesPageState();
}

class _PreferencesPageState extends State<_PreferencesPage> {
  MobileCatalog get catalog => widget.catalog;
  bool _busy = false;
  _TransferResult? _result;

  Future<void> _transfer({required bool importing}) async {
    final request = catalog._request;
    final route = ModalRoute.of(context);
    bool current() =>
        mounted &&
        widget.current() &&
        request == catalog._request &&
        route?.isActive == true;
    if (_busy || !current() || route?.isCurrent != true) return;
    setState(() {
      _busy = true;
      _result = null;
    });
    try {
      final _DisplaySelection proposal;
      if (importing) {
        final clipboard = await Clipboard.getData(Clipboard.kTextPlain);
        if (!current() || route?.isCurrent != true) return;
        proposal = _DisplaySelection.decode(clipboard?.text, catalog._items);
      } else {
        proposal = _DisplaySelection({
          for (final item in catalog._ordered) item: catalog._visible(item),
        }, catalog._management!.twoColumns);
      }
      if (!mounted || !current()) return;
      final selected = <MobileComponent>{};
      var layout = false;
      final confirmed = await showDialog<bool>(
        context: context,
        builder: (context) => ListenableBuilder(
          listenable: catalog,
          builder: (context, _) => !current()
              ? AlertDialog(content: Text(_unavailable(context)))
              : StatefulBuilder(
                  builder: (context, refresh) {
                    final tr = context.tr;
                    final rows = proposal.visibility.entries;
                    return AlertDialog(
                      scrollable: true,
                      title: Text(
                        importing
                            ? tr('预览导入', 'Preview import')
                            : tr('预览导出', 'Preview export'),
                      ),
                      content: Column(
                        crossAxisAlignment: CrossAxisAlignment.start,
                        children: [
                          Text(
                            importing
                                ? tr(
                                    '仅替换所选项的可见性和相对顺序。请核对来源和摘要。',
                                    'Check the source and digests. Only selected entries change visibility and relative order.',
                                  )
                                : tr(
                                    '仅复制所选项的标识、摘要、目录代次、可见性和相对顺序。其他应用可能读取剪贴板。',
                                    'Copy IDs, digests, catalog generation, visibility and relative order for selected entries only. Other apps may read the clipboard.',
                                  ),
                          ),
                          if (proposal.twoColumns case final columns?)
                            CheckboxListTile(
                              contentPadding: EdgeInsets.zero,
                              title: Text(
                                '${tr('包含布局', 'Include layout')} · ${_layoutLabel(context, columns)}',
                              ),
                              value: layout,
                              onChanged: (v) =>
                                  refresh(() => layout = v == true),
                            ),
                          for (final (i, e) in rows.indexed)
                            CheckboxListTile(
                              contentPadding: EdgeInsets.zero,
                              title: Text(
                                '${i + 1}. ${e.key.plugin} / ${e.key.id}',
                              ),
                              subtitle: Text(
                                '${_visibilityLabel(context, e.value)}\nSHA-256 ${e.key.sha256}',
                              ),
                              value: selected.contains(e.key),
                              onChanged: (v) => refresh(() {
                                if (v == true) {
                                  selected.add(e.key);
                                } else {
                                  selected.remove(e.key);
                                }
                              }),
                            ),
                        ],
                      ),
                      actions: [
                        TextButton(
                          onPressed: () => Navigator.pop(context),
                          child: Text(tr('取消', 'Cancel')),
                        ),
                        FilledButton(
                          onPressed: selected.isEmpty
                              ? null
                              : () => Navigator.pop(context, true),
                          child: Text(
                            importing
                                ? tr('确认应用所选', 'Apply selected')
                                : tr('确认复制所选', 'Copy selected'),
                          ),
                        ),
                      ],
                    );
                  },
                ),
        ),
      );
      if (confirmed != true || !current() || route?.isCurrent != true) return;
      final selection = _DisplaySelection({
        for (final e in proposal.visibility.entries)
          if (selected.contains(e.key)) e.key: e.value,
      }, layout ? proposal.twoColumns : null);
      if (importing) {
        selection.apply(catalog);
        _result = _TransferResult.applied;
      } else {
        await Clipboard.setData(ClipboardData(text: selection.encode()));
        if (current()) _result = _TransferResult.copied;
      }
    } on FormatException {
      if (current()) _result = _TransferResult.invalid;
    } on Exception {
      if (current()) _result = _TransferResult.unavailable;
    } finally {
      if (mounted) setState(() => _busy = false);
    }
  }

  void _move(List<MobileComponent> items, int from, int to) {
    if (_busy || !widget.current() || items != catalog._ordered) return;
    final order = items.toList();
    order.insert(to, order.removeAt(from));
    catalog._applyDisplay({}, order: order);
  }

  @override
  Widget build(BuildContext context) => Scaffold(
    appBar: AppBar(title: Text(_preferencesTitle(context))),
    body: SafeArea(
      child: ListenableBuilder(
        listenable: catalog,
        builder: (context, _) {
          if (!widget.current()) {
            return Center(child: Text(_unavailable(context)));
          }
          final tr = context.tr;
          final order = catalog._ordered;
          final columns = catalog._management!.twoColumns;
          return SingleChildScrollView(
            padding: const EdgeInsets.all(16),
            child: Column(
              crossAxisAlignment: CrossAxisAlignment.stretch,
              children: [
                SwitchListTile(
                  title: Text(
                    tr('宽度足够时使用双列', 'Use two columns when space allows'),
                  ),
                  subtitle: Text(
                    tr(
                      '仅本次连接有效。排序也适用于各入口内的插件列表。',
                      'For this connection only. Order also applies within each plugin menu.',
                    ),
                  ),
                  value: columns,
                  onChanged: _busy
                      ? null
                      : (value) {
                          if (widget.current()) {
                            catalog._applyDisplay({}, twoColumns: value);
                          }
                        },
                ),
                Wrap(
                  children: [
                    TextButton.icon(
                      icon: const Icon(Icons.copy),
                      label: Text(tr('导出到剪贴板', 'Export to clipboard')),
                      onPressed: _busy
                          ? null
                          : () => _transfer(importing: false),
                    ),
                    TextButton.icon(
                      icon: const Icon(Icons.paste),
                      label: Text(tr('从剪贴板导入', 'Import from clipboard')),
                      onPressed: _busy
                          ? null
                          : () => _transfer(importing: true),
                    ),
                    if (workUsesWideLayout(context) &&
                        _comparable(catalog).length >= 2)
                      TextButton.icon(
                        icon: const Icon(Icons.view_week_outlined),
                        label: Text(_compareTitle(context)),
                        onPressed: _busy
                            ? null
                            : () => _compare(context, catalog, widget.current),
                      ),
                  ],
                ),
                if (_result case final result?)
                  Semantics(
                    liveRegion: true,
                    child: Text(switch (result) {
                      _TransferResult.copied => tr(
                        '已复制所选偏好。',
                        'Selected preferences copied.',
                      ),
                      _TransferResult.applied => tr(
                        '已应用所选偏好。',
                        'Selected preferences applied.',
                      ),
                      _TransferResult.invalid => tr(
                        '偏好无效或与当前授权目录不匹配。',
                        'Invalid preferences or no match in the current granted catalog.',
                      ),
                      _TransferResult.unavailable => tr(
                        '无法访问剪贴板。',
                        'Clipboard unavailable.',
                      ),
                    }),
                  ),
                _DisplayGrid(
                  twoColumns: columns,
                  children: [
                    for (final (i, item) in order.indexed)
                      Card(
                        child: Padding(
                          padding: const EdgeInsets.all(12),
                          child: Column(
                            crossAxisAlignment: CrossAxisAlignment.start,
                            children: [
                              Text(
                                '${i + 1}. ${item.title}',
                                style: Theme.of(context).textTheme.titleMedium,
                              ),
                              Text('${item.plugin} / ${item.id}'),
                              Text(
                                '${_label(context, item.slot)} · ${_visibilityLabel(context, catalog._visible(item))}',
                              ),
                              Wrap(
                                children: [
                                  IconButton(
                                    tooltip: tr('前移', 'Move earlier'),
                                    icon: const Icon(Icons.arrow_upward),
                                    onPressed: _busy || i == 0
                                        ? null
                                        : () => _move(order, i, i - 1),
                                  ),
                                  IconButton(
                                    tooltip: tr('后移', 'Move later'),
                                    icon: const Icon(Icons.arrow_downward),
                                    onPressed: _busy || i == order.length - 1
                                        ? null
                                        : () => _move(order, i, i + 1),
                                  ),
                                ],
                              ),
                            ],
                          ),
                        ),
                      ),
                  ],
                ),
              ],
            ),
          );
        },
      ),
    ),
  );
}

String _compareTitle(BuildContext context) =>
    context.tr('并排查看插件', 'View plugins side by side');

List<MobileComponent> _comparable(MobileCatalog catalog) => [
  for (final item in catalog._ordered)
    if (item.operation == MobileOperation.show && catalog._visible(item)) item,
];

void _compare(
  BuildContext context,
  MobileCatalog catalog,
  bool Function() current,
) {
  final request = catalog._request;
  bool live() => current() && request == catalog._request;
  if (!live() || !workUsesWideLayout(context)) return;
  final entries = _comparable(catalog);
  if (entries.length < 2) return;
  Navigator.of(context).push<void>(
    MaterialPageRoute(
      builder: (context) => Scaffold(
        appBar: AppBar(title: Text(_compareTitle(context))),
        body: SafeArea(
          child: ListenableBuilder(
            listenable: catalog,
            builder: (context, _) {
              // Remove both pane states, including any pending confirmation.
              if (!live()) return Center(child: Text(_unavailable(context)));
              if (!workUsesWideLayout(context)) {
                return Center(
                  child: Text(
                    context.tr(
                      '请加宽窗口后重新选择。',
                      'Widen the window to select again.',
                    ),
                  ),
                );
              }
              return _Comparison(
                catalog: catalog,
                entries: entries,
                current: live,
              );
            },
          ),
        ),
      ),
    ),
  );
}

class _Comparison extends StatefulWidget {
  const _Comparison({
    required this.catalog,
    required this.entries,
    required this.current,
  });
  final MobileCatalog catalog;
  final List<MobileComponent> entries;
  final bool Function() current;

  @override
  State<_Comparison> createState() => _ComparisonState();
}

class _ComparisonState extends State<_Comparison> {
  final _chosen = List<MobileComponent?>.filled(2, null);

  @override
  Widget build(BuildContext context) => Row(
    children: [
      for (final side in [0, 1]) ...[
        if (side == 1) const VerticalDivider(),
        Expanded(
          child: SingleChildScrollView(
            primary: false,
            padding: const EdgeInsets.all(16),
            child: Column(
              crossAxisAlignment: CrossAxisAlignment.stretch,
              children: [
                Text(
                  side == 0
                      ? context.tr('左侧面板', 'Left panel')
                      : context.tr('右侧面板', 'Right panel'),
                  style: Theme.of(context).textTheme.titleMedium,
                ),
                if (_chosen[side] case final item?)
                  _ReadOnlyPane(
                    key: ObjectKey(item),
                    catalog: widget.catalog,
                    item: item,
                    current: () =>
                        mounted && widget.current() && _chosen[side] == item,
                    close: () => setState(() => _chosen[side] = null),
                  )
                else
                  for (final item in widget.entries)
                    if (!_chosen.contains(item))
                      WorkPanelAction(
                        icon: Icons.visibility_outlined,
                        label: item.title,
                        description: '${item.plugin} / ${item.id}',
                        onPressed: () {
                          if (widget.current() &&
                              _chosen[side] == null &&
                              !_chosen.contains(item)) {
                            setState(() => _chosen[side] = item);
                          }
                        },
                      ),
              ],
            ),
          ),
        ),
      ],
    ],
  );
}

class _ReadOnlyPane extends StatefulWidget {
  const _ReadOnlyPane({
    super.key,
    required this.catalog,
    required this.item,
    required this.current,
    required this.close,
  });
  final MobileCatalog catalog;
  final MobileComponent item;
  final bool Function() current;
  final VoidCallback close;

  @override
  State<_ReadOnlyPane> createState() => _ReadOnlyPaneState();
}

class _ReadOnlyPaneState extends State<_ReadOnlyPane> {
  bool _busy = false;
  bool _unsupported = false;
  String? _text;
  MobileView? _view;

  Future<void> _read() async {
    final catalog = widget.catalog;
    final item = widget.item;
    final route = ModalRoute.of(context);
    bool live() =>
        mounted &&
        widget.current() &&
        route?.isCurrent == true &&
        catalog._tracked &&
        catalog._items.contains(item) &&
        item.operation == MobileOperation.show &&
        catalog._visible(item);
    if (_busy || !live()) return;
    setState(() => _busy = true);
    try {
      final reply = await catalog._node!.invokeMobileComponent(
        catalog._generation!,
        item,
        isCurrent: live,
      );
      if (!live()) return;
      final view = MobileView.decode(item, reply);
      // Reject entire forms and projected task controls before mounting the
      // native renderer. No settings, notifications or editor state is shared.
      if (view != null &&
          (view.blocks.any((b) => b is MobileField) ||
              item.offersTaskBoard(view) ||
              MobileTaskAccess.resolve(
                    item,
                    view,
                    catalog.items(MobileSlot.settings),
                  ) !=
                  null)) {
        throw const FormatException();
      }
      _text = reply;
      _view = view;
    } on FormatException {
      if (live()) _unsupported = true;
    } on NodeException {
      if (live()) catalog.clear();
    } finally {
      if (mounted) setState(() => _busy = false);
    }
  }

  @override
  Widget build(BuildContext context) {
    final item = widget.item;
    if (!widget.current()) return Text(_unavailable(context));
    return Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      children: [
        Text(item.title, style: Theme.of(context).textTheme.titleLarge),
        Text('${item.plugin} / ${item.id} · ${_label(context, item.slot)}'),
        TextButton(
          onPressed: widget.close,
          child: Text(context.tr('重新选择', 'Choose another')),
        ),
        if (_busy)
          const LinearProgressIndicator()
        else if (_unsupported)
          Text(
            context.tr(
              '仅支持只读内容，无法展示此项。',
              'Only read-only content is supported. This item cannot be displayed.',
            ),
          )
        else if (_view case final view?)
          _NativeView(
            view: view,
            item: item,
            catalog: widget.catalog,
            current: widget.current,
            recheck: () async => false,
            saved: null,
            save: (_) {},
          )
        else if (_text case final text?)
          Text(text)
        else ...[
          Text('SHA-256\n${item.sha256}'),
          FilledButton(
            onPressed: _read,
            child: Text(context.tr('确认只读查看', 'Confirm read-only view')),
          ),
        ],
      ],
    );
  }
}
