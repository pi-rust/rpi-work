# WorkrPi 插件归档规范

[消息卡片](plugin-message-cards.zh-CN.md) · [桌面清单生成器](plugin-authoring-desktop.zh-CN.md) · [工作流](../../crates/foundation/work-plugin-api/sdk/WORKFLOW.zh-CN.md) · [Agent 队列](../../crates/foundation/work-plugin-api/sdk/AGENTS-SDK.zh-CN.md)

[English](work-plugin-spec.md) · **简体中文**

WorkrPi 插件是可在桌面安装的 TAR 归档。一份归档可组合工作台界面、原生 Package、独立 Skills 和预构建 rpi 扩展。每项资源可随包携带，也可精确引用本机 rpi 全局目录中已有的版本。只提供界面的归档可以独立安装。

## 快速开始

在仓库根目录打包示例。TAR 内的 `plugin.json` 位于根目录，归档名可自行选择。

```sh
COPYFILE_DISABLE=1 tar --format=ustar -cf review-workbench.tar \
  -C examples/work-plugin plugin.json resources
```

打开桌面「设置 → 集成 → 资源目录 → 已安装 → 插件」，选择「导入插件 TAR」，核对 ID、版本、资源范围和归档 SHA-256，再点「信任并安装」。成功后，插件卡片会显示「如何使用评审工作台」。在任意桌面会话的输入框键入 `/plan-review`，模板会填入当前草稿，编辑后可正常发送。在本机节点的任意项目中，可通过「资源配置」选择已安装的主 Package、独立 Skill 或扩展。现有项目默认配置及会话选择由用户显式修改。[完整示例](../../examples/work-plugin/plugin.json)

在已安装插件卡片中选择「导出 TAR」可保存与安装时字节相同的归档。另一台设备可以通过同一导入入口预览并安装，且会单独确认本机授权。插件设置、设备授权和本地会话数据保存在设备上。旧版安装记录如果缺少原始归档，请重新导入同一份 TAR 后再导出。

## 命令行安装

从 WorkrPi Release 下载对应系统和架构的 `rpi-work-cli-*`，解压后把 `rpi-work`（Windows 为 `rpi-work.exe`）放进 `PATH`。从源码也可以运行 `cargo install --locked --path apps/work-cli --bin rpi-work`。CLI 和桌面使用同一设备注册表。

```sh
rpi-work search review
rpi-work install review-workbench
rpi-work install ./review-workbench.tar
rpi-work list
rpi-work update review-workbench
rpi-work update --all
rpi-work remove review-workbench
```

`install`、`update` 和 `remove` 也接受目录或本机注册表中唯一的短名，例如 `review-workbench`。`install` 本地 TAR 或指定源表示信任该来源及插件随附的原生代码。声明原生资源或依赖的 TAR 需要本机已有可用的 `rpi`。CLI 会短时启动同一个本机资源所有者。若桌面或无头节点已占用同一数据目录，请先退出该本机宿主，再执行 CLI 安装或更新。仅含界面贡献且没有原生依赖的插件、查询和移除可以直接运行。已打开的桌面在窗口重新激活时读取注册变更。

更新默认使用安装时记录的目录。`update --all` 会跳过只从 TAR 导入的插件。可用 `update ID --source …` 将这类插件关联到发行源，或用 `install ./new-version.tar` 安装更高版本。更新保留当前启停状态，移除保留可被其他插件和会话使用的全局资源。同一插件随包提供的独占扩展支持升级，其他全局资源冲突可在资源目录中核对。

### 发行源和 CDN

```sh
rpi-work install review-workbench --source cdn
rpi-work update review-workbench --source github
rpi-work search --source https://mirror.example/plugins/plugin-index.json
```

默认目录为 `https://github.com/pi-rust/rpi-plugins/releases/latest/download/plugin-index.json`。`RPI_WORK_PLUGIN_INDEX_URL` 可设置安装和搜索所用的默认目录。`--source cdn` 默认选择 `https://assets.bigfisharc.cn/rpi-plugins/releases/latest/download/plugin-index.json`，可通过 `RPI_WORK_PLUGIN_CDN_INDEX_URL` 覆盖。`--source github` 始终选用官方 GitHub 目录。显式切换源并校验通过后，后续更新使用新源。

桌面「资源目录 → 发现资源 → 插件」读取官网 `/api/packages?type=plugin`，并汇总官方插件仓库的稳定独立 Release 与旧版总索引。独立 Release 按页读取，同一插件优先核对最新稳定版本。部分发行索引读取失败时，已验证的插件仍可用，页面会提示目录不完整。旧版总索引优先读取 CDN，失败后回退到 GitHub。只有通过发行索引验证的插件提供桌面安装，其他官网条目可打开详情页查看安装说明。下载 TAR 时按插件各自的 Release 锁定版本，验证归档大小、摘要和清单，CDN 归档失败时回到同一版本的 GitHub Release。

第三方 HTTPS 源提供 JSON 索引。索引含 `schemaVersion: 1` 和 `plugins` 数组，每项提供 `id`、`version`、TAR 字节数 `size` 和小写十六进制 `sha256`。自定义索引可省略 `releaseTag`，TAR 放在索引同一路径，文件名为 `<id>-<version>.tar`。官方源附带 `releaseTag`，CLI 根据该 tag 下载对应的不可变版本路径。下载后核对大小、SHA-256、归档身份、版本和 Work 兼容范围，再安装。

CLI 的 `search`、`install` 和 `update` 可以读取版本 2 目录。给 `--source` 传本机目录的绝对路径或以 `/plugin-index.json` 结尾的公开 HTTPS 地址。每个插件选择最高稳定版，继续核验归档和宿主兼容性，校验失败时停止。公开 HTTPS 目录不接受重定向。本机目录只保存来源标识，后续更新要重新指定目录，或在桌面版本市场选中同一目录。来源缺失时不会自动切回官方仓库。固定版本会阻止所有安装入口替换当前归档，包括直接导入 TAR。先在版本市场解除固定再更新。

## 归档和清单

使用未压缩的 POSIX ustar。文件名建议为 `<id>-<version>.tar`。归档上限为 32 MiB、512 条记录，`plugin.json` 上限为 64 KiB。目录条目可省略，由文件路径推导。除 `plugin.json` 外，每个文件须归属一个声明的资源或桌面富面板。路径按 `/` 分段，最多 12 层、共 160 字节。每段允许 ASCII 字母、数字、点、下划线和连字符，最多 96 字节，禁止前导点、尾随点和 Windows 保留名。归档拒绝绝对路径、反斜杠、路径穿越、大小写冲突、重复路径、空目录、链接、特殊条目、PAX/GNU 扩展头和拼接归档。文件模式等 TAR 元数据不参与安装。

| 字段 | v1 契约 |
| --- | --- |
| `schemaVersion` | 整数 `1`，标识归档契约。 |
| `id` | 稳定的插件 ID，例如 `review-workbench` 或 `studio.review`。可使用单段或以点分隔的多段，总长最多 64 字节。每段以小写字母开头，允许小写字母、数字和连字符，段末须为字母或数字。 |
| `version` | 插件发布的 SemVer。同一 ID 和版本的发行归档须保持相同字节。 |
| `name` | 用户可见的非空单行名称，最多 120 个 UTF-8 字节。 |
| `engines.work` | 适用桌面版本的 Cargo SemVer 版本要求，最多 128 字节。例如 `">=0.1.34, <0.2.0"`。版本范围应覆盖作者实际验证的 Work 构建。 |
| `resources` | 最多 16 项，按声明顺序安装。 |
| `contributions` | 最多 8 项，由桌面渲染。 |

两个列表都可省略，归档至少提供一项资源或界面贡献。未知字段、未知类型和宿主版本不兼容会在导入时报告。清单为 UTF-8 JSON。

## 原生资源

每条资源有 `kind`、`name`、`version` 和 `source`。`kind` 取 `package`、`skill` 或 `extension`。`name` 最多 64 字节，使用和清单 ID 分段相同的语法，并遵守原生安装器的名称约束。同种资源名称只声明一次。`version` 是 rpi 记录的精确 SemVer，可与插件发布版本独立演进。

| `source.type` | 其他字段 | 支持的内容 |
| --- | --- | --- |
| `bundled` | `path` | `resources/` 下的目录。Package 使用 `prompts/`、`skills/`、`themes/` 原生布局。独立 Skill 目录包含 `SKILL.md`，YAML 的 `name` 须等于资源名，`description` 须为非空且不超过 1,024 字符。独立 Skill 最多 128 个文件、共 1 MiB，其中 `SKILL.md` 最多 64 KiB。 |
| `prebuilt` | `targets` | 仅用于扩展。键为 `macos-aarch64`、`macos-x86_64`、`windows-aarch64`、`windows-x86_64`、`linux-aarch64` 或 `linux-x86_64`。值为对应 `resources/` 下的 `.dylib`、`.dll` 或 `.so` 文件。导入要求存在本机目标的构件。ABI 和依赖由作者按所支持的 rpi 构建和验证。 |
| `global` | `sha256` | 复用同一 rpi 全局目录中已安装的资源。核对种类、名称、版本和 `observed.sha256`。对于受管理资源，还要求 `recordedDigest` 和实际摘要一致。用于此模式的摘要由 rpi 目录报告，和 TAR 文件摘要或单个文件的摘要用途不同。 |

例如，在清单 `resources` 数组中加入下列原生扩展，并将构建结果复制到对应路径。

```json
{
  "kind": "extension",
  "name": "review-helper",
  "version": "1.0.0",
  "source": {
    "type": "prebuilt",
    "targets": {
      "macos-aarch64": "resources/native/review-helper.dylib",
      "windows-x86_64": "resources/native/review-helper.dll"
    }
  }
}
```

通过 `rpi package list --scope global`、`rpi skill list --scope global` 或 `rpi extension list --scope global` 获取要引用的条目。在和桌面相同的 `RPI_CODING_AGENT_DIR` 环境下使用这些命令。将已安装资源的 `observed.sha256` 填入 `"source": { "type": "global", "sha256": "<64 个小写十六进制字符>" }`。如果目标设备缺少该精确版本或摘要不同，导入会提示冲突。[原生资源与作用域](native-resource-authoring.zh-CN.md)

## 界面贡献项

每项贡献有稳定的 `id`，在插件内唯一，最多 64 字节，使用和清单 ID 分段相同的语法。

| `type` | 其他字段 | 桌面行为 |
| --- | --- | --- |
| `promptTemplate` | `command`、`label`、`text` | 在斜杠菜单显示模板。`command` 不带 `/`，最多 24 字节，使用和 `id` 相同的语法。`label` 最多 120 字节，`text` 最多 4,096 字节。用户选择后填入草稿。内置命令及会话原生命令优先。注册时检查工作台插件之间的命令冲突。 |
| `settingsPanel` | `title`、`fields` | 在插件卡片中显示 GPUI 渲染的只读面板。`title` 最多 120 字节。`fields` 为 1 至 8 个 `{ "label": "…", "text": "…" }`，标签最多 120 字节，正文最多 2,048 字节。 |

标题和标签为非空单行文本，正文可换行。v1 的界面由宿主渲染纯文本，没有脚本、HTML 或自定义宿主动作。[独立 Component Bundle 能力](../architecture/component-composition.md)

## 安装、复用与升级

桌面检查已安装插件的更新时，会按来源、版本和 ID 筛选候选项，再下载候选 TAR，核验索引摘要、宿主版本和组件动作支持情况。最多同时检查两项，整批限时 15 秒。仅通过检查的候选会计入可更新数量和批量更新。未确认的版本在官方目录中可手动「检查兼容性」。预检不执行插件，不会安装或授权。安装预览仍会重新验证归档。

[项目面板 SDK、能力发现和工具回执](../../crates/foundation/work-plugin-api/sdk/README.md)

- 界面注册保存在桌面设备，适用于该设备的全部窗口，包括连接远程节点的窗口。原生安装的目标是运行桌面的本机 rpi 节点。需要原生资源的归档须在该节点就绪时安装，对不同节点分别管理资源。
- 确认安装后，节点先校验归档内容和已有全局资源，再调用 rpi 安装。内带资源遇到同名条目时，只复用来源、版本和实际内容一致的资源。引用其他来源的已安装资源请使用 `global`。
- 原生安装逐项提交。某项失败时，节点按逆序复核，只有归属明确、没有共享或引用且可安全恢复的项目才进行补偿。先核对[安装回执](plugin-transactions.zh-CN.md)与目录状态，切勿重发结果未知的操作。所有资源经 rpi 回读确认后才写入工作台注册。原生扩展安装验证磁盘状态，加载和执行由 rpi 的会话配置决定。安装页面会提示原生扩展所具有的进程权限。
- 导入同 ID、更高版本的归档更新工作台注册，并保留原启停状态。评审工作台从旧 ID 升级时以 `review-workbench` 保存注册。更新失败保留旧注册。
- 工作台和 CLI 允许同一插件升级随包提供的 `prebuilt` 扩展。宿主核对上次安装的 TAR 摘要和本机平台构件，节点核对来源、版本与已安装内容。其他插件（含停用的插件）、项目默认配置或会话仍引用扩展时，宿主会阻止替换。扩展不能降级。`global`、Skill 和 Package 仍需精确匹配。
- 发布时必须递增版本。本地 TAR 开发测试时，若同版本重新构建了随包扩展，可在桌面选「核对并重装」，核对 SHA-256 和权限后再确认。该操作只适用于本地导入，发行目录的同版归档保持不可变。
- 停用会隐藏界面贡献。卸载默认保留全局资源，宿主保存可核验的独占扩展版本和来源的摘要，便于以后升级。本机节点可用时，桌面也可选择「同时清理独占扩展」。如果无法核验或资源仍被引用，工作台会保留扩展并提示原因。
- 若旧版工作台已经删除插件注册且无法核验扩展归属，先导入原始 TAR 恢复登记，再升级。也可在报错页点「查看已安装扩展」，核对版本、来源和引用后再决定是否单独卸载。旧 `gpui-plugins` JSON 清单继续读取，并在插件页显示来源。

归档 SHA-256 可用于和发布者通过可信渠道公布的摘要核对。桌面导入依据用户确认，CLI 安装依据所选发布目录和归档摘要。

## 代码位置

- 归档格式和验证规则在共享 Rust 契约中，供桌面预览与运行时复用。[work-plugin-api](../../crates/foundation/work-plugin-api/src/lib.rs)
- 桌面在 `src/plugins/` 下管理已注册的贡献项、设备存储和插件页。[插件目录](../../apps/work-desktop/src/plugins/mod.rs) · [插件页](../../apps/work-desktop/src/plugins/page.rs) · [设备注册](../../crates/host/work-host/src/plugins/store.rs)
- 桌面通过本机私有控制接口传送预览时的同一份 TAR。节点重新校验，通过现有原生资源管理接口安装和回读。公共节点接口不提供 TAR 安装路由。[私有控制路由](../../crates/transport/work-node-service/src/routes.rs) · [节点安装器](../../crates/node/work-node-runtime/src/workspace/resources/plugin_install.rs)

## 原生资源依赖 v2

v2 清单可在顶层声明 `dependencies`，最多 16 项。每项通过 `kind` 和本机资源目录中的精确 `name` 标识一个 Extension、Skill 或 Package，`version` 使用 Cargo SemVer 范围。`sha256` 可选，填写资源目录报告的 `observed.sha256`。只声明 `dependencies` 的归档也可以安装。

```json
{
  "dependencies": [
    { "kind": "extension", "name": "review-helper", "version": ">=1.2, <2.0" },
    { "kind": "skill", "name": "review-checklist", "version": "^1.0" },
    { "kind": "package", "name": "review-kit", "version": "=2.4.1" }
  ]
}
```

- 同一归档的 `resources` 可以提供依赖，资源版本须满足声明的范围。随包资源和预构建扩展由归档校验覆盖。依赖指定摘要时，同名资源须使用 `global` 来源并指定相同摘要。
- 其余依赖由本机 rpi 全局目录提供。受管理资源须有匹配的安装记录及实际摘要。由旧版原生安装器登记的资源须在依赖中固定摘要，并能从目录读到版本。项目作用域中的同名资源只可用于该项目的原生配置。
- 安装预览和已安装列表显示插件版本、`engines.work` 和当前 WorkrPi 版本。安装或更新时，先检查宿主版本和面板能力。用户确认后，桌面和 CLI 复用已校验的本机全局资源，缺失时自动获取官方目录中符合声明范围的预构建版本。扩展来自 `pi-rust/rpi-extension`，软件包来自 `pi-rust/rpi-package`。
- 独立技能可随包提供。需要自动下载时，在 `kind: "skill"` 的依赖中加 `"bundle": "rpi-skills-rpi"` 等官方集合名。宿主从 `pi-rust/rpi-skills` 获取符合版本要求的集合，只安装 `skills/<name>` 对应的技能。未声明集合的外部技能需要本机已安装。使用新字段须在 `engines.work` 中声明支持它的最低宿主版本。
- 官方目录当前版本不满足要求、全局同名资源不兼容或摘要校验失败时，安装中止，保留原有资源。依赖全部准备好才开始写入，回读校验成功后才注册插件。若原生写入途中失败，可再次安装相同插件，复用已经成功的资源。会话按原有配置选择要加载的内容。

## 项目与会话图标

v2 插件可以在 `plugin.json` 顶层声明 `"navigationIcons": { "project": "blocks", "session": "git-branch" }`，两个字段可各自省略。启用插件后，用户可在对应条目的「更换图标」菜单中按插件名称选择。插件声明的图标只供手动选择。

独立 Package 或随插件安装的 Package 可以在包根目录放置 `workrpi-icons.json`，内容为 `{ "project": "blocks", "session": "git-branch" }`。项目按默认主 Package 取图标，会话按自身保存的主 Package 取图标。文件上限为 4 KiB。

可用图标为 `folder`、`message-circle`、`blocks`、`code-xml`、`database`、`file-text`、`git-branch`、`globe`、`goal`、`list-checks`、`terminal` 和 `layers`。

图标优先使用当前设备为该项目或会话保存的自定义选择，其次读取主 Package 的对应字段。主包缺失、文件无效或未提供对应字段时，项目使用文件夹图标，会话使用对话气泡图标。选择「跟随主包图标」可清除手动选择。

## 桌面挂载点 v2

[桌面挂载位置表](work-plugin-outlets.zh-CN.md)和下文表格合计覆盖 277 个一级槽位。原有 234 个，本次增加 43 个，详见挂载位置表第 132–174 项。用 `plugins.slots` 核对目标宿主并使用兼容的安装器。旧授权不会自动扩大。[移动端组件](mobile-plugins.zh-CN.md)另有清单，须逐项授权。声明桌面槽位不会生成移动入口。

| 挂载位置表编号 | 允许的作用域 | 槽位数 | 支持 `component` 的数量 |
| --- | --- | --- | --- |
| 82–89 · 输入区 | `project` 或 `session` | 8 | 3 |
| 90–101 · 执行与回复 | `session` | 12 | 6 |
| 102–113 · 文件与源码 | `project` | 12 | 8 |
| 114–121 · 节点与协作 | `device` | 8 | 5 |
| 122–131 · 系统与工作区 | `device` | 10 | 6 |

这 50 个入口中，`.menu` 和 `.actions` 必须声明动作，其余可只显示标签。全部支持授权后动态更新展示。8 个输入区入口的 `showIf` 可用 `hasDraft` 和 `hasSelection`，7 个 `editor.*` 入口可用 `fileExtension`。条件不提供正文。编辑器可提供路径和行标识，不会启动语言服务或应用编辑。托盘和通知入口打开宿主界面后还需再次点选。启动提示和退出检查不能启动进程或阻止退出。

使用理解 `schemaVersion: 2` 的桌面与 CLI。v2 可混用原有 `promptTemplate`、`settingsPanel` 与新的 `ui` 贡献项，最多声明 32 项。归档、原生资源和版本约束沿用前面的规范。

```sh
COPYFILE_DISABLE=1 tar --format=ustar -cf review-workbench-ui.tar \
  -C examples/work-plugin-ui plugin.json
```

从「设置 → 集成 → 资源目录 → 已安装 → 插件」导入，或运行 `rpi-work install ./review-workbench-ui.tar`。安装后选择一个项目。首页和侧栏都有评审清单入口，点击后打开右侧页签。打开会话后可以在消息上复制正文用于评审，并用输入区按钮向草稿追加评审请求。设置中的开关会立即影响回合卡和页脚指标。[完整示例](../../examples/work-plugin-ui/plugin.json)

| `slot` | 贡献 | 作用域与要求 |
| --- | --- | --- |
| `conversation.subagent.tree` | 委派工具树 | `session` |
| `conversation.plan.actions` | 计划操作 | `session` |
| `conversation.goal.status` | 目标通知状态 | `session` |
| `conversation.todo.actions` | 待办操作 | `session` |
| `conversation.artifact.actions` | 助手附件或变更文件操作 | `session` |
| `composer.attachment.actions` | 待发送附件操作 | `project / session` |
| `composer.draft.status` | 已确认草稿的统计 | `project / session` |
| `composer.context.items` | 上下文选择入口 | `project / session` |
| `composer.queue.actions` | 排队项操作 | `session` |
| `editor.diagnostics` | 编辑器诊断区 | `project` |
| `editor.code.actions` | 快速修复入口 | `project` |
| `editor.preview.providers` | 自定义预览入口 | `project` |
| `git.review.sections` | 变更审阅区 | `project` |
| `git.commit.actions` | 提交表单操作 | `project` |
| `workspace.tasks.items` | 工作区任务卡片 | `UI` |
| `workspace.tasks.actions` | 任务操作 | `UI` |
| `plugin.detail.sections` | 本插件详情区域 | `UI` |
| `plugin.detail.actions` | 本插件详情操作 | `UI` |
| `session.row.decorations` | 本机会话行标记，可按固定或运行状态筛选 | `session` |
| `session.row.actions` | 本机会话行悬停操作，绑定被点击的行 | `session` |
| `session.tab.menu` | 本机会话标签右键菜单 | `session` |
| `session.context.sections` | 本机上下文详情中的指标和操作 | `session` |
| `session.create.actions` | 新建对话旁的面板或设置入口 | `device / project / sessionMaybe` |
| `composer.selection.actions` | 已确认的草稿选区右键菜单 | `project / session` |
| `composer.context.menu` | 输入框菜单，允许空草稿 | `project / session` |
| `composer.above` | 输入框上方的提示或操作 | `UI` |
| `conversation.tool.actions` | 工具调用卡片，可用 tool 指定工具名 | `session` |
| `conversation.turn.summary` | 已结束回合下方的统计和操作 | `session` |
| `workspace.floating.panel` | 不改变聊天宽度的浮动面板 | `panel` |
| `workspace.search.providers` | 全局搜索的本地候选源 | `project / session` |
| `workspace.center.tabs` | 中央主视图页签 | `panel` |
| `workspace.editor.tabs` | 文件区编辑器页签 | `panel` |
| `workspace.bottom.panels` | 底部可收起面板 | `panel` |
| `command.palette` | 命令面板中可搜索的动作 | `action` |
| `command.shortcuts` | 快捷键 mod-shift- 加小写字母，内置命令优先 | `action` |
| `context.menu` | 消息的插件操作菜单，可复制整条消息 | `session` |
| `conversation.message.renderer` | 在用户或助手消息旁追加模板卡片 | `session` |
| `conversation.tool.renderer` | 按工具名匹配已完成或失败的结果，追加模板卡片 | `session` |
| `conversation.input.activity` | 草稿有内容时显示 | `UI` |
| `conversation.header.actions` | 会话标题栏操作 | `action` |
| `conversation.statusbar` | 会话输入区状态项 | `session` |
| `statusbar.items` | 工作台底部状态项 | `UI` |
| `notification.provider` | 短时通知旁的操作，插件收不到通知正文 | `action` |
| `file.tree.menu` | 文件或目录的右键菜单 | `project` |
| `file.tree.actions` | 文件或目录行悬停操作 | `project` |
| `file.tree.decorations` | 文件或目录行标记 | `project` |
| `editor.toolbar` | 当前源码编辑器工具栏 | `project` |
| `editor.context.menu` | 源码右键菜单 | `project` |
| `editor.selection.actions` | 选中源码后出现在工具栏，按 UTF-8 字节定位 | `project` |
| `editor.tab.menu` | 源码标签右键菜单 | `project` |
| `conversation.selection.actions` | 选中消息文字后右键 | `session` |
| `conversation.message.header` | 用户或助手消息上方 | `session` |
| `conversation.message.footer` | 用户或助手消息下方 | `session` |
| `conversation.message.decorations` | 消息标记 | `session` |
| `conversation.activity.summary` | 折叠工具组的紧凑操作或标记 | `session` |
| `conversation.empty` | 空会话引导 | `UI` |
| `git.toolbar` | Git 与变更工具栏 | `project` |
| `git.file.menu` | 变更文件菜单 | `project` |
| `git.diff.actions` | 当前差异的路径、暂存状态和可选变更块序号 | `project` |
| `attachment.actions` | 消息附件操作 | `project / session` |
| `image.viewer.actions` | 大图工具栏 | `project / session` |
| `markdown.preview.actions` | 项目 Markdown 预览操作 | `project / session` |
| `markdown.code.actions` | 助手回复代码块操作 | `project / session` |
| `home.cards` | 首页和项目欢迎页卡片 | `device` 或 `project` 常用 |
| `project.create.actions` | 本机添加项目窗口的可选操作 | `project`，仅 `openPanel` |
| `project.tree.actions` | 当前本机项目展开后的操作 | `project`，仅 `openPanel` |
| `project.row.menu` | 左栏项目右键和「⋯」菜单，位于「新建对话」下方 | `project`，仅 `openPanel` |
| `sidebar.entries` | 侧栏导航入口 | 需要 `action` |
| `sidebar.rail.actions` | 窗口最左侧图标栏 | `icon` 必填，可选 `clock`（时钟）、`chartColumn`（柱状图）或 `workflow`（分流图）。悬停显示 `title`，点击执行 `openPanel` 或 `openSettings` |
| `sidebar.footer.actions` | 侧栏底部动作 | 需要 `action` |
| `conversation.message.actions` | 消息插件菜单项 | `session`，需要 `action` |
| `conversation.turn.after` | 回合尾部卡片 | `session` |
| `conversation.tool.result` | 工具结果下方卡片 | `session`，`tool` 为精确工具名称 |
| `inspector.tabs` | 右侧页签 | 点「×」关闭单个标签。可从右栏「⋯」菜单或通过 `openPanel` 重新打开 |
| `sidebar.tabs` | 独立左侧插件栏 | 由 `sidebar.rail.actions` 的 `openPanel` 打开。再次点击图标或在工作台按 Esc 收起 |
| `browser.toolbar` | 浏览器工具栏 | 必填图标，`openPanel` 打开本插件面板 |
| `browser.menu` | 浏览器菜单 | `openPanel` 打开本插件面板 |
| `composer.actions` | 输入区工具栏 | 需要 `action` |
| `composer.commands` | 斜杠命令 | `title` 为命令，`text` 为说明，`action` 使用 `openPanel`、`openSettings` 或 `runCommand`。支持 `icon`、`scope`、`order` 和 `when`。 |
| `composer.completions` | 输入框补全 | `title` 是插入的完整词条，`text` 可填写说明。支持 `scope`、`order` 和 `when` |
| `composer.footer.items` | 输入区页脚 | 使用 `metric` 时为 `session` |
| `settings.menu.items` | 设置导航动作 | 打开插件设置页或右侧页签 |
| `settings.sections` | 可搜索的插件设置页 | `fields` 支持 `toggle` 和 `choice` |
| `session.row.menu` | 侧栏会话行菜单 | 作用域绑定到用户打开菜单的会话行 |
| `session.title.view` | 会话标题栏的 View 菜单 | 可使用 `sessionMaybe` |
| `inspector.menu` | 插件面板菜单 | 菜单同时提供 Pin，用于把面板停靠在聊天旁 |
| `composer.controls` | 输入区活动控件 | 可打开面板或追加可编辑的草稿 |
| `markdown.code.block` | 聊天 Markdown 代码块 | `workrpi.host` 的 `markdown-code-block` 槽位可以替换或包裹原生渲染 |
| `markdown.code.after` | 聊天 Markdown 代码块下方 | 可用 `tool` 精确匹配代码块语言 |
| `nested.components` | 在子槽位中复用的组件 | 一个组件 ID 可参与多项槽位贡献 |

中央与底部面板同时打开时，用户可在上下停靠、左右分栏和合并标签间切换。位置变更不会修改清单声明的槽位、绑定或授权。合并时只保留可见文档，切换回原面板会创建新的实例。请勿依赖旧端口交付结果，也不要自动重发未确认的操作。

浏览器插件可通过 `browser.toolbar` 和 `browser.menu` 将交互面板绑定到可见网页。详见[侧栏浏览器自动化](browser-automation.zh-CN.md)。

- `ui` 贡献项必填 `id`、`slot` 和 `title`。`scope` 默认为 `device`，可设为 `project`、`sessionMaybe` 或 `session`。`sessionMaybe` 允许没有项目或会话。空绑定获得首个会话时保留当前实例。随后切换会话或回到空会话时会重新挂载同一项目内的面板。`order` 默认为 `0`，越小越靠前。插件页可隐藏单项并调整排序值。
- `text` 是宿主渲染的纯文本。`metric` 可选 `inputTokens`、`outputTokens`、`contextPercent`、`ttftMs`、`tps`、`tpm`、`reasoningTokens`。指标缺失时仅在有其他内容可显示时挂载。
- `action` 支持 `openPanel`、`openSettings`、`insertDraft`、`copyText`、`copyMessage`。前两项的 `target` 是同一插件内对应贡献项的 ID，并须在来源作用域内可用。`insertDraft` 和 `copyText` 使用 `text`。`copyMessage` 只可在消息菜单使用，复制用户选中的那条消息。
- `fields` 的 `toggle` 必填 `id`、`label` 和布尔 `default`。`choice` 还须给出非空 `options`，且字符串 `default` 必须在选项中。可用 `when: { "section": "设置贡献 ID", "field": "开关 ID", "equals": true }` 把某个贡献的可见性绑定到本插件的设置开关。
- 首次安装 v2 后，当前 CLI 与桌面使用 `gpui-plugin-archives-v2.json`。原注册文件保留为旧版客户端的回退快照，旧版对该文件的后续修改只影响旧版视图。

关闭 `inspector.tabs` 标签只影响当前工作台。关闭当前标签会释放插件面板并返回之前的工作台页签，关闭其他标签不会切换当前面板。插件仍然启用，原有配置和授权保持不变。关闭按钮由桌面端提供，插件无需修改清单。

### 实例增量、搜索引用和执行关联

下列 13 个入口包含项目分组、节点和预览操作。请使用包含这些能力的宿主和安装器 `>=0.1.94, <0.2.0`。`session.row.decorations` 也支持 `device`，跨行更新仍只作用于当前本机项目中的可见会话。节点和历史会话预览使用匿名键，保持只读。桌面动作不会隐式连接节点或切换会话。

| 槽位 | 位置 | 作用域 |
|---|---|---|
| `project.group.menu` | 分组菜单 | `device` |
| `project.group.decorations` | 分组标记 | `device` |
| `node.row.actions` | 节点操作 | `device` |
| `node.status.items` | 节点状态 | `device` |
| `session.saved.row.actions` | 已保存会话操作 | `project / device` |
| `session.preview.actions` | 只读预览操作 | `project / device` |
| `file.search.result.actions` | 文件搜索结果操作 | `project` |
| `conversation.tool.file.actions` | 工具文件操作 | `project` |
| `conversation.tool.snapshot.actions` | 历史读取快照操作 | `project` |
| `composer.feedback.actions` | 待发批注操作 | `project / session` |
| `composer.agent.actions` | 智能体选择操作 | `project / session` |
| `document.table.actions` | 表格预览操作 | `project / session` |
| `markdown.diagram.actions` | 图表操作 | `session` |

**增量发布**。面板或项目脚本按需分别申请 `desktop.patchUiItems`、`desktop.removeUiItems`、`desktop.clearUiItems`，脚本对应 `background.host.patchUiItems` 等。每个实例从版本 0 开始，用最新 `revision` 作为下次 `expectedRevision`。每次成功更新递增 1，失败保留原值。`patch` 和 `remove` 每批 1 至 32 项，按 `{id,instance?}` 精确匹配，`clear` 只接受版本号。返回 `{count,revision}`，计数为本次写入或实际移除数。旧 `desktop.setUiItems` 保持整批替换和原有返回格式，替换也推进版本。同一发布者累计上限 256 项、64 个搜索候选和 256 KiB，每次调用仍限 16 KiB。切换绑定、重挂载或撤权后丢弃旧结果。

```js
const {revision} = await work.call('patch', {expectedRevision:0, items:[{id:'cost',instance:rowId,label:'120 tokens'}]})
await work.call('remove', {expectedRevision:revision, items:[{id:'cost',instance:rowId}]})
```

设备面板另行申请 `desktop.listUiGroups` 和 `localOnly:true`。传 `{}` 获取 `{nodeId,sessionIds,groups:[{id,sessionIds}],truncated}`。仅含当前本机项目及本机分组内可见会话的标识，不含名称、目录或消息。超限时 `truncated:true` 且列表为空，请勿根据残缺数据计算总计。

**用户点击**。`file.search.result.actions` 和 `conversation.tool.file.actions` 以 `outlet.instance` 提供项目相对路径。`conversation.tool.snapshot.actions` 的 `runAction` 提供 `{kind:'toolSnapshot',path,text,truncated}`，只来自已核实的工具读取结果，最多 16 KiB。它是历史摘录，不授予访问当前文件或保存权限。`workspace.search.result.actions` 先通过 `desktop.takeUiAction` 取得不透明的 `context.instance`，再用独立授权 `desktop.takeSearchResult` 传 `{reference:instance}`，仅返回一次 `{kind}`，类型为 `session`、`project`、`command` 或 `plugin`。未选择、超时、重连、重新搜索或目标失效时返回 `null`。引用最长有效 30 秒，不提供标题、查询词或远端标识，不自动执行命令。

**事件关联**。本机 `desktop.observeCorrelated` 和 `background.host.observeCorrelated` 独立授权。使用 `{subscribe:true}` 替换同一实例原有的生命周期订阅，`false` 取消。仅当宿主能确认来源时，事件携带随机 `turnId`、`toolId`、`subagentId`。本插件已授权的任务回执可产生 `job.status`、`jobId` 和 `status`。关联标识最多保留 5 分钟，不能作为资源访问凭据。旧订阅继续只返回类型和序号。项目脚本单独申请 `background.host.schedules.summary` 后调用 `ctx.call('desktop.schedules.summary',{})`，节点只返回当前项目计划总数、启用数、执行中数量、下次时间及最近结束状态。旧节点不支持时停止更新，不得推断成功。

### 查询展示版本、定位结果与预览上下文

在 `panels/component.json` 的 `actions` 中分别声明所需能力，调用 `work.call` 时传入已声明的动作 ID。各项均需用户授权。旧宿主缺少能力时禁用对应功能。

- **展示版本**。将 `revision` 映射到 `desktop.getUiRevision`，调用 `await work.call('revision', {})`。本机项目后台另行申请 `background.host.getUiRevision` 后调用 `await ctx.call('desktop.getUiRevision', {})`。各自只返回本实例的 `{revision,count}`，计数为当前导航下有效的条目数，不含内容。整批替换或版本冲突后，先重查版本并核对拟更新内容，再传 `expectedRevision`。查询权限不含写入。
- **搜索定位**。从 `workspace.search.result.actions` 通过 `desktop.takeUiAction` 领取点击后，在原有 30 秒有效期内对 `context.instance` 二选一。可用 `desktop.takeSearchResult` 读取类型，也可用单独授权的 `desktop.locateSearchResult` 传 `{reference:instance}` 请求宿主确认。后者返回 `{accepted:true}` 仅表示已弹出确认框，面板收不到用户选择。确认并重新核验通过后，宿主才可选中会话、打开项目欢迎页或聚焦命令和插件结果。聚焦不会执行动作。取消也用掉本次机会。过期、重新搜索、重挂载、连接变化或撤权后请求失效。
- **上下文预览**。将 `offer` 映射到 `desktop.offerContext`。同插件须有与面板绑定一致且可见的 `composer.context.providers` 入口。当前会话须在线且有提示词权限，等输入法组词、附件加载和提交结束再调用。新列表覆盖前次候选。宿主返回 `{offered:n}`，不会把草稿交给插件。用户选中一项预览并确认后，宿主复核草稿、会话、连接、注册和授权，只追加纯文本，不自动发送。

```js
await work.call('offer', {items:[{id:'checks', title:'评审清单', text:'核对测试结果。'}]})
```

每次提供 1–16 项。唯一 `id` 含 1–64 个 ASCII 字母、数字或 `-_:.` 中的字符。单行 `title` 上限 160 个 UTF-8 字节，`text` 上限 8 KiB，均须含非空白文字。标识、标题和正文合计不超过 32 KiB，仍受桥接调用参数 16 KiB 限制。可选的 `tokens` 是 32 位无符号整数估算值。拒绝未知字段、双向控制字符和其他控制字符，正文允许制表符、回车和换行。

### 更多工作台入口、条件与实例

[174 个槽位和试用步骤](work-plugin-outlets.zh-CN.md) · [示例插件](../../examples/work-plugin-outlets/plugin.json)

本版共支持 277 个一级槽位和 21 类组件。83 个槽位可使用 `component`，可通过 `plugins.slots` 查看。插件使用新增字段时请声明 `engines.work` 为 `>=0.1.94, <0.2.0`，旧清单及其原有授权范围保持不变。

- `showIf` 支持 `{"kind":"and","rules":[...]}`、`{"kind":"or","rules":[...]}` 和 `{"kind":"not","rule":...}`。每组 1 至 8 个子条件，根节点深度 0，最多深度 4、共 32 个节点。每个条件仍需适用于当前槽位。条件不授予数据权限。
- `desktop.setUiItems` 的每项可带 `instance`，例如 `{"id":"cost","instance":"session-42","label":"120 tokens"}`。选用宿主提供的稳定标识，最长 1024 个 UTF-8 字节。按贡献 ID 和实例去重，精确匹配优先于默认值。相同优先级时面板优先。仅允许同一本机项目可见会话的跨行展示。未公开的自定义模型名不会作为标识传递。搜索候选支持 `category`（64 字节）和 `icon`，图标可用 `clock`、`workflow`、`chartColumn`。搜索词保留在宿主。
- 新增 `metric`、`sparkline`、`chart`、`timeline`、`empty`、`alert` 允许动态更新。图表最多 96 个数值。`tabs`、`segmented`、`input`、`select`、`checkbox` 和 `form` 只能静态声明。仅确认后才会把输入字段交给同插件目标面板一次领取。不要输入密码、票据或密钥。
- 本机项目后台分别申请 `background.host.observeLifecycle` 和 `background.host.receiveUiAction`。用户启动项目后台后，脚本可通过 `ctx.call('desktop.observeLifecycle',{subscribe:true})` 或 `ctx.call('desktop.receiveUiAction',{subscribe:true})` 订阅。`ctx.onEvent` 的字段为 `lifecycle` 或 `uiAction`。传 `false` 取消。`{"type":"runWorker"}` 仅用于非浏览器 `project` 或 `session` 入口，且排除 `conversation.tool.snapshot.actions`，传递 `{action,slot,instance}`，不会发送表单或正文。关闭面板不影响脚本。停止、撤权、切换项目、会话或节点后失效。每次只核验一次点击，冷却 100 毫秒。
- 浏览器入口使用 `openPanel` 打开右栏。若需要选区，单独声明 `desktop.browser.selection` 和 `localOnly:true`。从 `browser.selection.actions` 打开后 30 秒内，以空对象调用一次。只返回仍在当前标签同一来源页面中选中的可见文本。无选区、目标变化、权限不足或超时均拒绝。输入控件、编辑区域和隐藏内容不返回。普通网页读取授权不包含此能力。

### 工作台组件和事件

[工作台观察器](../../examples/work-plugin-workbench/plugin.json)演示 18 个入口，要求宿主和安装器 `>=0.1.94, <0.2.0`。未使用新字段和权限的旧插件沿用原有行为。`plugins.slots` 中 `component` 为真的入口可声明原生组件。仅支持数据和预先校验的面板链接。

```json
{"type":"ui","slot":"workspace.tasks.items","scope":"project","id":"watch","title":"项目监测","component":{"kind":"badge","label":"等待启动"}}
```

`badge` 使用 `label`，`progress` 使用真实的 0 至 100 整数 `percent`，`list` 使用字符串 `items`，`tree` 使用前序排列的 `{depth,label}` 数组 `items`，首行深度为 0，最多为 4，每次最多增加一级。`table` 使用 `columns` 和等宽的 `rows`，最多 5 列。列表、树、表格最多 24 行，每格最多 160 个 UTF-8 字节。`disclosure` 使用 `summary` 和最多 2048 字节的 `body`。`buttons` 的 `items` 最多 5 个，每个 `{label,target}` 指向同插件同作用域的右栏或工作区面板。按钮组仅允许静态声明。其余组件可通过 `desktop.setUiItems` 批量更新，未提供时恢复静态内容。

委派、计划和待办操作复用 `tool`，目标通知提供 `message` 和 `role: goal`，产物操作提供助手 `message` 或有文件变更的 `turn`。`draftAttachment` 仅含文件名和从 0 开始的序号，`queueItem` 仅表示选中的队列操作。领取前复核会话、附件和队列项。输入区的上下文入口需用户点击，不会自动注入或发送内容。编辑器提供 `editor` 相对路径，文件读取另行授权。Git 入口仅传 `git` 类型，不会自动提交。工作区任务与插件详情的操作可打开面板或设置。

交互面板单独申请 `desktop.observeLifecycle`，建议设置 `localOnly: true`。调用 `await work.call('events', {subscribe:true})` 后返回 `{subscribed:true}`，其中 `events` 是面板声明的动作 ID。传 `false` 取消。只在本机当前挂载期间发送 `hostState`，字段为 `lifecycle`，值为 `{events:[{seq,kind}],dropped}`。每批最多 64 条，溢出丢弃最早的记录。`seq` 从 1 开始，仅在该次订阅内有效。切换导航不补发旧事件。关闭面板、撤权或更换连接后原订阅失效。不包含正文、路径、参数或工具结果。

事件覆盖 `session.opened`、`session.closed`、`session.archived`、`session.modelChanged`、`project.opened`、`turn.started`、`turn.completed`、`turn.failed`、`turn.stopped`、`tool.started`、`tool.completed`、`context.compacted`、`file.saved`、`git.changed`、`workspace.idle`。`turn` 以当前会话的 Agent 开始和结算为准，`tool.completed` 表示调用结束，`workspace.idle` 表示结算时没有其他可见会话正在运行。模型和 Git 变更来自宿主实际观察到的状态，`file.saved` 仅覆盖编辑器确认保存成功。此通道用于界面更新，不能作为审计记录。

### 会话、搜索和动态展示

[会话小工具示例](../../examples/work-plugin-quick-tools/plugin.json)覆盖本轮 12 项扩展，要求宿主和安装器 `>=0.1.94`。同一工作台一次打开一个浮动面板，点关闭按钮或按 Esc 收起。其他原生面板在可能遮挡浮层时暂停。点击本机会话行或标签的操作会先切到目标会话。普通新建对话仍由宿主处理。

使用 `runAction` 时，`session` 提供目标会话 ID，`composer` 不含草稿，`draftSelection` 仅包含选中文字、UTF-8 字节起止位置及版本，最多 16 KiB。输入法组合期间不提供选区，选区或版本变化使请求失效。`tool` 只包含 `callId`、`name`、`status`。`turn` 包含末行标识 `row`、工具调用数 `calls`、失败数 `failed` 和变更文件数 `files`。`search` 仅包含被选中候选的 `id`。静态搜索默认使用贡献 ID。

可在适用的 UI 贡献项添加 `showIf`，与已有设置条件 `when` 同时生效。按 `kind` 选择 `sessionPinned`、`sessionRunning`、`hasDraft`、`hasSelection`、`toolFailed`，也可指定 `{"kind":"model","id":"demo"}` 或 `{"kind":"fileExtension","extension":"rs"}`。会话条件用于会话级动态项，草稿条件用于输入区，失败条件仅用于工具操作，文件后缀匹配文件、编辑器和差异操作。条件只控制展示和点击，不授予数据权限。

交互面板可单独申请 `desktop.setUiItems`，对本插件同一作用域的声明进行整批更新。`plugins.slots` 返回的 `liveItems` 表示支持更新。每批最多 32 项、64 个搜索候选，`items: []` 清空。标签和搜索标题限 120 个 UTF-8 字节，说明限 240 字节。`visible` 默认开启。会话行可更新图标，输入区已有图标可在 `clock`、`workflow`、`chartColumn` 中切换。无效批次保留原状态。卸载、撤权或切换绑定后原发布失效。

要在关闭面板后继续更新，可为项目后台脚本单独申请 `background.host.setUiItems`。用户启动本机项目后台后，脚本可调用 `await ctx.call('desktop.setUiItems', {items: [{id: 'watch', label: '监测中'}]})`。仅可更新本插件当前 `project` 或 `session` 范围的已声明项。面板和后台分别整批替换，面板对同一项的更新优先。停止脚本、撤权或切换会话、项目、节点后，后台更新失效。此权限不允许领取面板操作、读取草稿或获取搜索词。

```js
await work.call('publish', {items: [
  {id: 'tip', label: '右键可统计选区', visible: true},
  {id: 'help', results: [{id: 'selection', title: '选区帮助'}]}
]})
```

打开全局搜索时，宿主在本地保存本次查找的候选快照，最多显示 32 个匹配插件结果。以 `>` 开头的命令搜索不包含这些候选。插件收不到搜索词，不能改写静态动作目标。工具栏超过 3 项、普通上下文操作超过 2 项、紧凑标记超过 1 项时，多余入口放入「更多插件操作」。

### 点击动作和诊断

[选区统计示例](../../examples/work-plugin-context/plugin.json) · [面板代码](../../examples/work-plugin-context/panels/count.html)

新增上下文动作要求宿主和安装器 `>=0.1.94`。在 `plugin.json` 为可交互入口配置 `{"type":"runAction","target":"main"}`。目标为同插件、同作用域的右栏、中央、编辑器、浮动或底部交互面板。文件标记、消息标记与空会话仅支持展示或静态的 `openPanel`、`openSettings`。其他新槽位也可使用静态动作。工具组摘要可只展示标题。

在 `panels/component.json` 的 `actions` 中声明 `"take":{"capability":"desktop.takeUiAction"}` 并单独授权。点击后重新挂载目标面板。面板就绪后调用 `await work.call('take', {})` 一次领取 `{action,slot,context}`。`action` 是贡献 ID。`context.kind` 和字段见 [SDK 类型](../../crates/foundation/work-plugin-api/sdk/work.d.mts)。没有待领取动作返回 `null`。普通打开和旧斜杠授权不会提供上下文。选区和代码最多 16 KiB，可能包含未保存的文字。只提供被点的项目相对路径，不代替文件读写授权。工具摘要只提供计数。

图片和附件内容另需 `desktop.readUiAttachment`。授权后可用返回的 `reference` 和从 0 开始的字节 `offset` 分块读取 `{base64,next,done}`，每块最多 24 KiB。图片查看器提供当前栅格的 BGRA 字节和宽高。消息附件仅提供不超过 10 MiB 的内联数据，不跟随网址或打开磁盘路径。上下文与引用最长有效 30 秒，切换绑定、撤权、关闭或替换实例后失效。不得保存或记录引用。

桌面工具 `plugins.slots` 返回宿主版本、一级槽位、面板类型及宿主子槽的键类型。提供 `plugin` 查询指定插件的贡献和未生效原因，包括 `hidden`、`scopeUnavailable`、`grantRequired`、`unknownSlot`、`keyMismatch`、`replaced`。`eligible` 只表示符合登记和静态匹配条件，实际展示还取决于当前界面、键和可用数据。`plugins.panels` 的 `slot` 可区分面板位置。

在「插件管理 → 插件调试」分别核对注册、动作授权和实际挂载。宿主检查已有根组件和面板文档，区分加载中、失败和已加载。非面板入口按需显示。检查子槽位时使用独立解析器，不会在当前界面创建挂载。

本机项目后台需授权 `background.run` 和 `background.host.receiveUiAction`，启动后再订阅。给 `plugins.slots` 传 `plugin` 可查 `workerAction.state`，取值为 `workerStopped`、`workerInactive`、`workerNotSubscribed`、`workerBusy`、`workerQueueFull` 或 `eligible`。`workerAction.lastReceipt` 仅属于当前有效订阅，可为 `null`。点击提示只说明投递结果。`queued` 表示已入队，执行结果仍未知。`queueFull`、`busy`、`workerStopped`、`grantChanged` 和 `targetChanged` 均表示未送达。提前拒绝或订阅失效时可能没有新回执。再次点击前先核对后台和目标，禁止自动重发结果未知的写操作。

### SDK 与离线开发

[客户端 SDK](../../crates/foundation/work-plugin-api/sdk/CLIENT.zh-CN.md) 提供 `panel.i18n`、`panel.theme.subscribe`、`panel.metrics()` 和 `panel.exportDiagnostics()`。本地 schema 1 报告包含汇总耗时和最近最多 64 条调用结果分类，省略参数、动作名和返回正文，不读取宿主日志或上传。`migrateState` 需单独授权本机状态读取和事务写入。写后回读验证，仅在提交后的修订号仍匹配时尝试回滚。设备脚本用 `createServiceClient` 在双方互相授权连接并取得服务权限后，先核对精确版本再调用。

[离线开发工具](../../crates/foundation/work-plugin-api/sdk/DEVELOPMENT.zh-CN.md) 提供 `init`、`report`、`check`、`serve`、`simulate`、`test` 和 `pack`。`--screenshots` 检查本地 PNG，不打入 TAR。浏览器预览可模拟 `desktop.notify`。模拟授权检查通过后，仍须在实际宿主上验证面板与权限。

### 左侧图标栏

从 0.1.72 起，`sidebar.tabs` 面板在项目导航与会话之间打开。左右栏可以各自打开一个插件面板，独立校验作用域、授权和回包。左栏宽度为 280–340 像素。窗口变窄时会优先保留会话，必要时暂时折叠导航，宽度达到 922 像素时可停靠左栏，并为会话保留至少 600 像素。窗口宽度大于 700 且不足 922 像素时，左栏自动收起，可点击插件图标打开抽屉。宽度不超过 700 像素时隐藏左栏和图标栏。切换项目或禁用插件会释放原项目的左栏面板。

`panels/component.json` 的面板 ID 和 `slot` 必须与插件贡献一致。左栏沿用现有授权，不共享右侧浏览器绑定、项目子入口和 Agent Flow 上下文。旧版插件的 `inspector.tabs` 保持原有行为。

在 `plugin.json` 的 `contributions` 中添加以下入口。点击柱状图会打开同一插件中 ID 为 `usage`、作用域为 `device` 的 `inspector.tabs` 面板。定时任务插件可继续使用 `"icon": "clock"`，两个入口可以同时显示。

```json
{
  "type": "ui",
  "id": "usage-entry",
  "slot": "sidebar.rail.actions",
  "icon": "chartColumn",
  "scope": "device",
  "title": "Token 用量",
  "action": { "type": "openPanel", "target": "usage" }
}
```

`sidebar.rail.actions` 必须提供 `icon`。`composer.actions` 和 `composer.footer.items` 的动作可选配图标。例如 `"icon": "workflow"` 会显示分支图标，工具栏按钮为 28 像素，页脚按钮为 24 像素。悬停显示 `title`。图标按钮需要 `action`，不能声明 `text` 或 `metric`。图标名区分大小写，桌面端统一设置尺寸和主题颜色。安装器和桌面端都需支持所选图标与挂载点，旧宿主应省略输入区图标。

### 子槽位与可复用组件

在 v2 的 `slots.declarations` 中声明 `id`、挂载该槽位的 `component` 和 `mode`（`list` 或 `single`）。`component` 是本插件 `ui` 贡献的 ID。在 `slots.contributions` 中声明独立的 `id`、`target: { "owner": "插件 ID", "slot": "槽位 ID" }` 和本插件 `nested.components` 的 `component` ID。同一个组件在多个位置各有自己的挂载实例。

`operation` 可设为 `add`（默认）、`replace` 或 `wrap`。优先级按 `priority` 从高到低比较，相同优先级按插件 ID 和贡献 ID 排序。`single` 仅选最高排名的添加项。选中的替换项代替默认内容和添加项。包裹项按排名从外向内组合。`key` 精确匹配，省略表示只匹配无键实例。组件在连续渲染帧中保留当前实例。关闭对应界面、改变绑定或停用贡献会释放相关实例。

宿主预留 `workrpi.host` 命名空间。预设列表槽位有 `home-cards`、`sidebar-footer`、`composer-controls`、`session-row-menu`、`session-view`、`inspector-menu`、`markdown-code-block` 和 `markdown-code-after`。会话行键为会话 ID，代码块键为围栏语言。其他预设槽位无键。示例中的 `review-notes` 同时用于评审面板和 Rust 代码块。[评审工作台示例](../../examples/work-plugin-ui/plugin.json) · [跨插件添加、替换和包裹示例](../../examples/work-plugin-slot-companion/README.zh-CN.md) · [DSH 的槽位声明与生命周期](https://github.com/deepseek-ai/deepseek-harness/blob/841f76d3c51966375ebed9b25512ebce4ac02079/docs/subsystems/slots.zh.md#声明与生命周期)

### 工具消息进度样式

在 `workrpi.host` 中，`tool-message-status` 对应工具行右侧的状态位，`tool-message-progress` 对应展开结果内的进度区。两个槽位的 `key` 都使用精确工具名，例如 `delegate_task`。宿主会移除工具名的 `functions.` 前缀。

用 `scope: "session"` 的 `nested.components` 声明 `toolProgressStyle: "bar"` 或 `"ring"`，再用 `operation: "replace"` 覆盖一个或两个位置。组件读取宿主已验证的百分比。普通声明式组件可用 `wrap` 在原样式外加入内容。多个替换沿用槽位的优先级规则，停用贡献会回到下一个可用替换或宿主样式。

各工具可通过 `partialResult.details.progressPercent` 和 `result.details.progressPercent` 报告实际进度。`subagent` 等工具没有上报时保留运行图标。`delegate_task` 仍兼容旧协议，百分比来自工具输出 JSON 中的 `progressPercent`，最终结果也可通过 `details.progressPercent` 提供。宿主接受 0 到 100 的整数。缺少百分比时保留运行图标，进度样式组件等待后续数据。运行中收到带有 `rpi-delegation-progress` 标记的耗时估算时，详情和条形进度用 `≈` 标记估算值。

桌面端标题栏的小进度环只显示数字，悬停可查看完整百分比和进度来源。展开「结果」显示进度时，标题栏隐藏小环。工具组折叠且只有一个工具在运行时，委派进度也显示在组摘要中。多个工具同时运行时可展开查看各自的进度。完成时状态位显示对勾，展开结果可以查看最终报告的百分比。调用参数和输出仍由宿主提供。[条形进度插件示例](../../examples/work-plugin-tool-progress/plugin.json)

### 插件配置和启用引导

`settings.sections` 声明的字段保存在设备上，以插件、设置区和字段 ID 区分。插件可以使用清单的 `onboarding` 字段。`text` 提供引导说明，`settings` 指向该插件的设备级设置区。启用的插件在管理页显示引导及配置入口。关闭引导后会记住选择。

### 开发归档热重载

启动桌面前把 `RPI_WORK_PLUGIN_DEV_ARCHIVE` 设为本地 TAR 的绝对路径。桌面会检测归档更新，重新校验并重载同一来源的开发插件，已打开的同 ID 面板会更新。开发归档支持声明式 UI 和不请求宿主能力的客户端模块。需要原生资源或面板权限的插件使用常规导入和确认流程。可用 `RPI_WORK_CONFIG_DIR` 指定隔离的绝对配置目录，桌面和 CLI 使用相同位置。开发期间可在插件管理页停用贡献，原位替换 TAR 会保留停用状态。移除 TAR 会卸载该来源的开发插件。

## 独立项目工作区（macOS 预览）

在支持独立工作区的 Mac 上，手动选择市场中的单个工作区版本。后台检查只核验 TAR。主动下载时从同一版本目录获取匹配的完整 ZIP，核对来源、权限、ZIP 摘要和运行文件大小后再确认。取消、版本撤回、平台或摘要不匹配时不会登记新版本。工作区需逐项审核，不参与批量安装。启动仍需单独授权。

同一窗口保留上次成功安装任务时，来自相同目录的更新可复用已核验的压缩分块。缺少分块或旧任务、服务器忽略首次范围请求时下载完整包。错误的分段响应会中止更新。历史回退仍要求原有运行包可用。

本机插件归档正在校验时，`resources.status` 返回 `pending: true`。等待用户确认时 `form_open` 为真。两者均为假时请再检查已安装列表或错误提示，不能据此断定安装成功。

在支持此功能的 Mac 上，打开「资源目录 → 已安装 → 插件 → 导入插件 TAR / ZIP」，选择完整工作区 ZIP。预览权限、运行包大小及文件数量，确认后同时安装插件和运行包。也可以先导入 TAR，再从工作区启动页选择「导入运行包目录…」并选中配套 `runtime` 文件夹。安装不会自动启动服务。`desktop.workspace.launch` 允许服务在沙箱中读写当前本机项目和执行程序。交互终端需另行授权 `desktop.workspace.terminal`。仅对可信工作区和项目授权。点击项目入口或右栏页签只打开启动页，确认启动时选择与内置页签共存或设为项目默认。工作区就绪后可接收文件链接、行号和工作树差异，点击「恢复原生入口」可撤销默认选择。授权和默认选择彼此独立。

独立工作区可另申请本机权限 `desktop.workspace.follow`。选择在线会话，点「跟随本会话写入」开启自动文件导航，点「停止跟随」关闭。宿主只发送开启后成功完成的单文件编辑或写入位置，不发送会话正文或工具输出。隐藏工作区、切换会话或断开后停止。

要打开关联 Git 工作树的文件，请先把工作树单独登记为本机项目。在同一窗口的另一个会话分栏启动该项目的工作区并设为该项目默认。保存编辑并结束正在进行的快照或审核。在原分栏点开关联工作树的绝对文件链接，先查看只读预览，再点「在工作树分栏打开」。宿主通过节点重新核对两个项目、Git 关联和文件路径，只向目标实例发送相对路径与行号。缺少唯一匹配的实例或验证未通过时保留预览。不会自动登记项目、创建工作树或启动服务。

工作树和主项目使用各自的沙箱、服务和布局。工作树不能直接读取主仓库目录中的 Git 元数据，部分 Git 操作可能不可用。宿主会在启动时和运行期间定期核验获准的项目目录。删除、替换或重定向目录可能使服务停止，未保存内容会丢失。请先保存并停止工作区，再移动或移除工作树。

在支持此功能的 macOS 14 及以上工作区中，点击「隐藏后休眠」只为当前实例启用。默认关闭。页面隐藏至少 45 秒后，宿主请工作区核对未保存修改、终端、运行与调试状态。只有确认空闲才会把页面从窗口移除并交给 WebKit 调度，系统决定何时暂停执行。主服务和语言进程继续运行。再次打开原页签即可唤醒，核对保存状态后再切换项目。权限复核和进程监控在休眠期间继续。 描述符的 `idleSuspend` 缺省为 `false`，仅显式选择后可用。`window.workrpiIdleReady()` 只返回布尔值或其 Promise。

在配套 macOS 工作区选择「资源用量」后，宿主约每两秒采样一次直接启动的主服务进程。CPU 以单核 100% 计，多线程可能超过 100%。另行显示累计 CPU 秒数、常驻内存、可用时的累计磁盘读写量和启动时暂存的运行包文件总大小。另列主服务和当前存活子孙进程的合计，包括仍在该进程树中的语言服务、终端和工具。最多采样 64 个进程。无法确认归属、进程退出或采样超限时显示不可用。共享内存可能重复计入，进程退出后 CPU 秒数和累计读写量可能降低。WebView、项目文件和缓存占用不在此合计内。点击「内存提醒」依次切换 2、4、8 GiB 和关闭。达到阈值时就地提醒，不终止进程。点击「隐藏资源用量」停止采样。数值不发送给插件或会话。

在支持移窗的 macOS 工作区中，点击「独立窗口」把当前编辑器移出右栏。拖动标题栏可换屏，拖动边缘可调整大小。点「移回侧栏」或关闭独立窗口可回到原处。工作区仍在运行，只有「结束」才会停止服务。移窗复用同一网页、项目和进程。当前实例记住窗口位置，显示器变化后把窗口限制在可用屏幕内。切换项目或隐藏工作区时会收起独立窗口。确认、审核和引用入口留在所属工作台中。 运行描述符须显式声明 `separateWindow: true`，缺省关闭。工作区可以监听 `workrpi-presentation` 处理移窗引起的短暂失焦。

支持分屏恢复的工作区可记住最多四个编辑组、32 个标签位置和 16 个不同的普通文件。同一个文件可在多组显示。空白工作区启动时恢复左右或上下分屏、各组选中的文件、活动组及分屏比例。已有文件或手动导航优先。超限时仅保留普通标签布局，临时文档、终端、任务和差异页不作为分屏恢复。

工作区可在已授权的项目布局中保存字号、缩放比例、字体与快捷键预设标识。需要 `desktop.storage.get` 和 `desktop.storage.set`。布局不包含自定义按键序列、工具命令或完整设置文件。重新启动时只恢复支持的预设。多个窗口同时修改同一份旧布局时，先写入的版本保留，发生冲突的窗口停止保存布局。

本机工作区可单独申请 `desktop.workspace.recovery`，默认关闭。每个项目有四个恢复位置。点击「切换位置」选择编号，再点「本机恢复…」并确认检查该位置。若为空，核对当前文件路径后启用保护。要保护另一个文件，打开它并选择另一个空位置，逐个确认。切换位置会关闭预览，其他位置已启用的保护继续工作。位置编号旁显示当前启用的数量，停止保护只影响所选位置。

工作区可见时每两秒检查一次。每个普通 UTF-8 文件的路径、原文和编辑内容合计最多 12 KiB JSON。隐藏工作区、切换会话或授权变化会停止全部保护。保存文件或停止保护后保留最后一份已核验副本。满七天后下次确认检查该位置时清除过期副本。已有副本可保留、永久删除或确认交给当前工作区预览。升级、卸载或更换项目目录前请逐个检查各位置。 若原文件已移走，支持此功能的工作区可对照备份时的原文并恢复到未命名副本。 宿主在 `recovery` 事件中附加 `missing: true`，工作区不得访问或重建原路径。

本机独立工作区可单独申请 `desktop.workspace.context`。在 macOS 前台会话调用桌面工具 `plugins.workspace_context`，参数为 `{}`。请先聚焦工作区中的普通已落盘文件，在原生确认框核对相对路径、光标、选区行号、只读和未保存状态，再选择「允许一次」。行号和 UTF-16 列号从 1 开始。不会提供正文、其他标签、终端或草稿。路径超过 512 个 UTF-8 字节、隐藏文件、符号链接、差异页或后台会话不可用。取消、切换、撤权、超时或确认后状态变化时没有结果。可在桌面工具设置中单独关闭此动作。 宿主主动调用 `workrpiEditorContext()`，只接受序列化对象 `{"path":"src/main.rs","line":1,"column":1,"selection":null,"dirty":false,"readOnly":false}`，选区可为首尾行数组。

独立工作区可单独声明 `desktop.workspace.review` 本机授权。启用布局存储后，在空闲在线会话打开并保存普通项目文件，点「记录下轮文件快照…」并确认路径。看到「等待下一轮」后，可打开其他文件并点「添加当前文件…」，逐个确认，最多八个文件。确认完毕后发送任务。下一轮成功结束并刷新权限后，宿主逐一核对已记录写入的文件。点最新轮次文件旁的「工作区审核…」并确认，查看两个完整版本和工具记录相符的对照。每次审核一个文件。其他分栏写入时仅暂停相应文件的审核，写入成功或结果不明时该文件的记录失效。保留只记录本次决定，撤销需原生确认、校验预期摘要并回读。若要观察尚不存在的文件，点「预登记新路径…」，在项目已有目录选择新文件名，再确认路径。不会立即创建文件。选择或确认尚未完成时，隐藏工作区、切换会话、变更授权或发起另一项记录请求会使旧请求失效。请重新选择。此路径占用一个快照位置，支持下一轮首次写入和随后逐次完成的编辑。每次都须有匹配的补丁。重叠操作、再次整文件写入或回执不全时停止审核。可保留文件或选择「移到备份…」，确认后按已核对的摘要移动到同目录的 `<原文件名>.review-backup`。不会覆盖同名文件。备份在项目内，可能出现在 Git 变更中。已记录的现有空文件可以撤销到零字节，文件仍保留。仅凭新增内容的补丁无法判断文件是否为本轮新建。没有匹配快照时只能查看原始差异。点「丢弃全部快照」可清空待审记录。隐藏、切换会话、断线或撤权会丢弃内存中的记录。 `review` 事件附带布尔字段 `verifiedSnapshots: true`。视图未收到此标记时应拒绝返回审核票据。

确认记录时，宿主也会核对本窗口同一节点、同一项目和工作树中其他会话分栏对该文件的写入。观察到写入开始时暂停审核，明确失败或取消后解除暂停。观察到写入成功时停止审核，在本机显示来源会话。来源分栏关闭、切换或失去连接导致结果不明时，请重新检查磁盘内容。已完成的决定不会自动回滚。其他窗口、未打开的会话、终端和外部编辑器的写入不能据此归因。 提供者只收到 `reviewClose`、票据和 `stale: true`，不接收来源身份。

支持文件拖放的本机工作区获得 `desktop.insertDraft` 授权后，可从侧栏或独立窗口将普通项目文件拖到所属工作台当前会话的文字输入区。核对原生预览后确认追加相对路径，最多 16 个文件。隐藏、切换、取消或撤权会停止追加。不会自动发送或导入附件。 宿主检查原生手势与输入区位置后调用 `window.workrpiDroppedPaths?.()` 一次。返回项目相对路径数组的 JSON 字符串，最多 4096 UTF-8 字节。2.5 秒内未取、位置改变、目录、链接或隐藏路径均拒绝。不可用时返回 `null`。

工作区自带的临时引用预览会在隐藏或切换会话时收到清空通知。仅当用户确认原生预览后才追加草稿。 在 `workrpi-context` 中单独发送 `resetDraft: true`，不包含会话标识。

切换页签保留实例。结束、切换项目或卸载前先保存。宿主定期复核运行中的工作区。撤权、启用安全模式、设备策略拒绝或无法确认授权时，宿主会在下次检查时结束实例，未保存的改动可能丢失。内置编辑器仍可用。卸载时可选清理摘要匹配的运行包。已停用、撤权或内容变化时可能需要单独管理。远程项目不启动本机服务。

声明布局读写权限的工作区可恢复本机项目的普通文件路径、活动行与常用窗口布局，最多 16 个文件。快照不包含未保存的正文。启用草稿引用时，在当前项目中选择会话，点击「引用选区」或「引用诊断」，核对原生预览后追加到草稿。每次最多 4096 个 UTF-8 字节。取消、切换会话或撤权会中止请求，不会自动发送。工作区启动失败或加载超时可从右栏重新打开并确认重试。

`desktop.workspace.launch` 仅用于单个 `scope: project` 的 `inspector.tabs` 入口，需 `localOnly: true`，可选 `desktop.workspace.terminal`、`desktop.workspace.follow`、`desktop.workspace.review`、`desktop.workspace.context`、`desktop.workspace.recovery`、`desktop.insertDraft` 及成对的 `desktop.storage.get` 和 `desktop.storage.set`。所有动作均须为本机授权，禁止混合其他面板授权、后台任务或 `limits`。这些授权没有 JS 调用方法。组件 HTML 是单个 `application/json` 脚本数据块，声明 `platform`（`macos-aarch64` 或 `macos-x86_64`）、`sha256`、字符串数组 `arguments`、`cookie`、`readyPrefix`，以及 `tokenEnv` 和 `credentialPrefix` 之一。每个命令行参数独立传入，`{project}`、`{web}`、`{profile}` 分别展开为项目、静态资源和临时配置目录。只接受本机 `127.0.0.1` 的随机端口。服务向标准错误写入 `readyPrefix` 加 `http://127.0.0.1:<端口>/`。默认独立认证通过 `credentialPrefix` 加 `http://127.0.0.1:<相同端口>/?token=<随机值>` 从私有管道传入。令牌仅接受 32 至 128 个 ASCII 字母、数字、短横线或下划线。宿主通过隔离的 HttpOnly Cookie 交付，不将令牌写入浏览器地址或日志。未申请终端的旧版可使用 `tokenEnv`。工作区实现 `window.workrpiWorkspace()` 返回 `loading`、`ready` 或 `dirty`，通过 `workrpi-open` 的 `detail` 接收 `{kind: "file" | "diff", path, line}`。路径相对项目，行号从 1 开始，可为空。

自动导航复用 `workrpi-open`，事件仅包含 `kind: file`、`follow: true`、项目相对路径 `path` 与可空行号 `line`。接收者应保留焦点，跳过有未保存编辑的情形。

审核复用 `workrpi-open`，`kind` 为 `review`，另含 `ticket`、相对 `path`、`line`、`before` 和 `after`。仅当相应只读对照可见且无未保存编辑时，`window.workrpiReview()` 返回该票据，其余情况返回 `null`。`reviewClose` 只清理对应票据。工作区不能请求宿主写文件。

宿主在就绪时及显示设置变化时投递 `workrpi-context`，其 `detail` 包含 `locale`、`theme` 及首次可选的 `resume`。有成对存储授权时，宿主读取 `window.workrpiSnapshot()` 返回的 JSON 字符串，字段限于 `files`、`active`、`line`、`sizes`、`visible`，每份至多 15 KiB。按插件、节点、项目和根目录隔离。并发写入比较旧值，冲突后保留原数据。用户主动点击且持有草稿授权时，宿主读取 `window.workrpiExcerpt(kind)` 的纯文本，`kind` 为 `selection` 或 `diagnostics`，空值表示不可用。窗口没有通用脚本调用桥。服务启动限制 20 秒，页面持续加载或重连限制 45 秒。

运行包位于配置目录的 `workspace-runtimes/<插件 ID>/<摘要>/`，包含 `server` 和 `web/index.html`。按相对路径的 UTF-8 字节排序，对每个普通文件依次输入路径、NUL、八字节大端长度、文件原文，计算 SHA-256。拒绝链接，合计最多 1 GiB、16384 个文件。新授权仅在支持工作区的构建生效，普通插件沙箱和授权保持不变。

### 本机工作区 ZIP

外层为无注释、无分卷、无目录条目的标准 ZIP，最大 512 MiB。所有条目共用一个顶层文件夹。该目录直接包含一个 `.tar`、对应的 `.tar.sha256`（小写摘要、两个空格、文件名和换行）、`runtime.sha256`（小写摘要和换行）以及 `runtime/` 下的服务和静态资源。可附带打包器生成的索引、许可证、说明及离线安装辅助文件。宿主不执行附带脚本。普通面板、全局资源、后台脚本和外部依赖不接受此封装。

权限仍绑定到内层 TAR 摘要，预览同时绑定整个 ZIP 的 SHA-256。确认后在私有临时目录中解包并核对工作区描述中的摘要，拒绝路径越界、链接、大小写冲突和不匹配的架构。已有匹配副本可复用，已有冲突副本原样保留。登记失败只清理本次新增且摘要未变的副本。市场、CLI、版本历史和导出仍使用 TAR，迁移工作区应保留配套 ZIP。

## 富面板

v2 插件可在 TAR 内附上 `panels/component.json` 和它引用的 UTF-8 HTML。组件清单沿用 Component Bundle schema 1，`id` 和 `version` 须与 `plugin.json` 一致，版本采用三段数字格式（如 `1.0.0`）。每个面板使用 `inspector.tabs`、`sidebar.tabs`、`workspace.center.tabs`、`workspace.editor.tabs`、`workspace.bottom.panels` 或 `workspace.floating.panel` 和 `protocol: 1`，`id` 对应同插件的页签贡献，`entry` 相对于 `panels/`。最多 16 个面板，每个 HTML 入口最多 64 KiB，组件 Bundle 的 UTF-8 JSON 编码最多 2 MiB。没有动作或客户端模块的富面板使用原生排版。桌面组件清单禁止声明 `runtime`。

```sh
COPYFILE_DISABLE=1 tar --format=ustar -cf review-workbench-panel.tar \
  -C examples/work-plugin-rich-panel plugin.json panels
rpi-work install ./review-workbench-panel.tar
```

选择项目后，从首页的评审卡片或右侧页签打开面板。桌面按需把 HTML 投影为原生标题、列表、表格、代码及格式化文字。有序列表默认从 1 开始，也支持非负整数 `start`。链接和图片只显示文字，脚本、样式和表单不参与渲染。页签继承贡献的作用域、可见性和排序。文档缺失、读取失败或没有可见内容时，显示贡献里的 `text`。同一归档的更新和移除会随注册变更替换或释放面板内容。[富面板示例](../../examples/work-plugin-rich-panel/panels/component.json)

### 交互式面板

在 `panels/component.json` 的 `actions` 中把动作 ID 映射到能力。一个 Bundle 的所有页签共享这组声明。交互式页签可使用 `device`、`project`、`sessionMaybe` 或 `session` 作用域。设备级及可选会话页签可在未选择项目时打开。草稿和通用节点动作需要项目或会话绑定。

| 能力 | 调用参数与效果 |
| --- | --- |
| `desktop.insertDraft` | `{ "text": "…" }`，向当前编辑中的草稿追加最多 4096 字节的文本，返回 `{ "inserted": true }`。用户可编辑草稿并自行发送。 |
| `desktop.usageNodes` | `{}`，返回本机和当前已连接远程节点中可查询的 `{ id, name }` 列表。 |
| `desktop.queryUsage` | `{ "nodeId": "…", "startMs": 0, "endMs": 1 }`。时间为 Unix 毫秒，包含起点，排除终点。返回按会话、供应商和模型汇总的 `sessions`，以及 `incompleteSessions`、`skippedRecords`、`truncated`。会话行使用 `sessionId`、`projectId` 和 `requests`，以及有记录的 `provider`、`model`、`input`、`output`、`cacheRead`、`cacheWrite`、`totalTokens`、`cost`。 |
| `desktop.queryUsageEntries` | `{ "nodeId": "…", "startMs": 0, "endMs": 1, "cursor": null, "limit": 128 }`。按节点增量读取助手用量。`cursor`、`limit` 可省略。 |
| `desktop.readToolDefinitionUsage` | 仅限 `localOnly: true`，传 `{}`。返回当前本机会话的 `{sessionId,count,estimatedTokens}`。仅统计活动工具目录的名称、说明与参数结构，不提供原文或调用权限。目录缺失、截断、代次变化或超过 128 个时估算为 `null`。 |
| `desktop.readExtensionHistory` | 本机跨会话统计。传 `{extension, watch?, startMs?, endMs?, after?, sinceMs?, cursor?}`。省略时间读取设置和版本，时间区间为左闭右开，最长 366 天。`watch` 为真时监听导出目录的 `revision` 变更，通过 `hostState.extensionHistory` 通知刷新。 |
| `desktop.setExtensionCollection` | 独立授权。传 `{extension, history, context}`，把两个布尔开关原子写入扩展公开目录的 `collection.json`。 |
| `desktop.readExtensionSnapshot` | 仅限 `localOnly: true`，传 `{ "extension": "扩展名" }`。扩展须在 `dependencies` 中声明。读取本机当前会话公开的 JSON 对象，返回 `{sessionId, value}`，无文件时 `value` 为 `null`。 |
| `desktop.storage.get` | `{ "key": "summary" }` 返回 `{ "found": true, "value": … }`。键不存在时 `found` 为 `false`，`value` 为 `null`。 |
| `desktop.storage.set` | `{ "key": "summary", "value": … }` 原子替换一个 JSON 值，成功返回 `{ "stored": true }`。 |
| `desktop.storage.delete` | `{ "key": "summary" }` 删除一个键。返回的 `deleted` 表示原来是否存在。 |
| `desktop.readSessionTrace` | `session` 作用域专用。传 `{}` 读取绑定会话的最新一页，传 `{ "cursor": nextCursor }` 从同一面板返回的游标向前读取。响应含按原生顺序排列的 `messages`、`nextCursor`（无更多页时为 `null`）及 `olderUnavailable`（节点缺少所需分页元数据时为 `true`）。消息包含用户输入、模型请求、工具调用与结果或上下文摘要。文本预览使用 `{ text, truncated }`。 |
| `desktop.readLangfuseTrace` | `session` 作用域专用。`{ "type": "traces", "cursor"? }` 分页读取绑定会话的逻辑根。`{ "type": "observations", "traceId": "…", "cursor"? }` 分页读取同一 Trace 下的节点。`{ "type": "detail", "traceId": "…", "observationId": "…" }` 读取单节点详情。返回 `{ rows, nextCursor }`，游标用于继续相同查询。节点读取数据目录中的 `langfuse-read.json`，验证 Trace 归属后向 Langfuse v2 发出只读请求。 |
| 节点能力，例如 `node.sharing.read` | 使用能力定义的 JSON 参数。宿主通过当前节点已有的组件目录选择启用且获准提供该能力的组件，沿用节点认证与本机限制，并核对调用时的组件摘要。节点须支持带摘要的组件调用。 |

[桌面插件 SDK 与宿主接口](../../crates/foundation/work-plugin-api/sdk/README.md) 列出了文件、Git、后台测试、HTTPS、模型请求、工具状态及通知的权限、参数和限制。

#### 可执行的斜杠命令

在 `plugin.json` 的 `contributions` 声明命令。根名称使用小写字母开头的小写字母、数字和连字符，最长 24 字节。子命令以单个空格分隔，使用与补全相同的词条规则。一个插件可以声明同一根名称下的多个子命令。内置命令、原生会话命令和提示词模板优先，不同插件不能注册同一命令根。

```json
[
  {"type":"ui","slot":"composer.commands","scope":"project","id":"open","title":"/stats","action":{"type":"openPanel","target":"tools"}},
  {"type":"ui","slot":"composer.commands","scope":"project","id":"count","title":"/stats count","action":{"type":"runCommand","target":"tools"}}
]
```

`openPanel` 和 `openSettings` 只导航到同插件且作用域允许的面板或设置页。`runCommand` 打开该插件的 `inspector.tabs` 交互面板，使用新的面板实例。面板必须在 `panels/component.json` 的 `actions` 中声明 `"take":{"capability":"desktop.takeSlashCommand"}`。安装时需要用户单独授权，已有授权不会继承。面板就绪后调用 `await work.call('take', {})`，一次性取得 `{command:"/stats count",args:"你好"}`。没有待处理命令时返回 `null`。参数限单行、最多 4096 个 UTF-8 字节。切换会话、卸载面板、撤权或变更插件版本会让待处理命令失效。

执行结果可在面板中显示。通知、文件、网络和会话操作仍需分别授权。命令不会自动把输入发送给模型。动态补全继续通过 `desktop.setComposerCompletions` 提供，不能自行注册执行权限。参见[文本统计示例](../../examples/work-plugin-commands/plugin.json)。旧宿主不识别新挂载点，发布插件时请将 `engines.work` 下限设为实际支持该接口的宿主版本。

#### 本机插件快捷键与分组

在「插件管理」点「按授权状态分组」查看有登记授权、无登记授权和已停用的插件。列表顺序仅影响当前界面，实际操作仍需检查当前授权。在「入口设置」找到 `command.shortcuts`，选择 `mod-shift-j`、`mod-shift-k` 或 `mod-shift-u`，也可点「恢复默认快捷键」。`mod` 在 macOS 对应 Command，其他平台对应 Ctrl。覆盖项只属于当前设备、插件 ID、归档摘要和入口，不随布局导入。过期登记、冲突组合和安全模式下不能新设覆盖项。内置快捷键优先，多个可用插件争用同一个组合键时不会执行。旧版继续使用清单默认值。

#### 输入框补全

固定候选写在 `plugin.json` 的 `contributions` 中，面板未打开时也可使用。只填词条和可选说明，不带 `action`、`icon`、`metric`、`tool` 或表单字段。

```json
{"type":"ui","slot":"composer.completions","id":"reviewer","scope":"project","title":"@reviewer","text":"评审 Agent"}
```

六种面板位置中已挂载、绑定项目且有授权的交互面板均可发布动态候选。在 `panels/component.json` 的 `actions` 中声明 `"update":{"capability":"desktop.setComposerCompletions"}` 并授权。通过已连接的面板端口发送下列消息。

```js
port.postMessage({type: 'call', id: '1', action: 'update', arguments: {items: [
  {token: '@设计', description: '设计 Agent'}, {token: '#排版'},
  {token: '/team'}, {token: '/team list', description: '列出成员'}
]}});
```

- `#src/main.rs` 等相对路径候选可由清单或已授权的动态列表提供。每段至少含一个字母或数字，另允许 `-_.`。不能有空段、空格、反斜线、冒号或目录跳转。确认后只插入去掉 `#` 的路径文本，不查找、读取或添加文件。请将使用此格式的插件最低版本设为 0.1.94，旧宿主会拒绝这种词条。
- 每次调用整体替换当前挂载的候选，返回 `{count}`。传 `{items:[]}` 清空，面板卸载后自动失效。最多 100 项，忽略大小写后不可重复，整个请求仍受参数大小限制。任一条无效时保留上次列表。
- 词条最多 120 个 UTF-8 字节，单行说明最多 240 字节。`@` 和 `#` 后可用中英文等字母、数字及 `-_.:`，至少含一个字母或数字。`/` 后用合法命令名，参数用单个空格分隔，每个参数遵循上述单词规则。命令名和完整参数候选分别声明。
- `@` 和 `#` 在行首或空白后按前缀匹配。`@` 候选与项目文件共用菜单，`@` 后带引号的文件名或含 `/` 的路径只查文件。斜杠命令在草稿开头匹配，已有命令和模板优先。动态候选优先于同名固定候选。
- 用方向键选中候选，Tab、Enter 或鼠标点击写入草稿，Esc 关闭。插件收不到原始按键和草稿，观察输入需要单独授权 `desktop.observeInput`。补全仅写入显示的词条，不自动发送、分派 Agent 或执行技能。宿主调用技能仍使用 `/skill:名称`。

[可运行的示例清单](../../examples/work-plugin-completions/plugin.json)和[面板代码](../../examples/work-plugin-completions/panels/choices.html)展示了两种方式。需要使用支持该挂载点和能力的桌面及安装器。

#### 项目入口和项目会话

下面的 `contributions` 分别声明添加项目、项目树和右键菜单入口。目标必须是同一插件的 `project` 级右栏、中央、编辑器、浮动或底部面板。普通添加项目流程不变。在添加项目窗口选择插件操作时，只有项目注册成功且窗口仍在原位置才会打开面板，不自动新建普通会话。仅声明 `home.cards` 不会添加这些入口。右键菜单绑定被点击的项目。面板可通过 `desktop.observeWorkspace` 返回的 `projectAction` 区分来源，值为触发打开的项目操作 ID，常规打开时为空。

```json
[
  {"type":"ui","id":"setup","slot":"project.create.actions","scope":"project","title":"Review","action":{"type":"openPanel","target":"overview"}},
  {"type":"ui","id":"reviews","slot":"project.tree.actions","scope":"project","title":"Reviews","action":{"type":"openPanel","target":"overview"}},
  {"type":"ui","id":"new-review","slot":"project.row.menu","scope":"project","title":"New review","action":{"type":"openPanel","target":"overview"}},
  {"type":"ui","id":"overview","slot":"inspector.tabs","scope":"project","title":"Review"}
]
```

在 `panels/component.json` 的 `actions` 中分别申请两项能力，均要求 `localOnly: true`。只有当前本机项目的交互面板可调用。

```json
{
  "models":{"capability":"desktop.listProjectModels","localOnly":true},
  "review":{"capability":"desktop.openProjectSession","localOnly":true}
}
```

- `desktop.models.capabilities` 是可独立授权的本机项目面板操作，参数为 `{}`。返回 `{models,revision,truncated}`。每项只有 `provider`、`id`、`text`、`reasoning`、`contextWindow` 和 `maxTokens`。后四项未知时为 `null`。遵循 `limits.models`，不返回服务地址、密钥或自定义名称。旧的 `desktop.models.list` 保持原样。项目后台不支持此权限，旧宿主拒绝未知声明。见 [Agent Team](agent-team.zh-CN.md)。
- `desktop.listProjectModels` 接收 `{}`，返回 `{models:[{provider,id}],truncated}`。无须先打开项目会话。
- `desktop.openProjectSession` 示例请求如下。宿主原生确认后创建或复用本机 RPI 会话，按需插入草稿，返回 `{opened:true,inserted:boolean}`。发送由用户决定。请求状态不明时先检查侧栏和草稿。

```json
{"key":"weekly-review","title":"Review","tools":"read","draft":"Review the changelog.","onlyIfEmpty":true}
```

`key` 为 1–96 个 ASCII 字母、数字、下划线或短横线。插件、项目、目录、工具范围和键共同确定会话。`title` 最多 120 字节。`tools` 仅允许 `none`、`read`、`edit`，分别对应无工具、只读和读写文件。`model` 可选，填写 `{provider,id}` 不修改全局默认模型。`draft` 可选，最多 8192 UTF-8 字节。`onlyIfEmpty` 默认为 `false`，设为 `true` 时仅向无历史消息的对话写入草稿。已有草稿不会被覆盖。请求不能指定目录、项目、会话 ID 或发送动作。

#### 动态侧栏成员

`desktop.setProjectEntries` 由当前 `project` 面板单独申请。调用 `{ "items": [{ "id": "weekly", "title": "Weekly review" }] }` 替换这个面板在当前窗口的子项，返回 `{ "count": 1 }`。空数组清空列表。插件需要已启用的 `sidebar.entries` 入口，使用 `openPanel` 指向同一项目面板。最多 16 项，ID 由 1–96 个 ASCII 字母、数字、下划线或短横线组成且不重复，标题最多 96 字节且无控制字符。宿主按节点、项目、插件、面板和注册版本隔离列表，切换项目后由面板重新发布。

点击子项会显示所属面板并更新 `desktop.observeWorkspace` 的 `projectEntry` 字段。`id` 表示选中的子项，`sequence` 随点击递增。子项不能指定命令、会话 ID、执行参数或自动发送文本。面板自行决定如何显示选中项。

#### 用量分时统计和增量同步

`desktop.queryUsage` 可附加 `ranges`，最多 168 个 `{ startMs, endMs }`，均须在外层区间内。区间可以重叠。一次扫描返回原有汇总和按请求顺序排列的 `buckets`。每项包含 `startMs`、`endMs`、`requests` 和可确定的用量及费用合计。空区间内没有请求时 `requests` 为零。省略 `ranges` 保留旧响应。汇总仍有单会话 1,024 条、单次 16,384 条消息、256 个会话和 15 秒的上限。面板响应超出预算时优先保留分时数据，`truncated` 为 `true`。

增量查询和汇总查询分别授权。面板通过 `desktop.usageNodes` 选择节点。首次调用 `desktop.queryUsageEntries` 时省略 `cursor`。以下是一次增量响应。

```json
{
  "nodeId": "rpi-work://local",
  "entries": [{"sessionId":"s1","entryId":"e1","timestamp":100,"provider":"example","model":"m","input":8,"output":4,"cacheRead":0,"cacheWrite":0,"totalTokens":12,"cost":0.01}],
  "removed": [{"sessionId":"s1","entryId":"e0"}],
  "nextCursor": "opaque", "hasMore": false, "reset": false,
  "incompleteSessions": 0, "skippedRecords": 0, "truncated": false
}
```

- 时间为 Unix 毫秒，包含起点、排除终点。按 `(nodeId, sessionId, entryId)` 先删除 `removed`，再用 `entries` 覆盖或新增。原生 UUIDv7 分支副本按最早注册的会话归属，较早副本在后续批次出现时，旧归属会被移除。旧格式 ID 仅在单个会话内去重。缺失的数值字段省略。接口不返回聊天正文、工具结果或文件路径。
- 每页最多返回 `limit` 项变更（1–128，默认 128）。即使本页为空，只要 `hasMore` 为 `true` 就保持时间范围不变，传入 `nextCursor` 继续。应用变更后再保存游标。`hasMore` 为 `false` 时保留该游标供下次轮询，此时可以移动或扩大区间。建议先同步最近一小时，再扩大到七天。后台会检查原生来源指纹，能发现时间较早的补录和分支变化。
- 每个节点保留最近 4 个内存同步状态。首次读取、游标过期或节点重启后 `reset` 为 `true`。另建快照并保留旧缓存供显示，等所有页读完且没有截断、跳过或不完整记录后再整体替换。读取失败不会单独产生删除事件。同步最多跟踪 4,096 个会话，每会话检查 16,384 条消息，每个游标最多保留 16,384 条用量记录或 8 MiB。达到记录或字节限制时检查 `truncated`，缩小区间重试。单节点同时只能执行一次用量读取。

#### 插件本地存储

三种存储操作需各自声明并授权。宿主按已授权插件 ID 隔离，同一设备上同一插件的不同面板、节点和版本共用数据，重启后可读。请把 `nodeId` 纳入缓存键。键为 1–128 字节、不含控制字符的 UTF-8 文本，每个插件最多 2,048 个键。单值序列化后最多 15 KiB，整次调用仍受 16 KiB 参数限制。可分块保存记录，最后写入索引和游标。宿主不自动清理过期值，插件负责保留期限、聚合和图表。不要存储密钥或聊天正文。

`desktop.storage.get/set/delete` 的参数可加 `scope: "panel"`，将数据限制在当前面板文档的内存中。每份文档最多 32 个键，键和值沿用持久存储的大小限制。失焦卸载 WebView 时保留，关闭或替换文档时释放。恢复面板需重新授权检查和订阅，权限、句柄和未完成调用不随数据恢复。

历史读取和采集开关均要求 `localOnly` 及清单声明的扩展依赖。扩展拥有公开目录下的 `stats.db`，版本 1 提供 `panel_events(seq,at_ms,session_id,body)` 和时间索引 `panel_events_time(at_ms,seq)`。每页最多 128 条、约 48 KiB。用 `nextCursor` 继续读取相同窗口，`revision` 固定本轮上界。滑动刷新传上轮版本 `after` 和上轮截止时间 `sinceMs`。正文必须是专门用于共享的 JSON 摘要，面板不能传路径或 SQL。

原生扩展可将专门供面板读取的摘要原子替换到 `$RPI_CODING_AGENT_DIR/extension-snapshots-v1/<扩展名摘要>/<会话 ID 摘要>.json`。默认根目录是 `~/.rpi/agent`。两个摘要均为原始 UTF-8 文本的 SHA-256 小写十六进制。仅接受最多 32 KiB 的 JSON 对象。任何已声明此依赖并获准读取快照的面板都能读取该会话的导出，请勿写入凭据、请求头或原始消息。面板不能传入路径或指定其他会话。

#### 实时宿主投影

每个订阅需要在组件清单中声明并单独授权。动作接受 `{ "subscribe": true }` 并返回当前 `{ field, value, subscribed }`。传入 `{ "subscribe": false }` 可读取当前值并结束该字段的订阅。值变化时，端口收到 `{ type: "hostState", field, value }`。投影仅来自当前窗口。订阅随面板关闭或授权撤销结束。

| 能力 | `field` | 投影 |
| --- | --- | --- |
| `desktop.observeContext` | `context` | 提供 `sessionId`、`local`、`tokens`、`window`、`percent`、`threshold`、`estimated`。未选会话时为 `null`，没有记录的数值为 `null`。 |
| `desktop.observeSession` | `session` | 当前 `id`、`projectId`、标题、活动状态和归档状态。未选会话时为 `null`。 |
| `desktop.observeWorkspace` | `workspace` | 当前窗口的连接状态、本机标记 `local`、当前节点 ID 和当前项目的 ID、名称。旧宿主可能省略 `local`。 |
| `desktop.observeChat` | `chat` | 当前已加载会话最近最多 12 条用户或助手消息，包含 `id`、`role` 和截至 768 字节的 `text`。 |
| `desktop.observeInput` | `input` | 当前草稿的 `text` 和 `truncated`，最多 4096 字节。 |
| `desktop.observeTheme` | `theme` | 当前主题 ID、明暗模式和颜色，格式与普通主题消息一致。 |

`desktop.` 命名空间由桌面宿主保留。`localOnly: true` 要求当前面板绑定本机节点。桌面按当前导航计算节点、项目和会话，组件请求只携带动作 ID 和参数。作用域由对应的 `inspector.tabs`、`sidebar.tabs`、`workspace.center.tabs`、`workspace.editor.tabs`、`workspace.floating.panel` 或 `workspace.bottom.panels` 贡献声明。

导入时，确认按钮会为当前 TAR 的 SHA-256 授权预览列出的全部能力。安装新摘要时重新确认。CLI 对每个能力传入一次 `--grant-panel`，批量更新只处理无需重新授权的插件。

```sh
COPYFILE_DISABLE=1 tar --format=ustar -cf review-workbench-interactive.tar \
  -C examples/work-plugin-interactive-panel plugin.json panels
rpi-work install ./review-workbench-interactive.tar \
  --grant-panel desktop.insertDraft --grant-panel node.sharing.read
```

在支持交互宿主的桌面选择项目，从首页卡片或右侧的 **Review actions** 页签打开示例。面板的两个按钮分别写入草稿和读取当前节点共享状态。[可安装示例](../../examples/work-plugin-interactive-panel/panels/review.html)

面板文档在隔离 iframe 中运行。允许归档内的内联脚本、内联样式、打包客户端模块和 `data:` 图片。页面向 `parent` 发送 `{ type: "rpi-component-ready", protocol: 1 }`，从 `rpi-component-init` 消息的 `ports[0]` 取得专用端口。向端口发送 `{ type: "call", id, action, arguments }`，等待 `{ type: "result", id, value }` 或 `{ type: "result", id, error }`。请求 ID 最长 64 字节，字符为 ASCII 字母、数字、下划线和连字符。最多 8 个待处理请求，每次参数最多 16 KiB，节点结果最多 64 KiB。面板脚本应处理错误，使用 `textContent` 显示用户或节点返回的字符串。

握手后和 WorkrPi 主题变化时，端口会收到 `{ type: "theme", id, mode, values }`。`id` 是主题 ID，`mode` 为 `light` 或 `dark`，`values` 还可包含状态色 `--red`、`--green`、`--gold`。基础色包括 `--bg`、`--card`、`--fg`、`--muted`、`--line` 和 `--accent`。面板可用它们更新自己的 CSS 自定义属性与 `color-scheme`。

用量查询读取节点已经保存的原生助手记录和活动会话的历史。费用使用记录中的金额。某项用量缺少原始字段时，该会话与模型的汇总会省略该项。旧协议记录、无法归属的数据和扫描上限会反映在结果的覆盖字段中。[Token 用量示例](../../examples/work-plugin-token-usage/README.zh-CN.md)

关闭页签、窗口失焦或停用插件会撤销当前面板桥。严格会话页签在绑定变化时撤销面板桥。可选会话页签在当前工作区获得首个绑定时保留面板桥。更换归档或移除插件会使旧授权失效。插件设置的「撤销面板授权」会保留插件贡献并切换到纯文本。再次导入归档可重新授权。已经由节点接收的动作可完成，关闭面板会丢弃返回值。交互渲染不可用或载入失败时显示贡献的 `text`。

#### 客户端模块和包内资源

`panels/client.json` 可为 HTML 入口增加一个 ES 模块及命名资源。每个入口和它的内联模块、资源合计最多 64 KiB。模块应预先把依赖打包为单个 UTF-8 `.mjs` 文件，随 TAR 放入 `panels/client/`。宿主在隔离文档中加载它，不为它提供文件系统或网络加载接口。文本、JSON 和 CSS 以字符串提供，PNG、GIF、JPEG 及 WebP 以可用于 `<img>` 的数据 URL 提供。模块通过 `globalThis.workPluginAssets` 访问同一入口的资源。

```json
{
  "usage.html": {
    "module": "client/usage.mjs",
    "assets": { "labels": "client/labels.json" }
  }
}
```

macOS 使用 WKWebView，Linux X11 使用 WebKitGTK，Windows 使用 WebView2。无法建立隔离宿主时使用声明式文本回退。

Windows 安装 WebView2 Runtime 后，可从仓库根目录运行以下回归。测试在临时设备配置中导入示例 TAR，以独立 Win32 窗口加载正式 WebView2 面板，检查调用、授权撤销和握手超时通知。

```powershell
cargo test --locked --manifest-path apps/work-desktop/Cargo.toml --test panel_windows_smoke
```

macOS 可运行原生桥回归，检查沙箱隔离、端口握手、动作往返、超时和释放。

```sh
scratch=$(mktemp -d "${TMPDIR%/}/work-plugin-panel.XXXXXX")
xcrun clang -fobjc-arc -I apps/work-desktop/src/plugins \
  tests/e2e/verify-desktop-plugin-panel.m -framework AppKit -framework WebKit \
  -o "$scratch/verify"
"$scratch/verify" apps/work-desktop/src/plugins/panel_bridge.js
"$scratch/verify" apps/work-desktop/src/plugins/panel_bridge.js --no-handshake
```

Linux 原生桥回归需要 Xvfb、GTK 3 和 WebKitGTK 4.1 的开发库。从仓库根目录运行以下命令，可验证隔离、主题、宿主事件、请求边界和 X11 焦点归还。

```sh
scratch=$(mktemp -d "${TMPDIR:-/tmp}/work-plugin-panel.XXXXXX")
cat > "$scratch/Cargo.toml" <<EOF
[package]
name = "work-plugin-panel-linux-test"
version = "0.0.0"
edition = "2024"

[[bin]]
name = "verify"
path = "$PWD/tests/e2e/verify-desktop-plugin-panel-linux.rs"

[dependencies]
gdkx11 = "0.18"
gtk = "0.18"
javascriptcore = { package = "javascriptcore-rs", version = "=1.1.2" }
raw-window-handle = "0.6"
serde = { version = "1", features = ["derive"] }
serde_json = "1"
tempfile = "3"
webkit2gtk = { version = "=2.0.1", features = ["v2_40"] }
wry = { version = "=0.53.5", default-features = false, features = ["os-webview", "x11"] }
x11rb = "0.13"
EOF
xvfb-run -a cargo run --manifest-path "$scratch/Cargo.toml" --bin verify
```

## 向桌面工具登记按钮和后台动作

[面板按钮示例](../../examples/work-plugin-controls/plugin.json)只请求 `desktop.setUiControls`。在仓库根目录运行 `python3 examples/work-plugin-controls/build.py example.controls.tar`，再从资源目录导入。打开本机会话中的「计数器」，调用 `ui.find` 查找「加一」，点击返回的 ID 并手动确认。面板内的「注销按钮」可撤回注册，重新登记后需重新查找。`dispatched` 表示宿主已分派点击，实际结果以面板计数为准。

交互面板可在 `panels/component.json` 的 `actions` 中声明 `"publish":{"capability":"desktop.setUiControls"}` 并单独申请授权。`registerUiButtons` 替换当前面板的按钮列表，最多 32 个，ID 遵循插件 ID 规则，标签最长 120 个 UTF-8 字节。只有当前挂载的面板能收到用户逐次批准的 `uiControl` 事件。列表替换、面板关闭、会话切换、撤权或重新加载后，旧 ID 失效。该授权不会让插件操作宿主控件。旧版宿主不识别该权限。见 [SDK 用例](../../crates/foundation/work-plugin-api/sdk/README.md)。

后台 `work.tools.register` 继续沿用 `background.tools.provide`。使用 `plugins.tools` 发现的 `action` 和 `registration`，向 `plugin/<插件 ID>/<工具名>` 传 `registration` 和 `input`。未返回 `action` 的旧宿主仍可用 `plugins.call_tool`。两种调用都核对前台会话、有效注册和单次批准。

## 版本目录和迁移

[版本市场与故障恢复](desktop-user-guide.zh-CN.md)保留默认稳定渠道。官方预览使用 `<id>-v<version>-preview` 标签，`plugin-index.json` 的 `releaseTag` 必须与标签一致，归档仍为 `<id>-<version>.tar`。本机目录和 HTTPS 来源可使用版本 2 索引，字段为 `schemaVersion` 和 `plugins`。每行必需 `id`、`version`、`size`（字节数）及 `sha256`，可列出 `author`、`tags`、`releaseNotes`、`permissions` 和 `dependencies`。同目录放对应 TAR。使用 SemVer 预发布版本标识预览。索引元数据不能替代归档校验或授权。旧的版本 1 目录继续可读。

偏好迁移只交换非敏感信息，审核时固定设备偏好版本、注册版本和待导入的快照。切换来源或渠道会使原候选失效。批量更新跳过仅检查和固定版本的插件，回滚仅允许历史摘要一致的旧版并保留现有资源核验。

### 离线回滚和同版本转正式版

在「资源目录 → 已安装 → 插件」打开「浏览版本与来源」，切换到已安装插件并选择「启用本机历史缓存」。默认关闭。只保留启用后升级时通过摘要检查的旧 TAR，不保留开发包和插件数据。每个插件最多 3 份，整台设备最多 12 份、128 MiB。空间不足时先清理较早的缓存。卸载或切换来源会清理相关缓存。

点「查看本机缓存」，选择已核验的版本预览回滚并重新审核权限。已固定、停用或处于安全模式的插件不能从缓存回滚。关闭缓存后不再留存或预览，可继续逐个确认删除旧包。

要把预览版切换到同版本正式版，启用预览渠道并从官方仓库加载两个版本。只有两份发布记录的来源、ID、版本、标签和摘要都匹配，且已安装摘要与预览记录一致时，才会出现「核对并转正式版」。检查摘要和权限后再次确认。缺少发布凭据时应使用后续版本，普通安装仍拒绝同版本不同内容。

### 跟踪后台点击

项目后台分别申请 `background.run`、`background.host.receiveUiAction` 和 `background.host.reportUiAction`。用户授权后，调用 `ctx.call('desktop.receiveUiAction',{subscribe:true,track:true})`，每个 `uiAction` 事件会附加 `invocationId`。旧插件不传 `track` 时事件字段不变。每个后台最多同时跟踪 8 个操作，同一动作、槽位和实例在执行期间拒绝重复点击。

用 `ctx.call('desktop.reportUiAction',{invocationId,status:'progress',progress:30})` 报告严格递增的 0–100 整数进度。结束时只传 `invocationId` 和 `status`，状态为 `completed`、`failed` 或收到取消请求后的 `cancelled`。不得携带正文或错误信息。点击管理页调试器的取消按钮会发出 `uiActionCancel`，请求本身不代表已经取消。5 分钟仍无终态时标记 `unknown`，不自动重发。过期、已完成和已撤销的操作不能继续上报。

[插件工作室、清单校验和模板](../../crates/foundation/work-plugin-api/sdk/STUDIO.zh-CN.md)

## 编辑器与离线插件示例

[编辑器建议](editor-services.zh-CN.md)使用 `desktop.offerEditorServices` 独立授权。面板只能响应用户点击，提议绑定当前文档、面板、选区和授权。只有项目本机节点支持此操作。安装示例时只打包 `plugin.json` 和 `panels/`，勿将说明文件打进归档。

- [模型实验室](../../examples/work-plugin-model-lab/plugin.json)可手动录入模型能力和单价，比较成本、预算、路由建议和已有结果评分。试算不会切换模型或发起推理。
- [工作流实验室](../../examples/work-plugin-agent-lab/README.zh-CN.md)在本地安排角色、依赖、审核和交接，显式申请草稿写入，不自动发送。
- [知识实验室](../../examples/work-plugin-knowledge-lab/README.zh-CN.md)在面板内区分项目与会话记忆，支持用户确认写入、向量检索及上下文候选。关闭面板后不会恢复未导出的内容。
- [工具审核](tool-lab.zh-CN.md)提供参数表单、验证、依赖图和离线测试。真实操作仅支持用户审核的本机只读调用。

参阅[后台生命周期和配额](plugin-runtime.zh-CN.md)、[版本安全、发布者和离线分发](plugin-market.zh-CN.md)与[移动端原生视图](mobile-plugins.zh-CN.md)。

## 本机数据与发布策略

- [项目与会话数据](plugin-data.zh-CN.md)通过 `desktop.data.*` 和 `desktop.scopedConfig.*` 逐项授权。原有 `desktop.config.get` 保持原义。不要将凭据、聊天正文或其他隐私数据写入非敏感配置和本机记录。
- [签名和组织策略](plugin-policy.zh-CN.md)由本机管理员配置，按归档、版本和来源限制安装及运行。没有配置策略时保持原有行为。
- [按需检查和项目推荐](plugin-discovery.zh-CN.md)只提供版本信息，不自动下载项目推荐或安装更新。
- [移动端审核](mobile-owner.zh-CN.md)仅能由本机所有者批准，邀请和受限登录无法使用。
