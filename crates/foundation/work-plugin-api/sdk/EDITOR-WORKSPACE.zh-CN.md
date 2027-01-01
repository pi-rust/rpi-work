# 内存编辑器工作区

[English](EDITOR-WORKSPACE.md) · [类型声明](editor-workspace.d.mts) · [草稿编辑器](../../../../examples/work-plugin-editor-workspace/README.zh-CN.md) · [面板作用域](CLIENT.zh-CN.md)

`createEditorWorkspace` 为协议 1 面板提供可选的同步文档模型。标签页复用 `createWorkspace`，生命周期由子 `PanelScope` 管理。用[示例打包脚本](../../../../examples/work-plugin-editor-workspace/pack.py) 将 `work.mjs`、`workspace.mjs`、`editor-workspace.mjs` 和面板界面一起打入归档。宿主接口、原生编辑器和授权保持不变。每个实例从一篇空文档开始。SDK 不对外发送文档、历史或提案。

## 绑定视图

```js
import {createEditorWorkspace} from './editor-workspace.mjs';

// 在 work-ready 中传入当前面板作用域，每次操作保留返回的视图对象。
const editor = createEditorWorkspace(scope);
let view = editor.snapshot();
view = editor.edit(view, 'a🌱b', 1, 3); // 文本框已提交的输入
const proposal = editor.review(view, '树');
// 用 textContent 显示 proposal.before 和 proposal.after。
// 在另一次可信点击中重新核对控件，并传入原来的两个对象。
view = editor.confirm(view, proposal); // a树b，版本 2
view = editor.undo(view);              // a🌱b，版本 3
```

- `snapshot()` 返回冻结视图，后续操作须传入原对象。正文、选区或活动标签变化时都会生成新视图。`open(view)` 新建空白页，`activate(view,id)` 使用 `view.tabs` 中的标识切换标签。`close(view)` 丢弃当前页及历史，界面应先请用户确认。最后一页不能关闭。标识仅在当前实例内有效。
- `select(view,start,end)` 使用文本框 LF 换行值中的 UTF-16 偏移，从零计数，左闭右开，不能拆开代理对。`edit(view,text,start,end)` 接收已提交的全文和**输入后**的选区。正文每次变化都递增文档版本、增加一步撤销并清空重做。撤销和重做以新版本恢复正文与选区。只改变选区时版本不变。
- `review(view,after)` 预览一次光标处插入、空文本删除或选区替换，同时使上一提案失效。`cancel(view)` 取消，`confirm(view,proposal)` 要求原视图仍有效且提案是当前待确认的原对象。复制对象、跨实例调用、切走再切回、改变选区或重复确认都会被拒绝。点击真实性由面板核验。展示实际修改内容，检查 `isTrusted`，确认前重新核对控件中的正文、选区和替换内容，在输入或开始组字时取消审核。组字期间保留输入控件和候选状态，结束时提交一次。
- `references(view)` 跨所有标签页查找区分大小写的字面匹配，包含重叠结果，返回从 1 开始的行号和 UTF-16 区间。结果只对原视图有效。先 `activate` 再 `select` 即可跳转。示例根据当前视图在面板内绘制小地图和有上限的 JSON 树。
- `dispose()` 或父作用域释放后，模型清空内部引用并拒绝后续操作。界面清理时也应释放自行保留的快照、输入值和渲染结果。关闭标签或卸载面板会丢弃相应数据，无法持久恢复。

## 上限与错误

`editorLimits` 当前允许 8 个标签，每篇文档或替换内容最多 16,384 个 UTF-16 单元，每篇最多 32 步历史，查找选区长度为 1 至 256 个单元，最多返回 128 条，请检查 `truncated`。允许制表符和 LF，拒绝其他 C0/C1 控制字符、DEL、不成对的代理项以及双向嵌入、覆盖和隔离控制字符。

错误以稳定代码同步抛出。`stale` 和 `closed` 表示操作已失效。`unknown`、`lastTab`、`limit` 和 `boundary` 表示标签、容量或历史边界问题。`text`、`range`、`unchanged` 和 `needle` 表示输入不符合要求。界面应显示本地化反馈，根据有效视图恢复显示，失效后重新审核。SDK 不会自动重试修改。
