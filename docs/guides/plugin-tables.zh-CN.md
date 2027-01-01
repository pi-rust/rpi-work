# 桌面插件的原生树和表格

[English](plugin-tables.md) · [组件挂载位置](work-plugin-outlets.zh-CN.md) · [插件 SDK](work-plugin-spec.zh-CN.md)

## 选择交互方式

- `tree` 默认展开。点击分支可隐藏后代，重新展开时保留子分支的折叠状态。按前序排列节点，首个根节点的深度为 0，相邻行的深度最多增加 1，最大深度为 4。同名节点可独立折叠。
- `table` 保持只读。表头固定在 GPUI 滚动列表上方，列表只渲染可见行和测量所需的行。
- `tablePreview` 允许用户在 `workspace.tasks.items` 和 `plugin.detail.sections` 中试改数据。它沿用 `table` 的矩形数据结构，并额外检查敏感输入提示。旧宿主会拒绝这一新类型。请在 `engines.work` 中声明兼容的宿主版本，或继续使用 `table`。对 `UiComponent` 进行穷举匹配的 Rust 调用方需增加 `TablePreview` 分支。

以下示例可放入插件清单的 `contributions` 数组。

```json
{
  "type": "ui", "id": "estimate", "title": "工时估算",
  "slot": "workspace.tasks.items", "scope": "project",
  "component": {
    "kind": "tablePreview", "columns": ["任务", "小时"],
    "rows": [["评审", "2"], ["测试", "3"]]
  }
}
```

选择单元格后才会出现输入框。点击「预览」只更新本机显示值，「取消」放弃当前输入，「全部还原」恢复原始表格。预览前请先完成输入法组词。单元格、表头和树节点标签须为非空单行文本，每项最多 160 个 UTF-8 字节。树和表格均支持 1–24 行。表格支持 1–5 列，每行列数必须与表头一致。

编辑器没有提交操作，不会回写数据源，也不会将编辑内容交给插件、工具或会话。请勿输入密钥。预览仅在当前组件挂载期间保留。标题、列名、绑定、连接、安装记录、授权或当前发布实例变化都会使旧预览失效。重复发布相同内容也会重置预览。

## 按真实数据状态展示

获授权的发布方可通过已有的 `desktop.setUiItems` 或 `desktop.patchUiItems` 协议替换同一贡献项。确认结果为空时使用 `empty`，实际加载期间用 `level` 为 `info` 的 `alert`，发生错误时用 `level` 为 `error` 的 `alert`。恢复后重新发布表格。宿主不会推测进度或自动重试。更新被拒绝时保留最近一次有效发布。撤销发布权限后，动态覆盖失效，清单中仍可见的静态组件恢复显示。静态预览无需新增授权。
