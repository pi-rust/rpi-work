# WorkrPi 插件可视化工作台

[English](LAYOUT.md) · [插件工作室](STUDIO.zh-CN.md) · [SDK 环境准备](DEVELOPMENT.zh-CN.md)

使用可信源码、Node 22.13+ 和已锁定的 Rust 离线依赖。已有有效源目录（含面板项目）即可启动。也可在仓库根目录建立临时示例。

```sh
sdk=crates/foundation/work-plugin-api/sdk
scratch=$(mktemp -d "${TMPDIR%/}/cards.XXXXXX")
node "$sdk/dev.mjs" init "$scratch/demo" --id example.demo --template card
node "$sdk/dev.mjs" studio "$scratch/demo" --against 1.0.0
```

打开私有回环地址，点击**可视化工作台**。原有归档首页和清单编辑器仍可使用。界面根据浏览器语言显示简体中文或英文。tar 模式只读，校验和下载需使用源目录。请勿分享地址，结束时按 Ctrl+C。

## 设计卡片工程

1. 填写由小写标识符组成的插件 ID（可用点分段）、名称和 `主版本.次版本.修订号` 格式的稳定版本。初始草稿为空，独立于源插件。切换视图、断开连接或替换源文件会清空草稿。
2. 点击分区图的**任务**添加进度卡片。可按名称、正式槽位、别名或作用域搜索 18 个预设位置，仅展示当前源码已注册的位置。完整注册表见**槽位**。每个预设固定使用设备、项目或会话作用域之一。
3. 把 **+ 徽章**拖到**目标状态**。点击组件可添加到当前选中位置，未选中时使用首个可用预设。把卡片拖到分区可更换位置，拖到另一张卡片可调整顺序。键盘操作可聚焦卡片标题按钮，按 Enter 选中，再使用**位置**、**上移**、**下移**或**移除**。清单 `order` 从零开始。桌面宿主决定各位置的显示时机。
4. 选中进度卡片并绑定 `build.percent`，再给徽章绑定 `build.state`。切换**构建阶段**即可观察两张卡片联动。点击**追加阶段**将当前阶段加入最多 32 步的模拟流程，**撤销阶段**移除末步。点击**单步预览**逐步查看，结束后回到开头。箭头指向下一步。流程不会运行任务。
5. 展开**生成的 plugin.json**核对内容。点击**校验并下载源码**，或先点击**校验工程**查看结果。两者均调用现有检查器，主宿主通过且 SHA-256 一致时才允许下载。附加 `--against` 版本单独显示结果。编辑工程或切换模拟阶段后须重新校验。

| 组件 | 可编辑值 | 模拟字段 |
| --- | --- | --- |
| 进度 | 0 至 100 的整数 | `build.percent` |
| 徽章 | 标签 | `build.state`、`build.tasks` |
| 指标 | 标签和值 | 值可绑定 `build.tasks`、`build.state` |
| 提示、空状态 | 消息，提示还可选级别 | `build.state` |
| 列表 | 1 至 24 项，每行一项 | `build.steps` |

只提供固定本地样例。切回**静态值**可恢复手动输入。导出时保存当前显示的字面值，插件不含表达式、实时绑定或流程定义。最多 32 张卡片。按 UTF-8 计算，ID 和版本各限 64 字节，名称和标题各限 120 字节，单元格限 160 字节，消息限 512 字节，请求和清单各限 64 KiB。除列表换行分项外，使用单行文本。

## 下载与校验

- `project.tar` 包含 `plugin/plugin.json`、`plugin.test.mjs`、`README.md`、`LISTING.md`、`PERMISSIONS.md` 和 `acceptance.json`。固定的 Node 测试检查结构、身份、顺序和位置，需自行复核后手动运行。文档与测试应保留在 `plugin/` 外。
- `plugin.tar` 是经校验的 POSIX ustar 插件，仅含 `plugin.json`。也可单独下载清单和报告。摘要对应 `plugin.tar`。报告记录宿主矩阵、声明位置、空权限与依赖列表，并标记测试未执行、未签名。它无法确认实际桌面布局或历史二进制兼容性。

将 `project.tar` 解压到新目录后，把 `project` 设为该目录路径。在仓库根目录使用上面的 `sdk` 变量运行以下命令。如果启动时覆盖了默认宿主版本，请用 `--host` 指定 `acceptance.json` 中的主宿主版本。

```sh
node --test "$project/plugin.test.mjs"
node "$sdk/dev.mjs" check "$project/plugin"
node "$sdk/dev.mjs" pack "$project/plugin" --out "$scratch/plugin.tar"
```

工作台通过现有同源 `validate` 路由，以带版本的 JSON 数组提交生成的卡片值和工程属性。服务核对源快照版本，在内存中重建独立归档，仅返回校验元数据。浏览器独立生成相同的归档。请勿填写敏感内容。工作台不导入拖入的文件，不执行生成的测试或插件脚本，不在服务端写入工程，不安装、上传、签名、发布或运行推理。

离线回归需仓库已有的 Playwright 和 Chromium，运行 `node --test "$sdk/layout.test.mjs" "$sdk/dev/studio.browser.mjs"`。浏览器测试默认使用模拟检查器，设置 `WORK_SDK_CONTRACT=1` 才使用 Rust。独立的 `dev/studio.contract.mjs` 套件需要 Rust 工具链。
