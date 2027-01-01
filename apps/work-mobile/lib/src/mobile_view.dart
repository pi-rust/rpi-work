part of 'mobile_components.dart';

// Only the panel owns unconfirmed edits. The recheck callback accepts no data.
class _NativeView extends StatefulWidget {
  const _NativeView({
    required this.view,
    required this.item,
    required this.catalog,
    required this.current,
    required this.recheck,
    required this.saved,
    required this.save,
  });
  final MobileView view;
  final MobileComponent item;
  final MobileCatalog catalog;
  final bool Function() current;
  final Future<bool> Function() recheck;
  final Map<String, Object>? saved;
  final ValueChanged<Map<String, Object>> save;

  @override
  State<_NativeView> createState() => _NativeViewState();
}

class _NativeViewState extends State<_NativeView> {
  final _form = GlobalKey<FormState>();
  late final _values = {
    for (final field in widget.view.blocks.whereType<MobileField>())
      field.label: widget.saved?[field.label] ?? field.initial,
  };
  bool _pending = false;
  late bool _confirmed = widget.saved != null;

  void _change(String key, Object value) {
    setState(() {
      _confirmed = false;
      _values[key] = value;
    });
  }

  String _display(BuildContext context, Object value) => switch (value) {
    true => context.tr('是', 'Yes'),
    false => context.tr('否', 'No'),
    _ => value.toString(),
  };

  Future<void> _confirm() async {
    if (_pending || !widget.current() || !_form.currentState!.validate()) {
      return;
    }
    FocusScope.of(context).unfocus();
    setState(() => _pending = true);
    final values = Map<String, Object>.unmodifiable({
      ..._values,
      for (final field in widget.view.blocks.whereType<MobileConfirmation>())
        field.label: true,
    });
    final catalog = widget.catalog;
    final accepted = await showDialog<bool>(
      context: context,
      useRootNavigator: false,
      builder: (context) => ListenableBuilder(
        listenable: catalog,
        builder: (context, _) {
          final valid = mounted && widget.current();
          return AlertDialog(
            scrollable: true,
            title: Text(context.tr('确认本机内容', 'Confirm on this device')),
            content: valid
                ? Column(
                    crossAxisAlignment: CrossAxisAlignment.start,
                    children: [
                      Text(widget.item.plugin),
                      for (final entry in values.entries)
                        ListTile(
                          contentPadding: EdgeInsets.zero,
                          title: Text(entry.key),
                          subtitle: Text(_display(context, entry.value)),
                        ),
                      Text(
                        context.tr(
                          '仅在本机临时保留。此操作不会授予权限。',
                          'Temporary on this device. This grants no permissions.',
                        ),
                      ),
                    ],
                  )
                : Text(_unavailable(context)),
            actions: [
              TextButton(
                onPressed: () => Navigator.pop(context, false),
                child: Text(context.tr('取消', 'Cancel')),
              ),
              if (valid)
                FilledButton(
                  onPressed: () => Navigator.pop(context, true),
                  child: Text(context.tr('仅本机确认', 'Confirm locally')),
                ),
            ],
          );
        },
      ),
    );
    if (!mounted) return;
    final ok = accepted == true && widget.current() && await widget.recheck();
    if (!mounted) return;
    setState(() {
      _pending = false;
      if (ok && widget.current()) {
        _confirmed = true;
        _values.addAll(values);
        widget.save(values);
      }
    });
  }

  @override
  Widget build(BuildContext context) {
    final catalog = widget.catalog;
    final node = catalog._node;
    final generation = catalog._generation;
    if (catalog.readBoard != null &&
        catalog._tracked &&
        widget.item.offersTaskBoard(widget.view)) {
      return _ProjectBoard(
        key: ObjectKey(widget.item),
        item: widget.item,
        catalog: catalog,
        current: widget.current,
      );
    }
    final audit = MobileTaskAccess.resolve(
      widget.item,
      widget.view,
      catalog.items(MobileSlot.settings),
    );
    if (audit != null && node != null && generation != null) {
      return _AuditPanel(
        key: ObjectKey(audit.item),
        access: audit,
        node: node,
        generation: generation,
        current: widget.current,
        catalog: catalog,
      );
    }
    return Form(
      key: _form,
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.stretch,
        children: [
          if (_values.isNotEmpty)
            Text(
              context.tr(
                '输入仅供本机临时使用，请勿填写密码或密钥。',
                'Temporary local input. Do not enter passwords or secrets.',
              ),
            ),
          for (final block in widget.view.blocks)
            Padding(
              padding: const EdgeInsets.symmetric(vertical: 6),
              child: _block(context, block),
            ),
          if (_values.isNotEmpty) ...[
            if (_confirmed)
              Semantics(
                liveRegion: true,
                child: Text(context.tr('已在本机确认', 'Confirmed locally')),
              ),
            FilledButton(
              onPressed: _pending ? null : _confirm,
              child: Text(context.tr('核对内容', 'Review values')),
            ),
          ],
        ],
      ),
    );
  }

  Widget _block(BuildContext context, MobileBlock block) {
    final style = Theme.of(context).textTheme;
    final label = block.label;
    final heading = Text(label, style: style.titleSmall);
    switch (block) {
      case MobileDetails():
        return ExpansionTile(
          tilePadding: EdgeInsets.zero,
          title: heading,
          expandedCrossAxisAlignment: CrossAxisAlignment.start,
          children: [Text(block.body)],
        );
      case MobileList():
        return Column(
          crossAxisAlignment: CrossAxisAlignment.start,
          children: [heading, for (final item in block.items) Text('• $item')],
        );
      case MobileTable():
        return Column(
          crossAxisAlignment: CrossAxisAlignment.start,
          children: [
            heading,
            SingleChildScrollView(
              primary: false,
              scrollDirection: Axis.horizontal,
              child: DataTable(
                horizontalMargin: 8,
                columnSpacing: 16,
                columns: [
                  for (final name in block.columns)
                    DataColumn(label: Text(name)),
                ],
                rows: [
                  for (final row in block.rows)
                    DataRow(
                      cells: [for (final cell in row) DataCell(Text(cell))],
                    ),
                ],
              ),
            ),
          ],
        );
      case MobileStat():
        return Card(
          child: Padding(
            padding: const EdgeInsets.all(12),
            child: Column(
              crossAxisAlignment: CrossAxisAlignment.start,
              children: [
                heading,
                Text(block.value, style: style.headlineSmall),
                if (block.percent case final value?)
                  LinearProgressIndicator(
                    value: value / 100,
                    semanticsLabel: label,
                    semanticsValue: '$value%',
                  ),
              ],
            ),
          ),
        );
      case MobileInput():
        return TextFormField(
          initialValue: _values[label] as String,
          enabled: !_pending,
          autofillHints: null,
          enableSuggestions: false,
          autocorrect: false,
          enableIMEPersonalizedLearning: false,
          maxLength: MobileInput.maxLength,
          decoration: InputDecoration(labelText: label),
          validator: (s) => MobileInput.valid(s)
              ? null
              : context.tr('请输入有效的单行文本。', 'Enter valid single-line text.'),
          onChanged: (value) => _change(label, value),
        );
      case MobileToggle():
        return SwitchListTile(
          contentPadding: EdgeInsets.zero,
          title: heading,
          value: _values[label] as bool,
          onChanged: _pending ? null : (value) => _change(label, value),
        );
      case MobileChoice():
        return Column(
          crossAxisAlignment: CrossAxisAlignment.start,
          children: [
            heading,
            Wrap(
              spacing: 6,
              children: [
                for (final option in block.options)
                  ChoiceChip(
                    label: Text(option, overflow: TextOverflow.ellipsis),
                    selected: _values[label] == option,
                    onSelected: _pending ? null : (_) => _change(label, option),
                  ),
              ],
            ),
          ],
        );
      case MobileConfirmation():
        return ListTile(
          contentPadding: EdgeInsets.zero,
          title: heading,
          leading: Icon(
            _confirmed ? Icons.check_circle_outline : Icons.info_outline,
          ),
        );
    }
  }
}

class _AuditPanel extends StatefulWidget {
  const _AuditPanel({
    super.key,
    required this.access,
    required this.node,
    required this.generation,
    required this.current,
    required this.catalog,
  });
  final MobileTaskAccess access;
  final WorkNode node;
  final Object generation;
  final bool Function() current;
  final MobileCatalog catalog;

  @override
  State<_AuditPanel> createState() => _AuditPanelState();
}

class _AuditPanelState extends State<_AuditPanel> {
  MobileTaskProgress? _data;
  MobileTaskRead? _pending;
  Timer? _next;
  bool _confirming = false;
  bool _failed = false;

  bool get _live =>
      mounted &&
      widget.current() &&
      widget.node.mobileComponentGeneration == widget.generation;

  @override
  void initState() {
    super.initState();
    unawaited(_watch());
  }

  void _unsubscribe() {
    _next?.cancel();
    _pending?.cancel();
    _pending = null;
  }

  @override
  void dispose() {
    _unsubscribe();
    super.dispose();
  }

  Future<void> _watch() async {
    if (!_live) return;
    final read = _pending = MobileTaskRead();
    try {
      final data = await widget.node.readMobileTask(
        widget.generation,
        widget.access,
        read,
        previous: _data,
        isCurrent: () => _live && _pending == read,
      );
      if (read != _pending || !_live) return;
      _pending = null;
      _update(data);
    } on NodeException {
      if (mounted && _pending == read) setState(() => _failed = true);
    }
  }

  void _update(MobileTaskProgress data) {
    setState(() => _data = data);
    if (data.running) {
      _next = Timer(MobileCatalog._minimumInterval, () => unawaited(_watch()));
    }
  }

  Future<void> _confirm() async {
    final data = _data;
    if (!_live || data == null || _confirming || _failed) return;
    final cancel = data.running;
    final label = cancel
        ? context.tr('取消审计', 'Cancel audit')
        : context.tr('开始审计', 'Start audit');
    final catalog = widget.catalog;
    setState(() => _confirming = true);
    final accepted = await showDialog<bool>(
      context: context,
      useRootNavigator: false,
      builder: (context) => ListenableBuilder(
        listenable: catalog,
        builder: (context, _) {
          final valid =
              _live &&
              !_failed &&
              _data?.taskId == data.taskId &&
              _data?.running == cancel;
          return AlertDialog(
            scrollable: true,
            title: Text(label),
            content: Text(
              valid
                  ? '${widget.access.item.plugin}\n${cancel ? context.tr('停止当前安装审计？', 'Stop this installation audit?') : context.tr('在节点逐项核对本插件的操作与授权。', 'Check this plugin’s action bindings and grants on the node.')}'
                  : _unavailable(context),
            ),
            actions: [
              TextButton(
                onPressed: () => Navigator.pop(context, false),
                child: Text(context.tr('返回', 'Back')),
              ),
              if (valid)
                FilledButton(
                  onPressed: () => Navigator.pop(context, true),
                  child: Text(label),
                ),
            ],
          );
        },
      ),
    );
    if (!mounted) return;
    try {
      final latest = _data;
      if (!_live ||
          accepted != true ||
          _failed ||
          latest == null ||
          latest.taskId != data.taskId ||
          latest.running != cancel) {
        return;
      }
      _unsubscribe();
      bool current() => _live && _data == latest;
      final result = cancel
          ? await widget.node.cancelMobileTask(
              widget.generation,
              widget.access,
              latest,
              isCurrent: current,
            )
          : await widget.node.startMobileTask(
              widget.generation,
              widget.access,
              isCurrent: current,
            );
      if (current()) _update(result);
    } on NodeException {
      if (mounted) setState(() => _failed = true);
    } finally {
      if (mounted) setState(() => _confirming = false);
    }
  }

  @override
  Widget build(BuildContext context) {
    if (!_live || _failed) {
      return Text(
        context.tr(
          '无法核实审计状态。请重新打开查看。',
          'Audit status unavailable. Reopen to check.',
        ),
      );
    }
    final data = _data;
    if (data == null) {
      return LinearProgressIndicator(
        semanticsLabel: context.tr('正在查询审计', 'Checking audit'),
      );
    }
    final label = switch (data.state) {
      MobileTaskState.idle => context.tr('尚未开始', 'Not started'),
      MobileTaskState.running => context.tr('正在核对', 'Checking grants'),
      MobileTaskState.cancelled => context.tr('已取消', 'Cancelled'),
      MobileTaskState.completed => context.tr('审计完成', 'Audit complete'),
      MobileTaskState.failed => context.tr('审计失败', 'Audit failed'),
    };
    return Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      children: [
        Text(
          context.tr('插件安装审计', 'Plugin installation audit'),
          style: Theme.of(context).textTheme.titleMedium,
        ),
        Semantics(
          liveRegion: true,
          child: Text(
            data.total == 0
                ? label
                : '$label · ${data.completed} / ${data.total}',
          ),
        ),
        if (data.total > 0)
          LinearProgressIndicator(
            value: data.completed / data.total,
            semanticsLabel: label,
          ),
        if (data.running ? widget.access.canCancel : widget.access.canStart)
          FilledButton(
            onPressed: _confirming ? null : _confirm,
            child: Text(
              data.running
                  ? context.tr('取消审计', 'Cancel audit')
                  : context.tr('开始审计', 'Start audit'),
            ),
          ),
      ],
    );
  }
}
