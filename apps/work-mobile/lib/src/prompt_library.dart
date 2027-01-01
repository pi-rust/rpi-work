import 'dart:async';
import 'dart:convert';
import 'dart:io';

import 'package:crypto/crypto.dart';
import 'package:cryptography/cryptography.dart'
    show AesGcm, SecretBox, SecretKey;
import 'package:flutter/foundation.dart' show listEquals;
// ignore: deprecated_member_use
import 'package:flutter/material.dart';
import 'package:flutter_secure_storage/flutter_secure_storage.dart';
import 'package:lucide_icons_flutter/lucide_icons_300.dart';

import 'node/work_node.dart';
import 'work_controls.dart';
import 'work_language.dart';

const _maxPrompts = 24;
const _maxLength = 4096;
// JSON can escape each UTF-16 unit as six bytes, plus quotes and separators.
const _maxPlainBytes = _maxPrompts * (_maxLength * 6 + 3) + 2;
const _storageTimeout = Duration(seconds: 3);

bool _valid(String text) => text.length <= _maxLength && text.trim().isNotEmpty;

/// Device-local, ordered project prompts. Remembered nodes keep authenticated
/// ciphertext alongside drafts so forgetting the node removes its library.
/// Temporary connections retain prompts only for the current verified link.
class PromptLibraryStore {
  PromptLibraryStore(
    this.node,
    String projectId, {
    RecentNodes? recent,
    FlutterSecureStorage? storage,
  }) : _recent = recent ?? RecentNodes(),
       _storage = storage ?? const FlutterSecureStorage(),
       _generation = node.projectSearchGeneration,
       _binding = node.fullBindingId,
       _scope = sha256
           .convert(
             utf8.encode(
               jsonEncode([
                 node.recentNode.toJson(),
                 node.fullBindingId,
                 projectId,
               ]),
             ),
           )
           .toString() {
    if (projectId.trim().isEmpty) throw const FormatException();
  }

  final WorkNode node;
  final RecentNodes _recent;
  final FlutterSecureStorage _storage;
  final Object? _generation;
  final String? _binding;
  final String _scope;
  static final _cipher = AesGcm.with256bits();
  static final _temporary =
      Expando<({Object generation, Map<String, List<String>> items})>();
  static final _operations = <String, Future<void>>{};

  /// Invalidated by revocation, re-login or a transport change.
  bool get current =>
      _generation != null &&
      _generation == node.projectSearchGeneration &&
      _binding == node.fullBindingId;

  void _check() {
    if (!current) throw const _Expired();
  }

  // Order reads and read-modify-writes across panels and remounts, including
  // creation of the node key. A failed operation cannot poison the queue.
  Future<T> _ordered<T>(Future<T> Function() action) {
    final key = node.recentNode.key;
    final pending = (_operations[key] ?? Future<void>.value()).then((_) async {
      _check();
      final result = await action();
      _check();
      return result;
    });
    final operation = _operations[key] = pending.then<void>(
      (_) {},
      onError: (Object _) {},
    );
    unawaited(
      operation.whenComplete(() {
        if (identical(_operations[key], operation)) _operations.remove(key);
      }),
    );
    return pending;
  }

  Future<File> _file() async {
    final dir = await _recent.draftDirectory(node.recentNode);
    return File('${dir.path}/prompts-v1-$_scope.enc');
  }

  Future<SecretKey> _key({bool create = false}) async {
    final name = 'prompt-key-v1-${node.recentNode.key}';
    final saved = await _storage.read(key: name).timeout(_storageTimeout);
    _check();
    if (saved != null) {
      final bytes = base64Decode(saved);
      if (bytes.length != _cipher.secretKeyLength) {
        throw const FormatException();
      }
      return SecretKey(bytes);
    }
    if (!create) throw const FormatException();
    final key = await _cipher.newSecretKey();
    final encoded = base64Encode(await key.extractBytes());
    _check();
    await _storage.write(key: name, value: encoded);
    _check();
    return key;
  }

  /// Fails closed for inaccessible or malformed records. Only a missing file
  /// represents an empty library.
  Future<List<String>> read() => _ordered(_read);

  Future<List<String>> _read() async {
    if (!node.keepsHistory) {
      final cache = _temporary[node];
      return cache?.generation == _generation
          ? cache!.items[_scope] ?? const []
          : const [];
    }
    final file = await _file();
    final nonce = _cipher.nonceLength;
    final mac = _cipher.macAlgorithm.macLength;
    try {
      final size = await file.length();
      if (size <= nonce + mac || size > nonce + mac + _maxPlainBytes) {
        throw const FormatException();
      }
    } on PathNotFoundException {
      return const [];
    }
    final box = SecretBox.fromConcatenation(
      await file.readAsBytes(),
      nonceLength: nonce,
      macLength: mac,
    );
    final bytes = await _cipher.decrypt(
      box,
      secretKey: await _key(),
      aad: ascii.encode(_scope),
    );
    final items = jsonDecode(utf8.decode(bytes));
    if (items is! List ||
        items.length > _maxPrompts ||
        !items.every((s) => s is String && _valid(s))) {
      throw const FormatException();
    }
    return List<String>.unmodifiable(items);
  }

  /// Publish only if the panel still owns the operation and the list it read
  /// is unchanged. Returns false on conflict, throws on security or I/O errors.
  Future<bool> replace(
    List<String> expected,
    List<String> next, {
    required bool Function() active,
  }) {
    final before = List<String>.of(expected);
    final items = List<String>.unmodifiable(next);
    return _ordered(() async {
      if (items.length > _maxPrompts || !items.every(_valid)) {
        throw const FormatException();
      }
      if (!active() || !listEquals(before, await _read())) return false;
      _check();
      if (!active()) return false;
      if (!node.keepsHistory) {
        if (_temporary[node]?.generation != _generation) {
          _temporary[node] = (generation: _generation!, items: {});
        }
        _temporary[node]!.items[_scope] = items;
        return true;
      }
      final file = await _file();
      final box = await _cipher.encrypt(
        utf8.encode(jsonEncode(items)),
        secretKey: await _key(create: before.isEmpty),
        aad: ascii.encode(_scope),
      );
      _check();
      if (!active()) return false;
      // Never recreate a forgotten node's parent directory.
      await file.parent.create();
      final staging = File('${file.path}.tmp');
      try {
        await staging.writeAsBytes(box.concatenation(), flush: true);
        _check();
        if (!active()) return false;
        await staging.rename(file.path);
      } finally {
        if (await staging.exists()) await staging.delete();
      }
      if (!listEquals(items, await _read())) throw const FormatException();
      return true;
    });
  }
}

class _Expired implements Exception {
  const _Expired();
}

const _title = '常用提示词';
const _englishTitle = 'Saved prompts';

/// Opens the project library and returns the selected text for editing only.
/// The caller must still check that its destination composer is current.
Future<String?> showPromptLibrary(
  BuildContext context, {
  required WorkNode node,
  required String projectId,
}) => _showLibrary(context, node, projectId);

Future<String?> _showLibrary(
  BuildContext context,
  WorkNode node,
  String projectId, {
  Completer<void>? detached,
}) async {
  if (projectId.trim().isEmpty) return null;
  final store = PromptLibraryStore(node, projectId);
  if (!store.current) return null;
  final result = await showWorkPanel<String>(
    context,
    title: _title,
    englishTitle: _englishTitle,
    avoidKeyboard: true,
    builder: (_) =>
        _PromptPanel(store: store, owner: context, detached: detached),
  );
  return context.mounted && store.current && detached?.isCompleted != true
      ? result
      : null;
}

/// Compact welcome-screen entry. No prompt text is loaded until opened.
class PromptShortcuts extends StatefulWidget {
  const PromptShortcuts({
    super.key,
    required this.node,
    required this.projectId,
    required this.onInsert,
  });
  final WorkNode node;
  final String projectId;
  final ValueChanged<String> onInsert;

  @override
  State<PromptShortcuts> createState() => _PromptShortcutsState();
}

class _PromptShortcutsState extends State<PromptShortcuts> {
  // The modal is on the navigator and can outlive a tablet's project pane.
  Completer<void>? _detached;

  @override
  void didUpdateWidget(PromptShortcuts oldWidget) {
    super.didUpdateWidget(oldWidget);
    if (oldWidget.node != widget.node ||
        oldWidget.projectId != widget.projectId) {
      _detached?.complete();
      _detached = null;
    }
  }

  @override
  void dispose() {
    _detached?.complete();
    super.dispose();
  }

  Future<void> _open() async {
    if (_detached != null) return;
    final detached = _detached = Completer<void>();
    try {
      final text = await _showLibrary(
        context,
        widget.node,
        widget.projectId,
        detached: detached,
      );
      if (mounted && !detached.isCompleted && text != null) {
        widget.onInsert(text);
      }
    } finally {
      if (_detached == detached) _detached = null;
    }
  }

  @override
  Widget build(BuildContext context) => TextButton.icon(
    icon: const Icon(LucideIcons300.bookOpen),
    label: Text(context.tr(_title, _englishTitle)),
    onPressed: widget.projectId.trim().isEmpty ? null : _open,
  );
}

class _PromptPanel extends StatefulWidget {
  const _PromptPanel({required this.store, required this.owner, this.detached});
  final Completer<void>? detached;
  final PromptLibraryStore store;
  final BuildContext owner;

  @override
  State<_PromptPanel> createState() => _PromptPanelState();
}

class _PromptPanelState extends State<_PromptPanel> {
  List<String>? _items;
  int? _editing;
  String _draft = '';
  bool _deleting = false;
  bool _busy = true;
  bool _failed = false;
  bool _conflict = false;

  bool get _current =>
      mounted &&
      widget.owner.mounted &&
      widget.detached?.isCompleted != true &&
      widget.store.current;
  bool get _active => _current && ModalRoute.of(context)?.isCurrent == true;

  @override
  void initState() {
    super.initState();
    widget.store.node.recovery.listen(_linkChanged);
    unawaited(
      widget.detached?.future.then((_) {
        if (mounted) setState(_clear);
      }),
    );
    unawaited(_load());
  }

  void _linkChanged(LinkEvent event) {
    if (mounted && !_current) setState(_clear);
  }

  void _clear() {
    _items = null;
    _draft = '';
    _editing = null;
    _deleting = false;
  }

  @override
  void dispose() {
    widget.store.node.recovery.remove(_linkChanged);
    super.dispose();
  }

  Future<void> _load() async {
    try {
      final result = await widget.store.read();
      if (_current) _items = result;
    } on Exception {
      _failed = true;
    } finally {
      if (mounted) setState(() => _busy = false);
    }
  }

  Future<void> _save(List<String> next) async {
    if (!_active || _busy) return;
    setState(() {
      _busy = true;
      _failed = false;
    });
    try {
      final saved = await widget.store.replace(
        _items!,
        next,
        active: () => _active,
      );
      if (!_active) return;
      _clear();
      if (saved) {
        _items = next;
      } else {
        _conflict = true;
        await _load();
      }
    } on Exception {
      _failed = true;
    } finally {
      if (mounted) setState(() => _busy = false);
    }
  }

  void _edit(int? index) => setState(() {
    _editing = index;
    _draft = index != null && index < _items!.length ? _items![index] : '';
    _deleting = _failed = _conflict = false;
  });

  @override
  Widget build(BuildContext context) {
    if (!_current) {
      return Text(
        context.tr('连接已变更，请重新打开。', 'Connection changed. Reopen saved prompts.'),
      );
    }
    final items = _items;
    final editing = _editing;
    return Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      children: [
        if (_busy) const LinearProgressIndicator(),
        if (_failed)
          Text(
            context.tr(
              '无法读写加密提示词，请重新打开后核对。',
              'Could not access encrypted prompts. Reopen to check your changes.',
            ),
            style: TextStyle(color: Theme.of(context).colorScheme.error),
          ),
        if (_conflict)
          Text(
            context.tr(
              '提示词已在其他窗口更改，请核对后重试。',
              'Prompts changed elsewhere. Review and try again.',
            ),
          ),
        if (items != null)
          if (editing == null)
            ..._list(context, items)
          else
            ..._editor(context, items, editing),
      ],
    );
  }

  List<Widget> _list(BuildContext context, List<String> items) {
    void move(int from, int to) {
      final next = List.of(items);
      next.insert(to, next.removeAt(from));
      unawaited(_save(next));
    }

    return [
      Text(
        widget.store.node.keepsHistory
            ? context.tr(
                '仅保存在此设备的当前项目中。点按插入草稿。',
                'Saved on this device for this project. Tap to insert into your draft.',
              )
            : context.tr(
                '仅本次连接可用。点按插入草稿。',
                'Available for this connection only. Tap to insert into your draft.',
              ),
      ),
      WorkPanelAction(
        icon: LucideIcons300.plus,
        label: context.tr('新增提示词', 'Add prompt'),
        description: items.length >= _maxPrompts
            ? context.tr('最多保存 $_maxPrompts 条', 'Limit of $_maxPrompts prompts')
            : null,
        onPressed: _busy || items.length >= _maxPrompts
            ? null
            : () => _edit(items.length),
      ),
      for (final (i, text) in items.indexed)
        Row(
          children: [
            Expanded(
              child: WorkPanelAction(
                icon: LucideIcons300.messageSquare,
                label: text.trim(),
                onPressed: _busy
                    ? null
                    : () {
                        if (_active) Navigator.pop(context, text);
                      },
              ),
            ),
            if (items.length > 1) ...[
              IconButton(
                tooltip: context.tr('上移', 'Move up'),
                icon: const Icon(LucideIcons300.arrowUp),
                onPressed: _busy || i == 0 ? null : () => move(i, i - 1),
              ),
              IconButton(
                tooltip: context.tr('下移', 'Move down'),
                icon: const Icon(LucideIcons300.arrowDown),
                onPressed: _busy || i == items.length - 1
                    ? null
                    : () => move(i, i + 1),
              ),
            ],
            IconButton(
              tooltip: context.tr('编辑提示词', 'Edit prompt'),
              icon: const Icon(LucideIcons300.pencil),
              onPressed: _busy ? null : () => _edit(i),
            ),
          ],
        ),
    ];
  }

  List<Widget> _editor(BuildContext context, List<String> items, int index) {
    final adding = index == items.length;
    if (_deleting) {
      return [
        Text(context.tr('删除这条提示词？', 'Delete this prompt?')),
        Text(items[index], maxLines: 3, overflow: TextOverflow.ellipsis),
        OverflowBar(
          children: [
            TextButton(
              onPressed: _busy ? null : () => setState(() => _deleting = false),
              child: Text(context.tr('取消', 'Cancel')),
            ),
            TextButton(
              onPressed: _busy
                  ? null
                  : () => _save(List.of(items)..removeAt(index)),
              child: Text(
                context.tr('确认删除', 'Confirm deletion'),
                style: TextStyle(color: Theme.of(context).colorScheme.error),
              ),
            ),
          ],
        ),
      ];
    }
    return [
      TextFormField(
        initialValue: _draft,
        autofocus: true,
        readOnly: _busy,
        minLines: 3,
        maxLines: 6,
        contextMenuBuilder: workEditableMenu,
        decoration: InputDecoration(
          labelText: context.tr('提示词', 'Prompt'),
          errorText: _draft.length > _maxLength
              ? context.tr(
                  '最多 $_maxLength 个字符',
                  'Maximum $_maxLength characters',
                )
              : null,
        ),
        onChanged: (text) => setState(() => _draft = text),
      ),
      OverflowBar(
        alignment: MainAxisAlignment.end,
        children: [
          if (!adding)
            IconButton(
              tooltip: context.tr('删除提示词', 'Delete prompt'),
              icon: const Icon(LucideIcons300.trash2),
              onPressed: _busy ? null : () => setState(() => _deleting = true),
            ),
          TextButton(
            onPressed: _busy ? null : () => _edit(null),
            child: Text(context.tr('取消', 'Cancel')),
          ),
          FilledButton(
            onPressed: _busy || !_valid(_draft)
                ? null
                : () => _save(
                    [...items]..replaceRange(
                      index,
                      adding ? index : index + 1,
                      [_draft],
                    ),
                  ),
            child: Text(context.tr('保存', 'Save')),
          ),
        ],
      ),
    ];
  }
}
