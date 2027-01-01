# 文件预览与离线评审

[English](plugin-review-lab.md) · [插件](../../examples/work-plugin-review-lab/plugin.json) · [脱敏示例](../../examples/work-plugin-review-lab/panels/client/sample.json) · [桌面槽位](work-plugin-outlets.zh-CN.md)

## 打开文件和评审页签

在本机桌面选择项目，打开右栏「文件」。依次点击两个源文件，点击第一个标签切回该文件，点击标签上的 × 关闭它。若有未保存的修改，按提示处理。右键标签可以固定、重新打开已关闭的文件，或关闭其他、右侧、全部标签。支持文本预览的格式可在「预览」和「源码」之间切换。这些内置功能无需安装插件。

离线评审插件在本机面板内存中处理手动导入的文本。请仅使用脱敏数据。插件没有文件、剪贴板、网络、模型、存储或账号权限。它不会读取当前文件、Git 仓库或 PR，不会发送评论。GitHub 未连接。项目级页签在远程项目中也可能可见，计算仍在本机进行，未向节点请求数据。

从仓库根目录生成归档。需要支持下列槽位和客户端模块的桌面构建，版本范围为 `>=0.1.93, <0.2.0`。旧构建若不识别槽位，可能拒绝安装。

```sh
out=$(mktemp -d "${TMPDIR%/}/review-lab.XXXXXX")
COPYFILE_DISABLE=1 tar --format=ustar -cf "$out/example.review-lab-1.0.0.tar" \
  -C examples/work-plugin-review-lab plugin.json panels/component.json panels/client.json \
  panels/review.html panels/client/review.mjs panels/client/sample.json
printf '%s\n' "$out/example.review-lab-1.0.0.tar"
```

在「设置 → 集成 → 资源目录 → 已安装 → 插件」导入 TAR，核对来源、摘要、`example.review-lab` 和版本 `1.0.0` 后启用。无需授予宿主动作权限。以下入口均打开同一个空白评审页签，三个快捷入口只执行 `openPanel`，不会把所点内容带入面板。

| 入口 | 现有槽位 |
| --- | --- |
| 文件 → 离线评审 | `workspace.editor.tabs` |
| 打开已加载的文本或已解码的图片 → 路径下方的「文件样本」 | `file.preview.actions` |
| 本机 Git 或变更概览显示有效分支名时 → 分支图样本 | `git.branch.actions` |
| 变更 → 仓库摘要下的「离线 PR」 | `review.summary.sections` |

## 试用六项功能

点击「填入示例」检查 JSON，再点击「导入」。也可以粘贴自己的脱敏样本。每次尝试导入都会清除之前的样本和草稿，包括输入无效时。面板不持久化，请在离开前自行保留需要的脱敏文本。「清空全部」会丢弃本次输入、选择、标记和评论。

| 功能 | 操作和可核对的结果 |
| --- | --- |
| D15 文件预览标签 | 在「文件」点击 `src/limit.js` 和 `docs/limit.md` 标签，预览随选择切换。面板显示变更后的纯文本。点宿主的「文件」返回内置文件区。 |
| D16 文件属性 | 查看路径、UTF-8 字节数、行数、Unicode 码点数、换行格式和末行状态。示例 `docs/limit.md` 为 24 字节、2 行。属性从文本计算，未读取磁盘权限或时间戳。 |
| D17 文件比较 | 默认比较同一文件的前后版本。在「比较基准」选择另一文件可将其新版与当前新版逐行比较。`−` 表示基准删除行，`+` 表示当前新增行，`L` 表示相同行。`␊` 和 `␍␊` 区分 LF 和 CRLF。 |
| D18 批量操作 | 在「批量」全选并标为已审阅，再取消全选、勾选一项并标为待审阅。核对选中路径、字节总数和已审阅数量 `2/3`。仅批量更新内存中的审核标记。 |
| D20 Git 分支图 | 在「分支图」查看 4 个提交和 4 条指向父提交的连线。方括号内显示引用名。悬停连线查看提交对。图由样本中的父提交关系生成。 |
| D22 PR 审核 | 在「PR 审核」选择 `docs/limit.md` 的 `+2`，输入评论并点击「保存本地评论」。再次选择同行可修改评论。选择「要求修改」后核对本地草稿中的文件状态、意见和行评论。可移除评论，无法提交或合并。 |

## 样本和验证边界

按示例粘贴不超过 96 KiB 的 UTF-8 JSON。`files` 必填，包含 1 至 24 个 `{path,before,after}`。路径为唯一的相对路径，最多 180 字节，不接受反斜线、冒号、空路径段、`.` 或 `..`。每个版本最多 24 KiB、400 行，空字符串可用于表示空内容。换行用 JSON 转义 `\n` 或 `\r\n`。

可选 `commits` 至多 64 项，每项包含 `id`、`parents`、`refs` 和 `subject`。使用唯一的 7 至 64 位小写十六进制 ID。子提交排在父提交前，每个提交最多 4 个不同的父提交和 4 个引用名。不同提交不得重复使用引用名。可选 `pr` 提供 `title`、`base` 和 `head`，后两项须指向样本中两个不同的提交。标题与提交摘要各最多 120 字节。文件变更由输入者提供，面板无法验证其是否属于这两个提交。无提交或 PR 数据时隐藏对应界面。最多保存 64 条行评论，每条最多 1000 个 UTF-16 码元。

`node tests/e2e/review-lab.cjs` 使用断网 Chromium、桌面桥接脚本和模拟原生消息处理器。已在 macOS Chromium 156.0.8078.4 通过导入、比较、批量标记、父提交连线、行评论、双语、窄屏、恶意输入、旧协议和重挂载检查。除就绪信号外无宿主调用，无页面网络请求。

桌面 `ui-tests` 中的 `native_file_tabs_switch_and_close_without_plugins` 和 `review_lab_file_and_git_clicks_open_only_the_project_editor` 分别覆盖原生标签点击，以及归档解析、真实按钮、移除和重新注册。运行 `cargo test --locked --manifest-path apps/work-desktop/Cargo.toml --features ui-tests --bin work-desktop project_files::plugin_slots::tests`。这些测试使用受控文件和 Git 状态，原生安装和系统 WebView 仍需单独验收。内置帮助中的文件操作保持原样。

本次沿用已有槽位和面板协议 1（OCP-01），限制样本大小并按纯文本呈现（SEC-01、SEC-02、DAT-01），通过离线交互和生命周期测试覆盖边界（QA-01、QA-02、QA-04），双语记录操作和验收范围（GOV-01、GOV-02）。
