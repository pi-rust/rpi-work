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
  Widget build(BuildContext context) => Form(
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
