# 消息内原生卡片

[English](plugin-message-cards.md) · [示例清单](../../examples/work-plugin-message-cards/plugin.json) · [插件打包说明](work-plugin-spec.zh-CN.md)

示例在已保存的用户消息旁提供发布复核任务，在助手回复旁提供结果表格和趋势图。数据来自插件清单，同一角色的每条消息展示相同的示例数据。

## 离线体验

请使用支持消息卡片的桌面端和安装器。示例声明的版本范围是 `>=0.1.94, <0.2.0`。从仓库根目录执行以下命令，归档中只需要清单。

```sh
COPYFILE_DISABLE=1 tar --format=ustar -cf example.message-cards-1.0.1.tar \
  -C examples/work-plugin-message-cards plugin.json
```

1. 在桌面插件管理中导入并启用归档，打开已有用户消息和助手回复的会话。无需触发模型请求。
2. 点击用户消息旁的**任务**，再点击**复核**折叠子项。选择**分组**，点击 Desktop，翻到第二页查看 History。点击**返回分组**，再点列名按下一列统计。在助手回复旁展开**检查项**，连续点击列标题三次，依次按文本升序、降序排列，再恢复原始顺序。
3. 点击**趋势**切换到图表。再次点击选中的标题即可收起。工作台同时只展开一张卡片。关闭卡片会丢弃本地控件状态。切换会话、禁用插件或替换归档都会使原选择失效。

## 声明卡片

使用版本 2 清单中的 `conversation.message.renderer` 挂载点。将 `scope` 设为 `session`，`tool` 设为 `user` 或 `assistant`。提供一个 `component`，省略 `text`、`action` 和 `metric`。下面的贡献项可在本地切换两个对比页签。

```json
{"type":"ui","id":"compare","title":"结果对比","slot":"conversation.message.renderer","scope":"session","tool":"assistant","component":{"kind":"tabs","items":[{"label":"基线","body":"通过 18 项检查"},{"label":"候选版本","body":"通过 20 项检查"}]}}
```

| 组件 | 限制 |
| --- | --- |
| `pivotTable` | [原生透视表](plugin-tables.zh-CN.md)按一列分组计数，可筛选并分页查看原始行。 |
| `table` | 1–5 列，1–24 行，每行列数一致，单元格为纯文本。 |
| `list`、`tree`、`timeline` | 1–24 项。树从深度 0 开始，每次最多下探一级，最大深度为 4。 |
| `chart` | `bar` 接受 1–96 个有限数值，`line` 接受 2–96 个，绝对值不超过 10¹²。 |
| `tabs`、`segmented` | 2–8 个不同标签，每页展示纯文本。 |

标签和单元格最多 160 个 UTF-8 字节，页签和时间线正文最多 512 字节。宿主仅在当前会话滚动视口内，为带稳定标识的已保存消息挂载控件。待发送消息、流式文本和单独的历史预览不显示卡片。滚出视口后控件可能被回收，排序或折叠状态不保证保留。

## 信任边界与兼容性

宿主显示插件 ID。卡片默认使用静态数据，`{{text}}` 也按字面显示。卡片不会读取消息正文，点击只改变 GPUI 中的本地状态。卡片无法提交表单、执行后台任务、修改草稿、发送消息或批准工具调用。权限审批仍由宿主原有对话框处理。通用 `desktop.setUiItems` 和 `desktop.patchUiItems` 无法覆盖此挂载点。

旧版 `text` 模板保留原有正文投影和可选的 `openPanel` 动作，工具渲染器行为不变。旧宿主会拒绝此挂载点上的组件。发布时请在 `engines.work` 声明支持该功能的最低版本。

## 单条消息的临时更新

[动态复核示例](../../examples/work-plugin-live-card/plugin.json)需要兼容 `>=0.1.94, <0.2.0` 的本机宿主。在仓库根目录执行 `python3 examples/work-plugin-live-card/pack.py > live-card.tar`，导入归档，分别核对并授权 `desktop.takeUiAction` 和 `desktop.publishMessageCard`。展开已保存消息旁的「复核」，点击该消息上方的「关联复核」。在底部面板选择「使用所选消息」，输入公开任务标签，预览 JSON 后点击「更新卡片」。可在面板中恢复此前的草稿，再次发布仍要先预览。清单只在内存中保留，不写入会话或文件。

两个操作均声明 `localOnly: true`。从 `conversation.message.header` 或 `conversation.message.footer` 使用 `runAction` 打开同一插件的会话面板。领取一次动作后，仅稳定的用户消息或已完成的助手回复可返回 `cardReference`。领取结果包含角色和行标识，不包含正文。发布参数示例如下。

```json
{"reference":"<cardReference>","id":"input","expectedRevision":0,"component":{"kind":"table","columns":["任务","状态"],"rows":[["检查文档","完成"]]}}
```

`id` 必须指向本插件为该角色声明的 `table`、`list`、`tree`、`chart` 或 `timeline`，组件类型不变。第一次成功后固定卡片 ID，后续请求使用上次返回的 `revision`。从原始点击起 30 秒内最多更新 16 次。收起卡片只改变展示。隐藏面板、消息列表版本变化、切换会话或连接、替换插件、撤权或超时后恢复清单数据。失败或回执不明时重新选择消息。旧插件无需新增权限，旧宿主会拒绝未知操作。
