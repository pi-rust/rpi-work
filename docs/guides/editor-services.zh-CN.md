# 用本机项目面板提供编辑器建议

[English](editor-services.md) · [示例清单](../../examples/work-plugin-editor-services/plugin.json) · [面板源码](../../examples/work-plugin-editor-services/panels/editor.html) · [SDK 类型](../../crates/foundation/work-plugin-api/sdk/work.d.mts)

## 试用示例

准备 Node 22.13+ 和 [SDK 离线开发环境](../../crates/foundation/work-plugin-api/sdk/DEVELOPMENT.zh-CN.md)，在仓库根目录打包。示例面向 `>=0.1.94, <0.2.0` 的桌面端。`--host` 只检查目标版本，实际安装的桌面端仍须支持编辑器建议能力。

```sh
sdk=crates/foundation/work-plugin-api/sdk
out=$(mktemp -d "${TMPDIR%/}/work-editor.XXXXXX")
node --test "$sdk/editor.test.mjs"
node "$sdk/dev.mjs" pack examples/work-plugin-editor-services --host 0.1.94 --out "$out/editor.tar"
node "$sdk/dev.mjs" check "$out/editor.tar" --host 0.1.94
printf '%s\n' "$out/editor.tar"
```

1. 打开「设置 → 集成 → 资源目录 → 已安装 → 插件 → 导入插件 TAR」，核对 `example.editor-services`、版本 `1.0.0` 和归档摘要，选择「信任并安装」。启用插件，分别授权 `desktop.takeUiAction` 和 `desktop.offerEditorServices`。两项操作均限本机。
2. 在本机项目的源码编辑器中选中 `fn demo() { demo(); }`，点击「分析选区」。在底部面板选择「查看选区分析」，查看声明、另一处同名单词和纯文本预览。直接打开面板时没有可领取的选区。
3. 每次试用都重新点击「分析选区」。输入 `sample` 并选择「建议重命名」，查看两处替换。要试用「清理行尾空白」或「修复首处行尾空白」，让选区包含换行符前的空格。选中 `example ex` 后选择「补全末尾单词」，可以比较整词替换和仅插入后缀。应用前须在宿主中预览并确认，修改缓冲区后另行保存。

示例扫描选区内的单词，识别 `fn`、`def` 和 `function` 声明，并按文件扩展名提供提示。示例不扫描工作区。重命名可能匹配注释或字符串中的同名单词，请逐项核对。面板不调用项目文件、存储或网络接口。

## 在源码行尾预览补全

从左向右选中行尾的 `example ex`，不要选中换行符。点击「分析选区」和「补全末尾单词」，在任一候选旁点「行尾预览」。编辑区会临时切换到完整缓冲区的只读视图，宿主在 `ex` 后以灰色显示 `ample`。可上下滚动查看带行号的源码，长行可单独横向滚动。宿主只绘制可见行，面板不会收到额外源码。

点「返回编辑」可回到原编辑器并恢复焦点和选区。点「审核…」会返回编辑器并打开宿主差异预览。逐页核对后，点「应用到缓冲区」才会修改文本，点「取消」则保留原文。打字和 Tab 都不会接受预览。应用后仍使用原生撤销、重做和保存命令。

每次收到新建议时，行尾预览默认关闭。只有当前可编辑缓冲区中的单项 `completion` 或 `inlineCompletion` 编辑可用，编辑终点必须与行尾光标重合，完整保留原文前缀并追加可见的单行后缀，后缀不能含控制字符。其他编辑保留在建议列表中。光标移开后即使重新选中相同文字，旧请求也会失效，需要重新请求建议。

## 试用本机 LSP

选择包含行尾空白的文本，重新点击「分析选区」，再点「本机 LSP」。检查诊断和格式化建议。也可以选择 Python 的 `def`、Rust 的 `fn` 或 JavaScript 的 `function`，审核展开的函数模板。Python 的 `Path`、`Counter` 和 Rust 的 `HashMap`、`HashSet` 可触发导入建议。导入只插在选区起点，请先选中从第一行开始的代码，再核对文件头、重复导入和同名符号。只在选区内作词法匹配，可能命中注释或字符串。

如果建议包含单行诊断，可点「标记诊断」在源码中显示波浪线。点「隐藏标记」或关闭建议即可移除。多行、空范围和重叠的其他诊断保留在列表中。标记不会修改源码。

示例通过独立的 `MessageChannel` 连接面板内的 LSP 3.17 服务器。每次点击创建一个 `untitled:selection` 文档。只传本次选区和语言标识，使用 UTF-16 行列，返回时转换为文档内的 UTF-8 字节区间。支持 `textDocument/diagnostic`、`textDocument/formatting` 和只含该文档文字编辑的 `textDocument/codeAction` 快速修复。采用 `initialize`、`initialized`、打开、关闭、`shutdown` 和 `exit` 生命周期。5 秒超时或离开面板后停止等待。命令、其他文档、位置越界、拆分代理对和不匹配的请求编号会使本次建议失效。不会启动外部服务器，也不提供通用进程或网络权限。旧面板可继续使用原有建议协议。

## 面板调用

声明项目级 `workspace.bottom.panels` 面板和项目级 `editor.selection.actions` 按钮，使用 `runAction` 指向面板。在 [component.json](../../examples/work-plugin-editor-services/panels/component.json) 中为 `take` 和 `offer` 都设置 `localOnly: true`。通过 SDK 的 `work-ready` 事件取得客户端，每次操作调用一次 `await ctx.call('take', {})`。只有源码选区操作会提供所选源码的 `context.text`、`context.start` 和 `context.end`。其他编辑器点击不提供文档内容。符合条件的点击可在 `UiActionInvocation` 顶层获得 `editorReference`。

```js
// 已检查本次操作，且用户已在面板中做出选择。
const {editorReference: reference, context} = invocation
if (reference && context.kind === 'editorSelection') {
  const range = {start: context.start, end: context.end}
  const items = [{kind: 'hover', title: '选区字节数', range,
    detail: String(range.end - range.start)}]
  const {offered} = await ctx.call('offer', {reference, items})
}
```

`offered` 只表示宿主已接收供展示的建议数。导航和编辑需用户在宿主中继续操作。引用仅在内存中使用一次，一次可提交一批建议。它绑定当前文档、选区、插件、面板、授权和连接。超时、移动光标、改变选区、编辑、断连、撤权或重装都会使旧状态失效。远程连接不支持此能力。如果 `take` 返回 `null`、旧宿主缺少引用或提交结果不明，先检查编辑器与授权，再重新点击。禁止自动重发。

## 数据格式与限制

解析器接受每批最多 64 KiB 的 JSON 对象，包含 1 至 32 个不同的候选。考虑到桌面面板桥接层的限制，示例每次最多提交 16 KiB 的 UTF-8 JSON，超出时请缩小选区。每项都有 `kind` 和非空白 `title`，标题最多 120 个 UTF-8 字节，可选的 `detail` 最多 2,048 字节。每个 `text` 和 `expected` 最多 32 KiB。只传纯文本，禁止双向控制字符和其他控制字符，多行字段允许制表符与换行。未知字段、脚本动作、命令和外部导航目标都会被拒绝。

| 类型 | 数据 |
| --- | --- |
| `formatting`、`completion`、`inlineCompletion`、`quickFix`、`rename` | 提供非空 `edits` 数组。仅 `rename` 可跨同一本机项目已打开的多个源码缓冲区。 |
| `hover`、`diagnostic`、`semanticToken`、`inlayHint`、`codeLens`、`fold` | 提供当前文档的 `range`。提示和 CodeLens 用标题作标签。诊断样式可选 `error`、`warning`、`info`，语义样式可选 `keyword`、`string`、`comment`、`number`、`type`、`function`。 |
| `definition`、`references`、`documentSymbol`、`workspaceSymbol`、`documentLink` | 提供目标 `range`，可指定项目相对路径 `path`。每个目标单独提交一项。 |
| `diff`、`virtualDocument` | 提供纯文本 `text`。差异中用 `-` 和 `+` 标记变动行。 |
| `fileIcon` | 提供项目相对路径 `path`，`style` 取 `file`、`code`、`book`、`test`、`image` 或 `config`。 |
| `language` | `language` 取 `rust`、`python`、`javascript`、`typescript`、`json`、`markdown` 或 `text`。可选 `style` 取 `spaces2`、`spaces4` 或 `tabs`。 |

`{start, end}` 使用原文档的 32 位无符号 UTF-8 字节偏移，含起点，不含终点。JS 在选区内匹配到 `index` 后，用 `context.start` 加上 `new TextEncoder().encode(context.text.slice(0, index)).length` 得到绝对位置。编辑项包含 `{range, expected, text}`，可选 `path`，省略表示当前文档。相对路径使用 `/`，禁止绝对路径、空段或目录穿越。宿主核对字节边界及原文是否与 `expected` 完全相符。插入时起点等于终点，`expected` 为空字符串。同一候选中针对同一文件的编辑不能重叠或共用起点。

### 视图与审核

语义着色、折叠、悬停和提示显示在输入框上方的只读源码片段中。语言和图标用「本页使用」应用到当前标签，在工具栏点「恢复文件图标和语言」撤销。缩进风格供预览参考，保留原生缩进设置。定义和引用由用户点击后定位，未打开的文件会走原有打开流程。批量重命名只允许同一项目已经打开的可编辑缓冲区，所有目标都通过版本与原文检查后才能一起应用。各文件可分别撤销。宿主不会自动保存，保存时仍检查磁盘版本。
