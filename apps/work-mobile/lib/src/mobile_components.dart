import 'dart:async';

// Match the host's Material controls and theme.
// ignore: deprecated_member_use
import 'package:flutter/material.dart';
import 'package:lucide_icons_flutter/lucide_icons_300.dart';

import 'node/work_node.dart';
import 'work_controls.dart';
import 'work_language.dart';

/// One in-memory catalog per workspace. Rows never initiate network reads.
class MobileCatalog extends ChangeNotifier {
  MobileCatalog(this.online);
  final bool Function() online;
  WorkNode? _node;
  Object? _generation;
  // Even an incorrectly implemented server cannot trigger a tight polling loop.
  static const _minimumInterval = Duration(milliseconds: 500);
  Timer? _next;
  MobileCatalogRead? _pending;
  Object _request = Object();
  Object _session = Object();
  List<MobileComponent> _items = const [];

  bool get _live =>
      _generation != null &&
      online() &&
      _generation == _node?.mobileComponentGeneration;

  /// Bind to a verified connection once, including when its list is empty.
  Future<void> load(WorkNode node) async {
    final generation = node.mobileComponentGeneration;
    if (!online() || generation == null) return clear();
    if (_node == node && _generation == generation) return;
    clear();
    _node = node;
    _generation = generation;
    await _read(node, generation);
  }

  Future<void> _read(WorkNode node, Object generation, {String? after}) async {
    if (!_live) return clear();
    if (_pending != null) return;
    final read = _pending = MobileCatalogRead(after: after);
    try {
      final result = await node.readMobileCatalog(generation, read);
      if (read != _pending) return;
      if (!_live) return clear();
      _pending = null;
      final revision = result.revision;
      if (revision != null) {
        _next = Timer(_minimumInterval, () {
          _next = null;
          unawaited(_read(node, generation, after: revision));
        });
      }
      final items = result.items;
      if (items == null) return;
      // Replace the binding even when the same package was reinstalled. Old
      // menus, previews and confirmations must not follow the new revision.
      _request = Object();
      final visible = _items.isNotEmpty || items.isNotEmpty;
      _items = items;
      if (visible) notifyListeners();
    } on NodeException catch (error) {
      if (read != _pending) return;
      _pending = null;
      // A missing route, denial or malformed response stays disabled for this
      // connection until explicit refresh. A transport error can recover.
      if (error is TransportFailure || !_live) {
        clear();
      } else {
        _invalidateItems();
      }
    }
  }

  /// Drop pending results and all authorizations immediately.
  void clear() {
    _next?.cancel();
    _next = null;
    _pending?.cancel();
    _pending = null;
    _node = null;
    _generation = null;
    _invalidateItems();
  }

  void _invalidateItems() {
    _request = Object();
    if (_items.isEmpty) return;
    _items = const [];
    // Grant renewal can run in didUpdateWidget while a separate panel route
    // is mounted. Invalidate now and rebuild listeners after that build.
    scheduleMicrotask(() {
      if (hasListeners) notifyListeners();
    });
  }

  /// Keep the node catalog but invalidate open panels across session switches.
  void sessionChanged() {
    _session = Object();
    if (_items.isNotEmpty) notifyListeners();
  }

  @override
  void dispose() {
    clear();
    super.dispose();
  }

  /// Return a live snapshot for the specified surface.
  List<MobileComponent> items(MobileSlot slot) => _live
      ? _items.where((item) => item.slot == slot).toList(growable: false)
      : const [];

  /// Capture the scope when the menu is built, before a choice is made.
  Future<void> Function() action(
    BuildContext context,
    List<MobileComponent> entries, {
    bool Function()? current,
    bool Function(String)? append,
  }) {
    final request = _request;
    final session = _session;
    final node = _node;
    final generation = _generation;
    bool valid() =>
        context.mounted &&
        request == _request &&
        session == _session &&
        _live &&
        (current?.call() ?? true);
    return () async {
      if (node == null ||
          generation == null ||
          !valid() ||
          entries.isEmpty ||
          !entries.every(_items.contains)) {
        return;
      }
      await showWorkPanel<void>(
        context,
        title: context.tr('节点插件', 'Node plugins'),
        builder: (_) => _MobilePanel(
          catalog: this,
          entries: entries,
          current: valid,
          append: append,
          invoke: (item) =>
              node.invokeMobileComponent(generation, item, isCurrent: valid),
        ),
      );
    };
  }
}

/// Share the catalog with mounted conversation widgets, including recycled rows.
class MobileScope extends InheritedNotifier<MobileCatalog> {
  const MobileScope({super.key, required super.notifier, required super.child});

  static MobileCatalog? of(BuildContext context) =>
      context.dependOnInheritedWidgetOfExactType<MobileScope>()?.notifier;
}

/// Compact host button with a localized surface name and plugin attribution.
Widget? mobileButton(
  BuildContext context,
  MobileCatalog? catalog,
  MobileSlot slot, {
  bool Function()? current,
  bool compact = false,
}) {
  final entries = catalog?.items(slot);
  if (catalog == null || entries == null || entries.isEmpty) return null;
  final label = _label(context, slot);
  final open = catalog.action(context, entries, current: current);
  if (compact) {
    return IconButton(
      tooltip: label,
      onPressed: open,
      icon: const Icon(LucideIcons300.layers, size: 17),
    );
  }
  return WorkPanelAction(
    icon: LucideIcons300.layers,
    label: label,
    description: entries.first.title,
    onPressed: open,
  );
}

String _label(BuildContext context, MobileSlot slot) => switch (slot) {
  MobileSlot.composerActions => context.tr('输入框操作', 'Composer actions'),
  MobileSlot.composerContext => context.tr('上下文', 'Context'),
  MobileSlot.messageActions => context.tr('消息插件', 'Message plugins'),
  MobileSlot.messageFooter => context.tr('消息下方插件', 'Message footer plugins'),
  MobileSlot.sessionActions => context.tr('会话插件', 'Session plugins'),
  MobileSlot.sessionDecorations => context.tr('会话标记', 'Session badges'),
  MobileSlot.workspaceCards => context.tr('工作区插件', 'Workspace plugins'),
  MobileSlot.notifications => context.tr('通知插件', 'Notification plugins'),
  MobileSlot.settings => context.tr('插件设置', 'Plugin settings'),
  MobileSlot.bottomSheet => context.tr('面板工具', 'Panel tools'),
};

class _MobilePanel extends StatefulWidget {
  const _MobilePanel({
    required this.catalog,
    required this.entries,
    required this.current,
    required this.invoke,
    required this.append,
  });
  final MobileCatalog catalog;
  final List<MobileComponent> entries;
  final bool Function() current;
  final Future<String> Function(MobileComponent) invoke;
  final bool Function(String)? append;

  @override
  State<_MobilePanel> createState() => _MobilePanelState();
}

class _MobilePanelState extends State<_MobilePanel> {
  bool _busy = false;
  bool _failed = false;
  MobileComponent? _selected;
  String? _preview;

  bool get _active =>
      mounted && ModalRoute.of(context)?.isCurrent == true && widget.current();

  Future<void> _invoke(MobileComponent item, {bool confirm = false}) async {
    if (_busy || !_active) return;
    setState(() => _busy = true);
    try {
      // Recheck both authorization and the exact displayed text on confirmation.
      final text = await widget.invoke(item);
      if (!mounted || !_active) return;
      if (confirm) {
        if (item.operation == MobileOperation.context &&
            text == _preview &&
            widget.append?.call(text) == true) {
          Navigator.pop(context);
        } else {
          setState(() => _failed = true);
        }
      } else {
        setState(() {
          _selected = item;
          _preview = text;
        });
      }
    } on NodeException {
      if (_active) widget.catalog.clear();
      if (mounted) setState(() => _failed = true);
    } finally {
      if (mounted) setState(() => _busy = false);
    }
  }

  @override
  Widget build(BuildContext context) => ListenableBuilder(
    listenable: widget.catalog,
    builder: (context, _) {
      if (_failed || !widget.current()) {
        return Semantics(
          liveRegion: true,
          child: Text(
            context.tr(
              '插件不可用或会话已更改。请刷新后重试。',
              'Plugin unavailable or conversation changed. Refresh and try again.',
            ),
          ),
        );
      }
      if (_busy) {
        return LinearProgressIndicator(
          semanticsLabel: context.tr('正在核验插件', 'Checking plugin'),
        );
      }
      final item = _selected;
      if (item != null) {
        return Column(
          mainAxisSize: MainAxisSize.min,
          crossAxisAlignment: CrossAxisAlignment.stretch,
          children: [
            Text(item.plugin, style: Theme.of(context).textTheme.labelMedium),
            Text(item.title, style: Theme.of(context).textTheme.titleMedium),
            const Divider(),
            Text(_preview!),
            if (item.operation == MobileOperation.context &&
                widget.append != null)
              FilledButton(
                onPressed: () => _invoke(item, confirm: true),
                child: Text(context.tr('追加到草稿', 'Append to draft')),
              ),
          ],
        );
      }
      return Column(
        mainAxisSize: MainAxisSize.min,
        crossAxisAlignment: CrossAxisAlignment.stretch,
        children: [
          for (final item in widget.entries)
            WorkPanelAction(
              icon: LucideIcons300.layers,
              label: item.title,
              description: '${_label(context, item.slot)} · ${item.plugin}',
              onPressed: () => _invoke(item),
            ),
        ],
      );
    },
  );
}
