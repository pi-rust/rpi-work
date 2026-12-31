part of 'work_node.dart';

/// Optional presentation inside a v1 show reply. Each array has a fixed shape,
/// so duplicate JSON object keys can never change the interpretation.
final class MobileView {
  const MobileView._(this.blocks);
  final List<MobileBlock> blocks;

  static const _prefix = 'workrpi-view/1\n';
  static const _maxBlocks = 16;
  static const _maxRows = 16;
  static const _maxColumns = 6;
  static const _maxChoices = 8;

  /// Leave legacy replies alone. Reject the entire marked view on any error.
  static MobileView? decode(MobileComponent item, String text) {
    if (item.operation != MobileOperation.show || !text.startsWith(_prefix)) {
      return null;
    }
    MobileComponent._plain(text);
    final raw = _list(jsonDecode(text.substring(_prefix.length)), _maxBlocks);
    final blocks = raw.map(_block).toList(growable: false);
    final fields = <String>{};
    for (final block in blocks.whereType<MobileField>()) {
      if (!fields.add(block.label)) throw const FormatException();
    }
    return MobileView._(List.unmodifiable(blocks));
  }

  static List<dynamic> _list(Object? value, int limit) {
    if (value is! List || value.isEmpty || value.length > limit) {
      throw const FormatException();
    }
    return value;
  }

  static List<String> _labels(Object? value, int limit) => List.unmodifiable(
    _list(value, limit).map((s) => MobileComponent._plain(s, title: true)),
  );

  static MobileBlock _block(Object? raw) {
    if (raw is! List || raw.length < 2) throw const FormatException();
    final label = MobileComponent._plain(raw[1], title: true);
    switch (raw) {
      case ['details', _, final body]:
        return MobileDetails._(label, MobileComponent._plain(body));
      case ['list', _, final items]:
        return MobileList._(label, _labels(items, _maxRows));
      case ['table', _, final headers, final rows]:
        final columns = _labels(headers, _maxColumns);
        final cells = _list(rows, _maxRows).map((row) {
          final values = _labels(row, columns.length);
          if (values.length != columns.length) throw const FormatException();
          return values;
        });
        return MobileTable._(label, columns, List.unmodifiable(cells));
      case ['stat', _, final value]:
        return MobileStat._(
          label,
          MobileComponent._plain(value, title: true),
          null,
        );
      case ['stat', _, final value, int percent]
          when percent >= 0 && percent <= 100:
        return MobileStat._(
          label,
          MobileComponent._plain(value, title: true),
          percent,
        );
      case ['input', _]:
        return MobileInput._(label);
      case ['toggle', _, bool value]:
        return MobileToggle._(label, value);
      case ['choice', _, final options]:
        final choices = _labels(options, _maxChoices);
        if (choices.toSet().length != choices.length) {
          throw const FormatException();
        }
        return MobileChoice._(label, choices);
      case ['confirm', _]:
        return MobileConfirmation._(label);
      default:
        throw const FormatException();
    }
  }
}

/// Validated data only. No URLs, callbacks, widget names or executable markup.
sealed class MobileBlock {
  const MobileBlock._(this.label);
  final String label;
}

/// A collapsible plain-text explanation.
final class MobileDetails extends MobileBlock {
  const MobileDetails._(super.label, this.body) : super._();
  final String body;
}

/// A simple list of short text lines.
final class MobileList extends MobileBlock {
  const MobileList._(super.label, this.items) : super._();
  final List<String> items;
}

/// A rectangular table with a nonempty header.
final class MobileTable extends MobileBlock {
  const MobileTable._(super.label, this.columns, this.rows) : super._();
  final List<String> columns;
  final List<List<String>> rows;
}

/// A metric with an optional bar in the range 0 to 100.
final class MobileStat extends MobileBlock {
  const MobileStat._(super.label, this.value, this.percent) : super._();
  final String value;
  final int? percent;
}

/// Local form field keyed by its unique label within one reply.
sealed class MobileField extends MobileBlock {
  const MobileField._(super.label, this.initial) : super._();
  final Object initial;
}

/// Required single-line entry with no plugin-supplied default.
final class MobileInput extends MobileField {
  const MobileInput._(String label) : super._(label, '');

  /// Limit local edits by Unicode scalar count, independently of wire bytes.
  static const maxLength = 120;

  /// Keep input bounded even for a single very long combining sequence.
  static bool valid(String? text) =>
      text != null &&
      text.trim().isNotEmpty &&
      text.runes.length <= maxLength &&
      !MobileComponent._unsafe.hasMatch(text) &&
      !text.contains('\n') &&
      !text.contains('\t');
}

/// A two-state local option.
final class MobileToggle extends MobileField {
  const MobileToggle._(super.label, super.initial) : super._();
}

/// A single selection, defaulting to the first option.
final class MobileChoice extends MobileField {
  MobileChoice._(String label, this.options) : super._(label, options.first);
  final List<String> options;
}

/// A local acknowledgment, always mediated by the host dialog.
final class MobileConfirmation extends MobileField {
  const MobileConfirmation._(String label) : super._(label, false);
}
