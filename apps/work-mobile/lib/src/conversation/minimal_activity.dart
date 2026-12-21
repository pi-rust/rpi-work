part of 'conversation.dart';

/// The live indicator and the settled disclosure share a compact single line.
class _MinimalActivity extends StatelessWidget {
  const _MinimalActivity({
    required this.turn,
    required this.trace,
    required this.finished,
    required this.open,
    required this.toggle,
    required this.live,
  });

  final MinimalTurn turn;
  final ExecutionTrace trace;
  final Duration? finished;
  final bool open;
  final VoidCallback toggle;
  final bool live;

  String _title(BuildContext context) {
    if (!live) return context.tr('执行过程', 'Activity');
    final tool = turn.activeTool;
    if (tool == null) {
      return turn.thinking
          ? context.tr('正在思考', 'Thinking')
          : context.tr('执行中', 'Working');
    }
    return switch (toolKind(tool.toolName)) {
      ToolKind.shell => context.tr('正在运行命令', 'Running command'),
      ToolKind.read => context.tr('正在读取文件', 'Reading file'),
      ToolKind.write || ToolKind.edit => context.tr('正在编辑文件', 'Editing file'),
      ToolKind.search => context.tr('正在搜索', 'Searching'),
      _ =>
        displayToolName(tool.toolName) ?? context.tr('工具运行中', 'Tools running'),
    };
  }

  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context);
    final count = turn.calls;
    final muted = theme.colorScheme.onSurfaceVariant;
    final style = theme.textTheme.bodySmall?.copyWith(color: muted);
    return Semantics(
      expanded: open,
      button: true,
      child: InkWell(
        key: ValueKey((live ? 'live-process' : 'process-summary', turn.key)),
        borderRadius: workControlRadius,
        onTap: toggle,
        child: ConstrainedBox(
          constraints: const BoxConstraints(minHeight: 40),
          child: Row(
            spacing: 6,
            children: [
              if (live)
                const SizedBox.square(dimension: 14, child: WorkRunningDot())
              else
                Icon(LucideIcons300.clock, size: 14, color: muted),
              Flexible(
                child: Text(
                  _title(context),
                  style: style,
                  maxLines: 1,
                  overflow: TextOverflow.ellipsis,
                ),
              ),
              if (turn.failed)
                Tooltip(
                  message: context.tr('有未成功的工具', 'Some tools failed'),
                  child: Icon(
                    LucideIcons300.circleAlert,
                    color: theme.colorScheme.error,
                    size: 14,
                  ),
                ),
              if (count != 0)
                Flexible(
                  child: Text(
                    context.tr(
                      '$count 次调用',
                      count == 1 ? '1 call' : '$count calls',
                    ),
                    style: style,
                    maxLines: 1,
                    overflow: TextOverflow.ellipsis,
                  ),
                ),
              _ElapsedLabel(
                running: live,
                elapsed: () =>
                    live ? trace.runningDuration : finished ?? turn.duration,
                tenthsUntil: 1,
                label: (_, elapsed) => elapsed == null
                    ? const SizedBox.shrink()
                    : Text(elapsed.compactToolTime, style: style),
              ),
              Icon(
                open ? LucideIcons300.chevronDown : LucideIcons300.chevronRight,
                color: muted,
                size: 14,
              ),
            ],
          ),
        ),
      ),
    );
  }
}
