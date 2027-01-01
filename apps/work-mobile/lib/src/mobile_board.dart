part of 'mobile_components.dart';

/// A local projection of the selected project. It never crosses the panel or
/// network boundary. Open always delegates to the native conversation path.
typedef MobileTaskBoard = ({
  WorkProject project,
  List<SessionSummary> sessions,
  ValueChanged<SessionSummary> open,
});

enum _Lane { input, working, resume, results }

_Lane _lane(SessionSummary row) {
  final state = catalogSessionStatus(row);
  if (state == 'awaiting_input' || state == 'waiting_for_input') {
    return _Lane.input;
  }
  if (activeSessionStatusLabel(state) != null) return _Lane.working;
  if (sessionIssue(row) != null) return _Lane.resume;
  return _Lane.results;
}

String _laneName(BuildContext context, _Lane lane) => switch (lane) {
  _Lane.input => context.tr('审批与提问', 'Approvals and questions'),
  _Lane.working => context.tr('执行中', 'In progress'),
  _Lane.resume => context.tr('待接续', 'Resume'),
  _Lane.results => context.tr('查看结果', 'View results'),
};

class _ProjectBoard extends StatefulWidget {
  const _ProjectBoard({
    super.key,
    required this.item,
    required this.catalog,
    required this.current,
  });
  final MobileComponent item;
  final MobileCatalog catalog;
  final bool Function() current;
  @override
  State<_ProjectBoard> createState() => _ProjectBoardState();
}

class _ProjectBoardState extends State<_ProjectBoard> {
  static const _pageSize = 6;
  late final _project = widget.catalog.readBoard?.call()?.project.id;
  bool _busy = false, _invalid = false, _verified = false;
  int _page = 0;
  _Lane? _filter;
  MobileTaskBoard? _current() {
    if (!mounted ||
        _invalid ||
        _project == null ||
        !widget.current() ||
        !widget.catalog._tracked ||
        !widget.catalog
            .items(MobileSlot.workspaceCards)
            .contains(widget.item)) {
      return null;
    }
    final data = widget.catalog.readBoard?.call();
    return data?.project.id == _project ? data : null;
  }

  @override
  void initState() {
    super.initState();
    widget.catalog._boards.add(_refresh);
  }

  @override
  void dispose() {
    widget.catalog._boards.remove(_refresh);
    super.dispose();
  }

  void _refresh() {
    if (mounted) {
      setState(() {
        if (_current() == null) _invalid = true;
      });
    }
  }

  Future<void> _verify([SessionSummary? row]) async {
    final node = widget.catalog._node;
    final generation = widget.catalog._generation;
    bool active() =>
        mounted &&
        ModalRoute.of(context)?.isCurrent == true &&
        _current() != null;
    if (_busy || node == null || generation == null || !active()) return;
    setState(() => _busy = true);
    try {
      await node.verifyMobileTaskBoard(
        generation,
        widget.item,
        isCurrent: active,
      );
      if (!active()) return;
      if (row == null) {
        setState(() => _verified = true);
        return;
      }
      final data = _current()!;
      final selected = data.sessions
          .where(
            (s) => s.id == row.id && s.projectId == _project && !s.archived,
          )
          .singleOrNull;
      if (selected == null ||
          row.lastSeq != selected.lastSeq ||
          row.updatedAt != selected.updatedAt ||
          _lane(row) != _lane(selected)) {
        setState(() => _invalid = true);
        return;
      }
      if (!mounted) return;
      Navigator.pop(context);
      data.open(selected);
    } on NodeException {
      if (mounted) setState(() => _invalid = true);
    } on FormatException {
      if (mounted) setState(() => _invalid = true);
    } finally {
      if (mounted) setState(() => _busy = false);
    }
  }

  @override
  Widget build(BuildContext context) {
    final data = _current();
    if (data == null) return Text(_unavailable(context));
    if (_busy) {
      return LinearProgressIndicator(
        semanticsLabel: context.tr('核对授权', 'Checking access'),
      );
    }
    if (!_verified) {
      return WorkPanelAction(
        icon: Icons.view_kanban_outlined,
        label: context.tr('查看项目任务', 'View project tasks'),
        description: context.tr(
          '仅在本机显示，插件无法读取会话。',
          'Shown locally. The plugin cannot read conversations.',
        ),
        onPressed: _verify,
      );
    }
    final groups = {for (final lane in _Lane.values) lane: <SessionSummary>[]};
    for (final row in data.sessions) {
      if (row.projectId == _project && !row.archived) {
        groups[_lane(row)]!.add(row);
      }
    }
    final rows = [
      for (final entry in groups.entries)
        if (_filter == null || _filter == entry.key) ...entry.value,
    ];
    final page = min(_page, max(0, (rows.length - 1) ~/ _pageSize));
    final visible = rows.skip(page * _pageSize).take(_pageSize);
    return Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      mainAxisSize: MainAxisSize.min,
      children: [
        Text(data.project.name, style: Theme.of(context).textTheme.titleMedium),
        Text(
          context.tr(
            '在原会话中查看结果、答复审批或继续任务。',
            'Open the original conversation to review results, answer or continue.',
          ),
        ),
        Wrap(
          spacing: 6,
          children: [
            for (final group in groups.entries)
              FilterChip(
                label: Text(
                  '${_laneName(context, group.key)} · ${group.value.length}',
                ),
                selected: _filter == group.key,
                onSelected: (on) => setState(() {
                  _filter = on ? group.key : null;
                  _page = 0;
                }),
              ),
          ],
        ),
        if (rows.isEmpty)
          Text(context.tr('当前没有匹配的会话。', 'No matching conversations.')),
        for (final row in visible)
          WorkPanelAction(
            icon: switch (_lane(row)) {
              _Lane.input => Icons.question_answer_outlined,
              _Lane.working => Icons.timelapse,
              _Lane.resume => Icons.play_circle_outline,
              _Lane.results => Icons.article_outlined,
            },
            label: row.title,
            description: _laneName(context, _lane(row)),
            onPressed: () => _verify(row),
          ),
        if (rows.length > _pageSize)
          Row(
            mainAxisAlignment: MainAxisAlignment.spaceBetween,
            children: [
              IconButton(
                tooltip: context.tr('上一页', 'Previous page'),
                onPressed: page > 0
                    ? () => setState(() => _page = page - 1)
                    : null,
                icon: const Icon(Icons.chevron_left),
              ),
              Text(
                '${page + 1} / ${(rows.length + _pageSize - 1) ~/ _pageSize}',
              ),
              IconButton(
                tooltip: context.tr('下一页', 'Next page'),
                onPressed: (page + 1) * _pageSize < rows.length
                    ? () => setState(() => _page = page + 1)
                    : null,
                icon: const Icon(Icons.chevron_right),
              ),
            ],
          ),
      ],
    );
  }
}
