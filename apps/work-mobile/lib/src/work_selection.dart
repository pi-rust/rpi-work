// ignore: deprecated_member_use
import 'package:flutter/material.dart';

const _lightSelection = Color(0xff505050);
const _darkSelection = Color(0xffd0d0d0);

/// Keep the native text field's selection, cursor and composing range intact.
class WorkDraftController extends TextEditingController {
  WorkDraftController({super.text});

  @override
  TextSpan buildTextSpan({
    required BuildContext context,
    TextStyle? style,
    required bool withComposing,
  }) {
    final range = selection;
    final editor = context.widget;
    if (!range.isValid ||
        range.isCollapsed ||
        range.end > text.length ||
        (withComposing &&
            value.isComposingRangeValid &&
            !value.composing.isCollapsed) ||
        (editor is EditableText && !editor.focusNode.hasFocus)) {
      return super.buildTextSpan(
        context: context,
        style: style,
        withComposing: withComposing,
      );
    }
    final dark = Theme.of(context).brightness == Brightness.dark;
    return TextSpan(
      style: style,
      children: [
        TextSpan(text: range.textBefore(text)),
        TextSpan(
          text: range.textInside(text),
          style: TextStyle(
            color: dark ? Colors.black : Colors.white,
            backgroundColor: dark ? _darkSelection : _lightSelection,
          ),
        ),
        TextSpan(text: range.textAfter(text)),
      ],
    );
  }
}

/// Invert only the selected glyphs, without splitting Markdown spans or links.
class WorkReplySelection extends StatefulWidget {
  const WorkReplySelection({super.key, required this.child});
  final Widget child;

  @override
  State<WorkReplySelection> createState() => _WorkReplySelectionState();
}

class _WorkReplySelectionState extends State<WorkReplySelection> {
  final _selection = StaticSelectionContainerDelegate();

  @override
  void dispose() {
    _selection.dispose();
    super.dispose();
  }

  @override
  Widget build(BuildContext context) {
    final colors = Theme.of(context).colorScheme;
    final painter = _SelectionPainter(_selection, colors);
    return SelectionContainer(
      delegate: _selection,
      child: CustomPaint(
        foregroundPainter: painter,
        child: DefaultSelectionStyle.merge(
          selectionColor: painter.underlay,
          child: widget.child,
        ),
      ),
    );
  }
}

class _SelectionPainter extends CustomPainter {
  _SelectionPainter(this.selection, this.colors) : super(repaint: selection);
  final StaticSelectionContainerDelegate selection;
  final ColorScheme colors;
  bool get dark => colors.brightness == Brightness.dark;

  // Difference maps the normal foreground to black in dark mode. In light
  // mode, compensate for the off-black text so selected letters reach white.
  Color get underlay {
    final ink = colors.onSurface;
    final background = dark ? _darkSelection : _lightSelection;
    double channel(double ink, double target) =>
        dark ? ink - target : 1 - target + ink;
    return Color.from(
      alpha: 1,
      red: channel(ink.r, background.r),
      green: channel(ink.g, background.g),
      blue: channel(ink.b, background.b),
    );
  }

  @override
  void paint(Canvas canvas, Size size) {
    final boxes = selection.value.selectionRects;
    if (boxes.isEmpty) return;
    final path = Path();
    for (final rect in boxes) {
      path.addRect(rect);
    }
    canvas.drawPath(
      path,
      Paint()
        ..blendMode = BlendMode.difference
        ..color = dark ? colors.onSurface : Colors.white,
    );
    if (!dark) {
      canvas.drawPath(
        path,
        Paint()
          ..blendMode = BlendMode.plus
          ..color = colors.onSurface,
      );
    }
  }

  @override
  bool shouldRepaint(_SelectionPainter old) =>
      old.colors != colors || old.selection != selection;
}
