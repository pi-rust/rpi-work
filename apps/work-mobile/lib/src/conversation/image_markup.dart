import 'dart:math' as math;
import 'dart:typed_data';
import 'dart:ui' as ui;

// ignore: deprecated_member_use
import 'package:flutter/material.dart';
import 'package:lucide_icons_flutter/lucide_icons_300.dart';

import '../raster_image.dart';
import '../work_language.dart';
import '../work_notice.dart';
import 'draft_attachment.dart';

part 'image_markup_canvas.dart';

/// Makes editing available while this draft can accept a new PNG attachment.
/// Use a stable callback for each draft and recheck access when committing it.
class ImageMarkupScope extends InheritedWidget {
  ImageMarkupScope({
    super.key,
    required Widget child,
    required this.onAdd,
    this.enabled = true,
  }) : super(
         child: Builder(builder: (owner) => _MarkupOrigin(owner, onAdd, child)),
       );

  /// Complete after the copy is attached, or throw [DraftAttachmentException]
  /// to keep the editor open and show a localized reason.
  final Future<void> Function(Uint8List bytes) onAdd;
  final bool enabled;

  @override
  bool updateShouldNotify(ImageMarkupScope oldWidget) =>
      onAdd != oldWidget.onAdd || enabled != oldWidget.enabled;

  /// Capture the current draft before opening a preview on another route.
  static Future<void> Function(Uint8List)? capture(BuildContext context) {
    final origin = context.getInheritedWidgetOfExactType<_MarkupOrigin>();
    if (origin == null || !origin.current) return null;
    return (bytes) async {
      if (!origin.current) {
        throw const DraftAttachmentException(
          '草稿已变更，请重新打开图片。',
          'Draft changed. Reopen the image.',
        );
      }
      await origin.add(bytes);
    };
  }
}

// Flutter captures themes for dialogs and bottom sheets. Carry the live owner
// across the attachment sheet, so a captured route cannot retain revoked access.
class _MarkupOrigin extends InheritedTheme {
  const _MarkupOrigin(this.owner, this.add, Widget child) : super(child: child);
  final BuildContext owner;
  final Future<void> Function(Uint8List) add;

  bool get current =>
      owner.mounted &&
      owner.getInheritedWidgetOfExactType<ImageMarkupScope>()?.enabled ==
          true &&
      owner.getInheritedWidgetOfExactType<ImageMarkupScope>()?.onAdd == add;

  @override
  Widget wrap(BuildContext context, Widget child) =>
      _MarkupOrigin(owner, add, child);
  @override
  bool updateShouldNotify(_MarkupOrigin oldWidget) =>
      owner != oldWidget.owner || add != oldWidget.add;
}

/// Open a local editor and close the underlying preview after a successful add.
Future<void> showImageMarkup(
  BuildContext context,
  Uint8List bytes,
  Future<void> Function(Uint8List) onAdd,
) async {
  final added = await showDialog<bool>(
    context: context,
    barrierDismissible: false,
    builder: (_) => _ImageEditor(bytes, onAdd),
  );
  if (added == true &&
      context.mounted &&
      ModalRoute.isCurrentOf(context) == true) {
    Navigator.pop(context);
  }
}

class _ImageEditor extends StatefulWidget {
  const _ImageEditor(this.bytes, this.onAdd);
  final Uint8List bytes;
  final Future<void> Function(Uint8List) onAdd;

  @override
  State<_ImageEditor> createState() => _ImageEditorState();
}

const _palette = [
  (Color(0xFFE53935), '红色', 'Red'),
  (Color(0xFFFFC107), '黄色', 'Yellow'),
  (Color(0xFF008C57), '绿色', 'Green'),
  (Color(0xFF1976D2), '蓝色', 'Blue'),
  (Colors.white, '白色', 'White'),
  (Colors.black, '黑色', 'Black'),
];

class _ImageEditorState extends State<_ImageEditor> {
  final _marks = <_Mark>[];
  final _redo = <_Mark>[];
  var _tool = _Tool.pen;
  Color _color = _palette.first.$1;
  ui.Image? _image;
  _Mark? _pending;
  int? _pointer;
  bool _saving = false;

  @override
  void initState() {
    super.initState();
    _load();
  }

  @override
  void dispose() {
    _image?.dispose();
    super.dispose();
  }

  String _error(Object error) => switch (error) {
    _TooLarge() => context.tr(
      '图片过大，请选择较小的图片或缩小裁剪区域。',
      'Image too large. Choose a smaller image or crop a smaller area.',
    ),
    DraftAttachmentException e => context.tr(e.message, e.englishMessage),
    _ => context.tr('无法编辑图片，请重试。', 'Could not edit the image. Try again.'),
  };

  Future<void> _load() async {
    try {
      final image = await _decode(widget.bytes);
      if (mounted) {
        setState(() => _image = image);
      } else {
        image.dispose();
      }
    } catch (error) {
      if (!mounted || ModalRoute.isCurrentOf(context) != true) return;
      showWorkNotice(context, _error(error));
      Navigator.pop(context);
    }
  }

  Future<void> _save() async {
    if (_saving || _pending != null || _marks.isEmpty) return;
    setState(() => _saving = true);
    try {
      final bytes = await _MarkupPainter(_image!, _marks, null).encode();
      if (!mounted || ModalRoute.isCurrentOf(context) != true) return;
      await widget.onAdd(bytes);
      if (mounted && ModalRoute.isCurrentOf(context) == true) {
        Navigator.pop(context, true);
      }
    } catch (error) {
      if (mounted && ModalRoute.isCurrentOf(context) == true) {
        showWorkNotice(context, _error(error));
      }
    } finally {
      if (mounted) setState(() => _saving = false);
    }
  }

  void _commit(_Mark mark) {
    _marks.add(mark);
    _redo.clear();
    if (mark.tool == _Tool.crop) _tool = _Tool.pen;
  }

  Future<void> _text(Offset at, double shortSide) async {
    var value = '';
    final result = await showDialog<String>(
      context: context,
      builder: (context) => AlertDialog(
        scrollable: true,
        content: TextField(
          autofocus: true,
          maxLength: _maxTextLength,
          decoration: InputDecoration(
            labelText: context.tr('标注文字', 'Annotation text'),
          ),
          onChanged: (text) => value = text,
          onSubmitted: (text) => Navigator.pop(context, text),
        ),
        actions: [
          TextButton(
            onPressed: () => Navigator.pop(context),
            child: Text(context.tr('取消', 'Cancel')),
          ),
          TextButton(
            onPressed: () => Navigator.pop(context, value),
            child: Text(context.tr('确定', 'OK')),
          ),
        ],
      ),
    );
    if (!mounted || result == null || result.trim().isEmpty) return;
    setState(
      () => _commit(
        _Mark(_Tool.text, _color, at, shortSide, text: result.trim()),
      ),
    );
  }

  Widget _canvas(ui.Image image) {
    final painter = _MarkupPainter(image, _marks, _pending);
    final crop = painter.crop;
    Offset point(Offset p) =>
        crop.topLeft +
        Offset(p.dx.clamp(0, crop.width), p.dy.clamp(0, crop.height));
    return ColoredBox(
      color: Colors.black,
      child: Center(
        child: FittedBox(
          child: Listener(
            key: const ValueKey('image-markup-canvas'),
            behavior: HitTestBehavior.opaque,
            onPointerDown: (event) {
              if (_pointer != null || _saving) return;
              if (_marks.length >= _maxMarks) {
                showWorkNotice(
                  context,
                  context.tr(
                    '标注数量已达上限，请撤销部分操作。',
                    'Annotation limit reached. Undo some edits.',
                  ),
                );
                return;
              }
              final at = point(event.localPosition);
              if (_tool == _Tool.text) {
                _text(at, crop.shortestSide);
                return;
              }
              _pointer = event.pointer;
              setState(
                () => _pending = _Mark(_tool, _color, at, crop.shortestSide),
              );
            },
            onPointerMove: (event) {
              if (event.pointer == _pointer) {
                setState(() => _pending!.move(point(event.localPosition)));
              }
            },
            onPointerCancel: (event) {
              if (event.pointer != _pointer) return;
              _pointer = null;
              setState(() => _pending = null);
            },
            onPointerUp: (event) {
              if (event.pointer != _pointer) return;
              _pointer = null;
              setState(() {
                final mark = _pending!..move(point(event.localPosition));
                _pending = null;
                if (mark.tool == _Tool.pen ||
                    mark.tool == _Tool.arrow && mark.start != mark.end ||
                    !mark.bounds.isEmpty) {
                  _commit(mark);
                }
              });
            },
            child: CustomPaint(size: crop.size, painter: painter),
          ),
        ),
      ),
    );
  }

  Widget _row(List<Widget> children) => FittedBox(
    fit: BoxFit.scaleDown,
    child: Row(mainAxisSize: MainAxisSize.min, children: children),
  );

  @override
  Widget build(BuildContext context) {
    final image = _image;
    final idle = !_saving && _pending == null;
    final hint = switch (_tool) {
      _Tool.crop => context.tr('拖动选择要保留的区域', 'Drag to select the area to keep'),
      _Tool.text => context.tr('轻点图片添加文字', 'Tap the image to add text'),
      _ when _tool == _Tool.cover || _marks.any((m) => m.tool == _Tool.cover) =>
        context.tr(
          '原图会保留，发送前请检查并移除敏感原图。',
          'The original stays. Remove sensitive originals before sending.',
        ),
      _ => null,
    };
    return PopScope(
      canPop: !_saving,
      child: Dialog.fullscreen(
        child: SafeArea(
          child: Column(
            children: [
              Row(
                children: [
                  IconButton(
                    tooltip: context.tr('取消编辑', 'Cancel editing'),
                    onPressed: _saving ? null : () => Navigator.pop(context),
                    icon: const Icon(LucideIcons300.x),
                  ),
                  IconButton(
                    tooltip: context.tr('撤销', 'Undo'),
                    onPressed: idle && _marks.isNotEmpty
                        ? () => setState(() => _redo.add(_marks.removeLast()))
                        : null,
                    icon: const Icon(LucideIcons300.undo2),
                  ),
                  IconButton(
                    tooltip: context.tr('重做', 'Redo'),
                    onPressed: idle && _redo.isNotEmpty
                        ? () => setState(() => _marks.add(_redo.removeLast()))
                        : null,
                    icon: const Icon(LucideIcons300.redo2),
                  ),
                  Expanded(
                    child: Align(
                      alignment: Alignment.centerRight,
                      child: TextButton(
                        onPressed: idle && _marks.isNotEmpty ? _save : null,
                        child: _saving
                            ? const SizedBox.square(
                                dimension: 20,
                                child: CircularProgressIndicator(
                                  strokeWidth: 2,
                                ),
                              )
                            : Text(context.tr('添加副本', 'Add copy')),
                      ),
                    ),
                  ),
                ],
              ),
              Expanded(
                child: image == null
                    ? const Center(child: CircularProgressIndicator())
                    : _canvas(image),
              ),
              if (hint != null)
                Text(
                  hint,
                  style: Theme.of(context).textTheme.bodySmall,
                  textAlign: TextAlign.center,
                ),
              _row([
                for (final (color, zh, en) in _palette)
                  IconButton(
                    tooltip: context.tr(zh, en),
                    isSelected: color == _color,
                    onPressed: idle
                        ? () => setState(() => _color = color)
                        : null,
                    icon: DecoratedBox(
                      decoration: BoxDecoration(
                        color: color,
                        shape: BoxShape.circle,
                        border: Border.all(
                          color: Theme.of(context).colorScheme.outline,
                        ),
                      ),
                      child: SizedBox.square(
                        dimension: 26,
                        child: color == _color
                            ? Icon(
                                LucideIcons300.check,
                                size: 18,
                                color: color.computeLuminance() > 0.45
                                    ? Colors.black
                                    : Colors.white,
                              )
                            : null,
                      ),
                    ),
                  ),
              ]),
              _row([
                for (final tool in _Tool.values)
                  IconButton.filledTonal(
                    tooltip: context.tr(tool.zh, tool.en),
                    isSelected: _tool == tool,
                    onPressed: idle ? () => setState(() => _tool = tool) : null,
                    icon: Icon(tool.icon),
                  ),
              ]),
            ],
          ),
        ),
      ),
    );
  }
}
