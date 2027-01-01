# WorkrPi 桌面插件的 174 个界面挂载位置

[English](work-plugin-outlets.md) · **简体中文** · [插件规范](work-plugin-spec.zh-CN.md)

桌面端有 277 个一级槽位，其中 83 个支持原生组件。本页详列 174 个位置，新增的 43 个在第 132–174 项。其余入口见[插件规范](work-plugin-spec.zh-CN.md)。[移动端组件](mobile-plugins.zh-CN.md)另有清单和逐项授权。

给浏览器加一个检查清单入口，可用 `browser.selection.actions` 搭配 `openPanel`。想收集一次练习评审，可在 `review.summary.sections` 放一个原生 `form`。下表列出每个入口的实际位置、是否必须声明动作，以及能否使用 `component`。

槽位决定插件界面出现在哪里。名称以 `providers` 结尾也不会自动注册搜索引擎、模型路由或导入器。内置命令、业务结果和权限检查仍由宿主管理。挂载本身不会向插件传递消息、选区、文件正文、配置或凭据。

## 试用示例

[Review rehearsal 示例](../../examples/work-plugin-outlets/plugin.json)使用 schema 2，`engines.work` 为 `>=0.1.94, <0.2.0`。请使用兼容的桌面端和安装器。在仓库根目录执行以下命令。

```sh
COPYFILE_DISABLE=1 tar --format=ustar -cf example.outlets-1.0.0.tar \
  -C examples/work-plugin-outlets plugin.json panels/component.json panels/receipt.html
```

在本机测试节点打开「设置 → 集成 → 资源目录 → 已安装 → 插件 → 导入插件 TAR」。核对 ID `example.outlets`、版本、摘要和权限后，选择「信任并安装」并启用插件。试用表单时请授权 `desktop.takeUiAction`。[组件清单](../../examples/work-plugin-outlets/panels/component.json)只声明这一项动作，并设置了 `localOnly`。示例不含后台进程和原生资源，不申请浏览器、文件或会话读取权限。

示例使用下表第 1–81 项中的 21 个位置。下表「示例」列标出 12 种原生组件和 `Checklist` 快捷入口。另有三个 `inspector.tabs` 页签，分别显示静态的 **Review guide** 和两类回执。计数、图表和步骤均为固定样例，不反映真实用量、测试结果或通知历史。

1. 在工作台顶栏分别打开「插件窗口」「插件对话框」「插件抽屉」和「通知中心」。应依次看到柱状图、两个页签、Quick/Full 分段切换和三步时间轴。切换视图只改变当前说明文字。
2. 在本机 Git 测试项目打开「变更」，找到评审摘要中的 **Practice only**。输入 `Example B`，选择 `Full` 并勾选复选框。需要时在组件内滚动。只编辑时右栏应保持原样。点「确认发送给插件」后，**Project receipt** 应显示 `Example B`、`Full` 和 `true`，不会发布评审。再打开源码文件的大纲，可试用单个输入框。
3. 在已安装资源详情试用复选框，在供应商管理页试用方案选择框。两者的回执都显示在 **Demo receipt**。只填虚构值。示例不会修改设置或保存提交内容。
4. 选中一个浏览器标签，在页面上方的宿主操作区点 **Checklist**。无论是否在网页中选中文字，**Review guide** 都应显示相同的静态说明。也可在会话内搜索或项目文件搜索中试用同一入口。
5. 关闭回执页签，直接重新打开，不提交新内容，应显示没有待领取的提交。撤销动作授权后，确认表单无法继续发送。停用插件后入口应消失。若找不到控件，请检查已加载版本、当前作用域、本机连接、授权和下表对应的显示条件。

## 清单和事件规则

- 每项写入 `contributions`，填写 `type: "ui"`、唯一的 `id`、`slot`、`title` 和 `scope`。前 81 项中，第 11–20 项只允许 `session`，第 55–69 项只允许 `project`。前 81 项中的其余位置可用 `device`、`project`、`sessionMaybe` 或 `session`。满足作用域要求后，还需打开对应界面并满足行或菜单的显示条件。
- 「动作」表示 `.menu` 或 `.actions` 必须声明 `action`。「标签」可以只展示，也可挂动作。「组件」表示还可声明原生 `component`，第 1–81 项中有 24 个，第 82–131 项中有 28 个。另有八个支持组件的槽位，分别为 `conversation.message.renderer`、 `node.status.items`、 `conversation.subagent.tree`、`conversation.goal.status`、`editor.diagnostics`、`git.review.sections`、`workspace.tasks.items` 和 `plugin.detail.sections`。
- 只需导航时，用 `{"type":"openPanel","target":"guide"}` 打开同插件、作用域允许的面板。浏览器以外的入口显式触发 `runAction` 时，可领取带 `kind: "outlet"` 的上下文。宿主可能提供 `instance`，仅将它当作实例标识使用，不赋予资源访问权限。独立工作区窗口只放静态展示内容。
- `input`、`select`、`checkbox` 和 `form` 需静态声明 `runAction`，目标是同插件、同作用域的交互面板，示例使用 `inspector.tabs`。浏览器槽位和独立工作区窗口不能提交表单。每个表单最多六个字段，ID 不重复。单行输入最多 256 个 UTF-8 字节，禁止收集凭据。选择框提交选项字符串，复选框提交布尔值。
- 确认后，[回执页](../../examples/work-plugin-outlets/panels/receipt.html)先声明协议版本 1，校验父窗口、初始化消息、协议版本和唯一传入的端口，然后通过端口调用一次 `take`。返回对象包含 `action`、`slot` 和 `context`。没有待领取项时返回 `null`。页面核对来源和字段后以纯文本显示。

上述评审练习确认后，领取的对象如下。

```json
{
  "action": "practice-review",
  "slot": "review.summary.sections",
  "context": { "kind": "form", "fields": { "label": "Example B", "plan": "Full", "checked": true } }
}
```

## 会话

| # | 槽位 | 类型 | 实际挂载位置 | 示例 |
| --- | --- | --- | --- | --- |
| 1 | `session.tab.decorations` | 标签 | 会话标签栏中每个已打开的会话标签旁。 | — |
| 2 | `session.history.actions` | 动作 | 悬停或聚焦历史时间轴刻度，显示在预览卡片正文下方。 | — |
| 3 | `session.history.decorations` | 标签 | 同一预览卡片顶部，在消息摘要上方。 | — |
| 4 | `session.fork.actions` | 动作 | 可见会话行的主菜单内，位于内置项之后。打开插件不会创建分支。 | — |
| 5 | `session.filter.providers` | 标签 | 会话筛选菜单的内置选项下方，不改变节点的活动筛选条件。 | — |
| 6 | `session.capabilities.sections` | 组件 | 会话能力概览中，位于当前访问控制项之后。 | `metric` |
| 7 | `session.result.actions` | 动作 | 启用完成提醒且有结果提示时，显示在会话结果提醒卡上。 | — |
| 8 | `session.archive.actions` | 动作 | 归档列表中每条已归档会话所在行。 | — |
| 9 | `session.export.providers` | 标签 | 会话行主菜单的分支入口旁，挂载本身不会导出会话记录。 | — |
| 10 | `session.import.providers` | 标签 | 归档列表开头，列表为空时也可显示。 | — |

## 对话 · 仅 `session`

| # | 槽位 | 类型 | 实际挂载位置 | 示例 |
| --- | --- | --- | --- | --- |
| 11 | `conversation.search.actions` | 动作 | 打开会话内搜索后，显示在搜索栏末尾。 | `Checklist` |
| 12 | `conversation.search.providers` | 标签 | 同一搜索栏中，位于插件搜索动作之前。查询词和选中结果留在宿主。 | — |
| 13 | `conversation.bookmarks` | 组件 | 每条用户和助手消息的附加行，可放插件书签。 | — |
| 14 | `conversation.annotations` | 组件 | 同一消息附加行，可放插件批注。 | — |
| 15 | `conversation.references` | 组件 | 同一消息附加行，可放插件提供的资料说明。 | — |
| 16 | `conversation.citations` | 组件 | 同一消息附加行，可放插件提供的引用说明。 | — |
| 17 | `conversation.translation` | 组件 | 同一消息附加行，可放译文视图。翻译功能需另行实现。 | — |
| 18 | `conversation.compaction.after` | 组件 | 出现上下文压缩记录时，显示在该记录之后。 | `alert` |
| 19 | `conversation.error.actions` | 动作 | 对话失败记录行或输入区错误提示条内。 | — |
| 20 | `conversation.streaming.status` | 标签 | 仅在助手消息仍在流式生成时显示。 | — |

## 资源、技能、MCP 和扩展

| # | 槽位 | 类型 | 实际挂载位置 | 示例 |
| --- | --- | --- | --- | --- |
| 21 | `resource.card.actions` | 动作 | 资源目录和已安装资源卡片的插件操作区。 | — |
| 22 | `resource.card.decorations` | 标签 | 上述卡片的插件操作之前。 | — |
| 23 | `resource.detail.sections` | 组件 | 展开已安装资源详情后，显示在资源信息和操作区之后。 | `checkbox` |
| 24 | `resource.install.review` | 组件 | 资源目录可编辑的复核页或非移除类安装表单中，位于确认操作上方。宿主警告和确认流程保留。 | — |
| 25 | `resource.update.actions` | 动作 | 有更新提示的资源卡片上，或详情中可用的手动更新动作旁。 | — |
| 26 | `resource.configuration.actions` | 动作 | 资源配置工具栏和快捷配置视图中。 | — |
| 27 | `skill.preview.actions` | 动作 | 已安装技能详情的操作区。 | `Checklist` |
| 28 | `skill.test.actions` | 动作 | 技能预览入口旁，不会自动执行测试。 | — |
| 29 | `mcp.server.actions` | 动作 | 本机 MCP 设置中各服务器的操作区。 | — |
| 30 | `mcp.server.status` | 标签 | 该服务器状态文字下方。 | — |
| 31 | `mcp.tool.actions` | 动作 | 同一服务器行，尚未发现工具时也可显示。入口只关联服务器上下文。 | `Checklist` |
| 32 | `extension.detail.sections` | 组件 | 已安装扩展详情中，位于通用资源详情区之后。 | `Checklist` |

## 供应商、模型和输入区

| # | 槽位 | 类型 | 实际挂载位置 | 示例 |
| --- | --- | --- | --- | --- |
| 33 | `provider.card.actions` | 动作 | 模型设置中供应商卡片的操作区。 | — |
| 34 | `provider.card.decorations` | 标签 | 供应商卡片标题旁。 | — |
| 35 | `provider.detail.sections` | 组件 | 供应商管理页头部的独立行。 | `select` |
| 36 | `provider.usage.providers` | 组件 | 同一页头的供应商名称附近。用量数据由插件提供。 | `sparkline` |
| 37 | `model.row.actions` | 动作 | 供应商列表或模型编辑页中已有的模型行。 | — |
| 38 | `model.row.decorations` | 标签 | 模型行的插件操作之前。 | — |
| 39 | `model.picker.sections` | 组件 | 打开输入区模型选择器后，位于列表下方，不占用键盘可选行。 | `empty` |
| 40 | `model.routing.providers` | 组件 | 同一附加区，可展示路由建议，不改变已选模型。 | — |
| 41 | `model.benchmark.actions` | 动作 | 与模型行的其他操作并列，不会自动启动评测。 | — |
| 42 | `composer.model.actions` | 动作 | 输入区工具栏的模型和思考等级控件旁。 | `Checklist` |

## 浏览器

这些位置跟随选中的标签。下文的「页面操作栏」指网页上方的宿主操作区，平铺模式也使用该区域。动作只允许通过 `openPanel` 打开作用域允许的 `inspector.tabs`。读取或控制网页另需相应能力和绑定校验。示例只打开普通文本页签。

| # | 槽位 | 类型 | 实际挂载位置 | 示例 |
| --- | --- | --- | --- | --- |
| 43 | `browser.tab.menu` | 动作 | 当前选中浏览器标签的右键菜单内。 | — |
| 44 | `browser.tab.decorations` | 标签 | 浏览器标签栏中已选标签旁。 | — |
| 45 | `browser.context.menu` | 动作 | 页面操作栏中的宿主菜单入口，不接管网页原生右键菜单。 | — |
| 46 | `browser.selection.actions` | 动作 | 页面操作栏中的选区菜单入口，由用户点击触发。无选区时也可显示，不直接传递选中文字。 | `Checklist` |
| 47 | `browser.page.actions` | 动作 | 页面操作栏的当前页入口。 | — |
| 48 | `browser.address.actions` | 动作 | 页面操作栏的地址相关入口，地址输入框仍由宿主管理。 | — |
| 49 | `browser.download.actions` | 动作 | 页面操作栏的下载入口，不依赖下载事件。 | — |
| 50 | `browser.bookmarks.providers` | 标签 | 页面操作栏的插件书签入口。 | — |
| 51 | `browser.history.actions` | 动作 | 页面操作栏的插件历史入口。 | — |
| 52 | `browser.profile.actions` | 动作 | 浏览器标签栏的账号容器选择器旁。 | — |
| 53 | `browser.inspector.sections` | 组件 | 网页下方可滚动的原生组件区，不授予开发者工具访问权限。 | — |
| 54 | `browser.screenshot.actions` | 动作 | 页面操作栏的截图入口，打开面板不会截取图像。 | — |

## 编辑器、文件、Git 和评审 · 仅 `project`

在当前项目中打开源码。第 55–58 项共用正文上方的光标伴随行，打开大纲后该行位于大纲下方。它随光标或选中行变化。行号栏、正文绘制、选区和输入法仍由原生编辑器处理。

| # | 槽位 | 类型 | 实际挂载位置 | 示例 |
| --- | --- | --- | --- | --- |
| 55 | `editor.gutter` | 标签 | 伴随行的行号提示之前，跟随光标所在行。 | — |
| 56 | `editor.inline.decorations` | 标签 | 行号提示之后，跟随选中行范围或当前行。 | — |
| 57 | `editor.hover` | 标签 | 伴随行末尾，悬停或聚焦编辑器时显示，不向源码词元注入浮窗。 | — |
| 58 | `editor.codelens` | 标签 | 伴随行的行内标记之后，跟随光标所在行。 | `Checklist` |
| 59 | `editor.outline.providers` | 组件 | 已打开的文件大纲内，符号加载中或语言没有解析器时也可显示。 | `input` |
| 60 | `file.search.actions` | 动作 | 项目文件搜索框下方、结果列表上方。 | `Checklist` |
| 61 | `file.history.actions` | 动作 | 当前文件的历史页头部。 | — |
| 62 | `file.history.decorations` | 标签 | 文件历史中具有有效提交 ID 的记录旁。 | — |
| 63 | `git.history.actions` | 动作 | Git 面板的提交历史中，位于当前本机项目的有效提交行。 | `Checklist` |
| 64 | `git.branch.actions` | 动作 | 变更或 Git 概览中，存在可用分支名时显示。 | — |
| 65 | `git.conflict.actions` | 动作 | 变更列表中有冲突的文件行。 | — |
| 66 | `git.worktree.actions` | 动作 | 变更或 Git 面板中的当前仓库概览。 | — |
| 67 | `review.comment.actions` | 动作 | 当前差异行的「行内反馈」对话框内，核验期间隐藏，不用于页面批注。 | — |
| 68 | `review.comment.providers` | 组件 | 选中文件且当前差异可用时，显示在文件标题下方。 | — |
| 69 | `review.summary.sections` | 组件 | 变更面板中，位于仓库摘要和分支操作下方、可滚动评审区上方。 | `form` |

## 工作台

有可见贡献时，工作台顶栏显示对应的启动按钮。窗口、对话框、抽屉和通知中心均为宿主原生组件承载区，不能作为 HTML 面板目标。

| # | 槽位 | 类型 | 实际挂载位置 | 示例 |
| --- | --- | --- | --- | --- |
| 70 | `workspace.titlebar.actions` | 动作 | 工作台顶栏的原生区域启动按钮旁。 | — |
| 71 | `workspace.window` | 组件 | 点「插件窗口」，在宿主管理的独立窗口中展示静态内容。 | `chart` |
| 72 | `workspace.modal` | 组件 | 点「插件对话框」，在居中的原生对话框内显示。 | `tabs` |
| 73 | `workspace.drawer` | 组件 | 点「插件抽屉」，在右侧原生抽屉内显示。 | `segmented` |
| 74 | `workspace.split.actions` | 动作 | 分栏标题行的关闭按钮之前。 | — |
| 75 | `workspace.layout.presets` | 标签 | 导航侧栏标题下方。应用布局需要另行实现。 | — |
| 76 | `workspace.dashboard.cards` | 组件 | 欢迎页或空工作台中，位于欢迎区贡献之后。 | — |
| 77 | `workspace.welcome.sections` | 组件 | 同一区域的仪表盘卡片之前。 | — |
| 78 | `workspace.quickpick.providers` | 标签 | 工作台搜索对话框中，位于输入框和结果列表之间。 | — |
| 79 | `workspace.search.result.actions` | 动作 | 工作台搜索的每条结果旁，查询词和结果文案留在宿主。 | — |
| 80 | `workspace.activitybar.items` | 标签 | 工作台活动栏底部。 | — |
| 81 | `workspace.notification.items` | 组件 | 点顶栏铃铛打开「通知中心」，内容显示在右侧原生面板内，不发送系统通知。 | `timeline` |

## 输入区 · `project` 或 `session`

第 82–131 项均支持按授权更新展示。`openPanel` 和 `openSettings` 用于导航。`runAction` 需目标面板获授 `desktop.takeUiAction`。`runWorker` 仅限本机项目后台的 `project` 和 `session` 入口。远端离线时，`device` 入口仍可用 `openPanel` 或 `openSettings` 做静态导航。点击不会附送草稿、工具参数、成员资料或文件正文。

| # | 槽位 | 类型 | 实际挂载位置 | 示例 |
| --- | --- | --- | --- | --- |
| 82 | `composer.send.menu` | 动作 | 展开运行按钮旁的「发送选项」，再选择插件操作。不会代按发送。 | — |
| 83 | `composer.preflight.sections` | 组件 | 输入框上方的「发送前检查」。草稿有内容且输入法已完成组词时显示。检查建议不阻止发送。 | — |
| 84 | `composer.paste.actions` | 动作 | 输入框上方点「粘贴」组中的入口。插件收不到剪贴板或粘贴事件。 | — |
| 85 | `composer.voice.actions` | 动作 | 输入框上方的「语音」组。点击不授予录音权限。 | — |
| 86 | `composer.draft.actions` | 动作 | 草稿有内容且输入法已完成组词时，在输入框上方点「草稿」组中的入口。 | — |
| 87 | `composer.context.providers` | 组件 | 在「上下文来源」打开插件。收到候选后选一项预览，再点「确认追加到草稿」。 | — |
| 88 | `composer.token.budget` | 组件 | 输入框上方的「用量预算」组。查看插件估算值，不改变模型限额。 | — |
| 89 | `composer.drop.handlers` | 标签 | 拖入外部文件后在「待添加文件」行选择操作或取消。仅点宿主的「添加为附件」才读取附件，插件收不到拖入路径。 | — |

## 执行与回复 · 仅 `session`

工具入口随具体调用显示。委派包括 `delegate_task`、`subagent`、`spawn_agent` 和 `action` 为 `run` 的 `agent_flow`。

| # | 槽位 | 类型 | 实际挂载位置 | 示例 |
| --- | --- | --- | --- | --- |
| 90 | `conversation.agent.header` | 组件 | 委派工具卡的子智能体树之前。`agent_flow` 仅在 `run` 时显示。 | — |
| 91 | `conversation.agent.actions` | 动作 | 在同一卡片的子智能体树之后点操作。计划预览不算委派。 | — |
| 92 | `conversation.tool.arguments` | 组件 | 展开工具详情，切到「调用参数」页，在参数内容前查看说明。 | — |
| 93 | `conversation.tool.error` | 组件 | 查看失败的工具调用下的入口，折叠活动时仍按调用区分。 | — |
| 94 | `conversation.tool.running` | 组件 | 仅在当前在线执行中的工具调用下显示。历史预览和已结算回合不显示。 | — |
| 95 | `conversation.turn.header` | 组件 | 在对话回合首行上方查看，排队中尚未进入对话的消息除外。 | — |
| 96 | `conversation.turn.changes` | 组件 | 在回合的文件变更面板下方、回复操作之前查看。 | — |
| 97 | `conversation.checkpoint.actions` | 动作 | 在成功完成的 `checkpoint` 或执行 `checkpoint` 的 `durable` 调用下点击。不会恢复检查点。 | — |
| 98 | `conversation.handoff.actions` | 动作 | 在成功完成的委派、`handoff` 或 `transfer_to_agent` 调用下选择动作。 | — |
| 99 | `conversation.question.actions` | 动作 | 在待回答的提问卡或对话框内点击。答案仍须通过宿主提交。 | — |
| 100 | `conversation.btw.actions` | 动作 | 打开旁路提问面板后选择入口。问题内容不会传给插件。 | — |
| 101 | `conversation.response.rating` | 标签 | 在回合结束处已保存的助手回复末段显示。流式输出期间不显示，评价由插件处理。 | — |

## 文件树与源码 · 仅 `project`

切到「源码」才有源码操作栏和状态栏。实例标识可含项目相对路径、`#L行号` 或行范围。入口只展示内容或触发已声明的动作，不会启动语言服务、读取缓冲区、改写文件或自动跳转。

| # | 槽位 | 类型 | 实际挂载位置 | 示例 |
| --- | --- | --- | --- | --- |
| 102 | `file.tree.providers` | 组件 | 「文件」树顶部，位于文件操作表单之后、筛选栏之前。不会替换项目目录。 | — |
| 103 | `file.tree.filters` | 组件 | 点「筛选文件路径」按路径片段或 `*.rs` 等后缀筛选已加载行。按 Esc 清除，查询词留在宿主。 | — |
| 104 | `file.tree.drop.actions` | 动作 | 拖入外部文件后，在文件树顶部选择操作或关闭。宿主不保留或转发拖入路径，也不导入文件。 | — |
| 105 | `file.preview.actions` | 动作 | 在「文件」或「变更」打开有效项目文本或已解码图片，在路径操作之后点击。 | — |
| 106 | `file.create.providers` | 组件 | 在可写的已加载目录或项目根目录打开新建文件表单。插件可获目录标识，收不到拟用文件名，也不能代为提交。 | — |
| 107 | `editor.statusbar` | 组件 | 在源码编辑器底部查看当前行或所选行范围旁的入口。 | — |
| 108 | `editor.breadcrumb.actions` | 动作 | 已打开项目文本或图片时，在路径操作行的预览动作之前点击。 | — |
| 109 | `editor.find.actions` | 动作 | 在源码操作栏选择插件或点宿主的「在文件中查找」。插件只能获得路径标识。 | — |
| 110 | `editor.format.providers` | 组件 | 源码可写且未在保存时，可在操作栏查看针对当前行或所选行的建议。 | — |
| 111 | `editor.completion.providers` | 组件 | 源码可写且未在保存时，可在操作栏查看光标行建议，不会自动插入。 | — |
| 112 | `editor.definition.providers` | 组件 | 在源码操作栏点当前行或所选行对应的入口。宿主不解析符号。 | — |
| 113 | `editor.references.providers` | 组件 | 在源码操作栏查看当前行或所选行对应的插件内容。宿主不建立引用索引。 | — |

## 节点与协作 · 仅 `device`

打开「设置 → 工作协同」，在主页、本机设置或远程设备页查看当前节点。在本机打开共享邀请列表查看协作项。编辑授权、显示邀请链接或列表刷新期间，协作项隐藏。实例标识不含地址、令牌或成员姓名。

| # | 槽位 | 类型 | 实际挂载位置 | 示例 |
| --- | --- | --- | --- | --- |
| 114 | `node.connection.sections` | 组件 | 「节点插件」区连接状态下方。同步中仍可查看，断线时收起。 | — |
| 115 | `node.health.sections` | 组件 | 在同一区域的连接详情后查看。同步中不代表访问权限已确认。 | — |
| 116 | `node.monitor.items` | 组件 | 节点就绪且有当前会话或远端探测延迟时，在健康信息后查看。 | — |
| 117 | `node.resource.actions` | 动作 | 仅节点就绪时可从「节点插件」选择操作。资源修改仍需独立权限。 | — |
| 118 | `collaboration.member.actions` | 动作 | 在本机共享邀请列表下方的「协作插件」按设备序号选择有效授权。 | — |
| 119 | `collaboration.activity.items` | 组件 | 当前共享会话已有活动记录时，在「当前共享会话」下查看。 | — |
| 120 | `collaboration.session.actions` | 动作 | 当前会话已就绪且至少一份有效授权明确覆盖它时，在「当前共享会话」下点击。 | — |
| 121 | `collaboration.presence.items` | 组件 | 仅远程工作台已就绪时，在「节点插件」区查看。表示当前连接，不代表已授权设备都在线。 | — |

## 系统入口与工作区 · 仅 `device`

系统菜单入口位于 macOS 菜单栏、Windows 托盘和兼容的 Linux 托盘。macOS 和 Windows 的通知点击回调可打开工作台通知面板。Linux 请用顶栏铃铛。系统入口不会直接执行插件动作，仍需在工作台点选。

| # | 槽位 | 类型 | 实际挂载位置 | 示例 |
| --- | --- | --- | --- | --- |
| 122 | `tray.menu` | 动作 | 点顶栏插头或系统菜单的「插件操作与状态…」，再在工作台中选择动作。 | — |
| 123 | `tray.status.items` | 标签 | 在同一面板「插件状态」下查看标签。不改系统托盘图标。 | — |
| 124 | `notification.actions` | 动作 | 点顶栏铃铛，在通知中心选择动作。无遮挡时也可从会话结果提醒或工作台提示旁点击。 | — |
| 125 | `workspace.startup.items` | 组件 | 顶栏下方的「启动提示」。关闭后在本工作台保持隐藏。 | — |
| 126 | `workspace.shutdown.review` | 组件 | 点顶栏「退出前检查」查看建议。「退出 WorkrPi」走正常退出流程。直接退出无需经过此面板。 | — |
| 127 | `workspace.recovery.actions` | 动作 | 在「最近使用与恢复」面板点击。本机节点不可用或远端离线时，顶栏下也显示入口。 | — |
| 128 | `workspace.shortcut.groups` | 组件 | 在设置的快捷键页查看「插件快捷键」分组，位于工作台快捷键之前。此处不注册按键。 | — |
| 129 | `workspace.recent.items` | 组件 | 点顶栏时钟打开「最近使用与恢复」，查看恢复操作上方的插件内容。 | — |
| 130 | `workspace.global.status` | 组件 | 在工作台主体下方的「工作区状态」栏查看。 | — |
| 131 | `settings.search.providers` | 组件 | 在设置中输入搜索词后，查看结果列表末尾的「插件搜索来源」。插件收不到查询词。 | — |

## 模型、会话、开发工具与市场

兼容名称 `model.row.badges` 和 `provider.details.sections` 分别解析为 `model.row.decorations` 和 `provider.detail.sections`，序列化仍用原名。`model.row.actions`、`workspace.activitybar.items` 和 `workspace.welcome.sections` 继续使用原有位置。以下各行的作用域为固定值。所有 `actions` 位置都要声明操作。匿名实例仅用于核对当前目标，无法借此领取正文、选区、命令、参数或账号信息。

| # | 槽位 | 类型 | 位置 | 作用域 |
| --- | --- | --- | --- | --- |
| 132 | `model.picker.header` | 组件 | 输入框模型选择器顶部，沿用公开模型标识。 | `device` |
| 133 | `model.picker.footer` | 组件 | 模型选择器底部的路由建议之后。 | `device` |
| 134 | `model.parameters.sections` | 组件 | 编辑已保存的模型时，位于上下文和最大输出参数后。 | `device` |
| 135 | `model.cost.items` | 组件 | 模型编辑表单的测试费用提醒后，不请求推理。 | `device` |
| 136 | `provider.row.actions` | 动作 | 设置中的模型服务商名称旁。 | `device` |
| 137 | `provider.status.items` | 组件 | 服务商列表行的状态区。 | `device` |
| 138 | `provider.health.actions` | 动作 | 服务商管理页的连接与授权按钮旁。 | `device` |
| 139 | `provider.setup.providers` | 组件 | 添加服务商时，在可写目录的模式选择器之前。 | `device` |
| 140 | `agent.list.actions` | 动作 | 智能体设置中的后端列表上方。 | `device` |
| 141 | `agent.row.badges` | 标签 | 后端行的标记，非内置条目使用匿名键。 | `device` |
| 142 | `agent.details.sections` | 组件 | 展开内置智能体的配置详情。 | `device` |
| 143 | `agent.template.providers` | 组件 | 智能体列表的添加入口旁。 | `device` |
| 144 | `agent.runtime.items` | 组件 | 展开的内置智能体运行信息区域。 | `device` |
| 145 | `agent.history.actions` | 动作 | 会话上下文中的会话信息之后。 | `session` |
| 146 | `tool.registry.actions` | 动作 | 当前会话能力的工具列表。 | `session` |
| 147 | `tool.row.badges` | 标签 | 当前会话能力中的工具行，使用匿名行标识。 | `session` |
| 148 | `tool.permission.sections` | 组件 | 当前会话能力中动态工具的授权区域。 | `session` |
| 149 | `tool.test.actions` | 动作 | 工具详情中的测试操作，不会自动运行。 | `session` |
| 150 | `tool.schema.providers` | 组件 | 已确认的工具定义区域，不传递参数。 | `session` |
| 151 | `context.source.providers` | 组件 | 输入框的会话来源区。提交上下文需单独授权并由用户确认。 | `session` |
| 152 | `context.item.actions` | 动作 | 选中候选文本后的预览区，使用匿名键。 | `session` |
| 153 | `context.memory.sections` | 组件 | 输入框扩展区的会话记忆。 | `session` |
| 154 | `context.budget.items` | 组件 | 会话上下文用量旁。 | `session` |
| 155 | `context.compression.actions` | 动作 | 会话支持压缩时的用量区域。不会触发自动压缩。 | `session` |
| 156 | `context.reference.actions` | 动作 | 输入框文件引用标签组，标识不含路径和正文。 | `session` |
| 157 | `terminal.toolbar.actions` | 动作 | 开发工具的终端页工具栏。 | `project` |
| 158 | `terminal.tab.actions` | 动作 | 在终端页选中已观察到的命令调用标签。 | `project` |
| 159 | `terminal.selection.actions` | 动作 | 点击输出行号选择一行，按 Shift 扩选。插件不接收选中的文字。 | `project` |
| 160 | `terminal.output.actions` | 动作 | 选中的调用有可读文本输出时显示。 | `project` |
| 161 | `terminal.status.items` | 组件 | 当前所选终端调用的状态旁。 | `project` |
| 162 | `terminal.profile.providers` | 组件 | 终端页的配置区域。没有运行记录时也可查看。 | `project` |
| 163 | `debug.toolbar.actions` | 动作 | 在调试页选择已观察到的工具调用。 | `project` |
| 164 | `debug.variable.actions` | 动作 | 在调试页选择顶层参数名。插件不接收参数名或值。 | `project` |
| 165 | `test.explorer.providers` | 组件 | 测试页的探索区域，尚未运行测试时也能打开。 | `project` |
| 166 | `test.result.actions` | 动作 | 选中已完成或失败的测试调用。 | `project` |
| 167 | `test.coverage.items` | 组件 | 所选测试结果旁，覆盖率由插件提供。 | `project` |
| 168 | `market.category.providers` | 组件 | 版本市场的来源和筛选条件之间。 | `device` |
| 169 | `market.plugin.actions` | 动作 | 版本列表的归档卡片底部，目标随来源和筛选变化失效。 | `device` |
| 170 | `market.details.sections` | 组件 | 下载后展开待审核归档的详细信息。 | `device` |
| 171 | `market.review.items` | 组件 | 待审核归档的第三方提示区域，授权由宿主确认。 | `device` |
| 172 | `market.install.providers` | 组件 | 市场的来源选择区下方，不触发自动安装。 | `device` |
| 173 | `workspace.profile.actions` | 动作 | 设置的常规页面，位于工作区标题下。 | `device` |
| 174 | `workspace.command.providers` | 组件 | 在搜索与操作中查看插件命令。搜索词不会传给插件。 | `device` |
