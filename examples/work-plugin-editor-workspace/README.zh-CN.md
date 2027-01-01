# 草稿编辑器

[English](README.md) · [编辑器 SDK](../../crates/foundation/work-plugin-api/sdk/EDITOR-WORKSPACE.zh-CN.md)

在桌面项目的中央标签页打开**草稿编辑器**，或在命令面板选择**打开草稿编辑器**。内容由用户手动输入。这个协议 1 示例无需授权，不读取磁盘文件、原生编辑器选区或会话，不发送内容，不调用宿主动作，也不保存数据。**关闭面板会丢失全部草稿。**

## 试用

1. 输入 `{"title":"中文","tags":["中文"]}`，点击 **JSON 树**，展开 `tags`。树使用 `JSON.parse` 语义，重复键保留最后一个值。最多展示 128 个节点，深度上限为 12。解析失败可以继续编辑原文。
2. 点击**新建**，分几行输入 `中文`。点击小地图选中一行，也可聚焦小地图后使用 ↑、↓、Home 和 End。点击**跨文档查找选区**，从结果跳转。查找按字面匹配，选区最多 256 个 UTF-16 单元，不分析语言语义。
3. 输入替换内容，点击**审核修改**。检查草稿编号、版本、选区及带引号的前后文本，换行显示为 `\n`。选择**应用一次**或**取消**。留空可删除选区，无选区时在光标处插入。直接在正文输入会立即修改当前文档。切换标签会清空替换框和审核。
4. 在正文按 Ctrl/Cmd+Z、Ctrl/Cmd+Shift+Z 或点击撤销和重做按钮。中文组字期间保留输入状态，确认后计为一步。**关闭当前页**需要再次确认丢弃。语言按钮可覆盖桌面语言，直到面板卸载。

## 打包与验证

在仓库根目录执行以下命令，需要已安装 Python 3、Node 和仓库使用的 Playwright、Chromium。请用 `pack.py` 内联 SDK，在 `>=0.1.94, <0.2.0` 桌面端的插件管理中导入生成的 TAR。

```sh
out=$(mktemp -d "${TMPDIR%/}/editor.XXXXXX")
python3 examples/work-plugin-editor-workspace/pack.py > "$out/editor.tar"
node --test crates/foundation/work-plugin-api/sdk/editor-workspace.test.mjs
node tests/e2e/editor-workspace.cjs
```

断网测试通过桌面沙箱桥加载已打包的 HTML，驱动 Chromium 组合输入，并验证模拟宿主仅收到就绪握手。桌面原生安装和系统输入法候选窗需另行验证。
