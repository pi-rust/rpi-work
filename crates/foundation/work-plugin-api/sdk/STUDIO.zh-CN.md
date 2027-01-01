# WorkrPi 插件工作室

[English](STUDIO.md) · [离线 SDK 与面板预览](DEVELOPMENT.zh-CN.md)

在可信的 WorkrPi 源码目录运行，需 Node 22.13+ 和锁定的 Cargo 离线依赖。工作室按需启动，不安装或发布插件，不执行包中脚本，也不连接桌面账号。请勿分享随机回环地址，结束时按 Ctrl+C。

```sh
sdk=crates/foundation/work-plugin-api/sdk
scratch=$(mktemp -d "${TMPDIR%/}/plugin-studio.XXXXXX")
node "$sdk/dev.mjs" init "$scratch/demo" --id example.studio --template panel
node "$sdk/dev.mjs" slots inspector
node "$sdk/dev.mjs" studio "$scratch/demo" --against 1.0.0
```

`init` 仅创建新目录。`panel` 沿用原有默认面板，含 SDK 和通知操作。`card` 展示项目任务进度，`prompt` 提供审查命令，`settings` 提供只读帮助。`slots [FILTER]` 从当前源码的 `ui_slots!` 注册表检索桌面槽位及别名。具体位置和作用域由 Rust 检查器校验。

## 查看有效的源目录或 tar 归档

- **归档**展示 SHA-256、编译大小、依赖版本要求、摘要锁定情况、外部资源与宿主校验结果。槽位视图可搜索当前插件使用的位置，查看嵌套目标。嵌套键值不对外展示。
- **清单与组件**初始展示示例。要编辑自己的清单，请主动选择本地 `plugin.json`。预览支持标题、提示词、设置、进度、徽章和指标，其他组件显示类型。使用目录时，点击**校验草稿**将最多 64 KiB 的 JSON 发送到同源回环服务。服务仅在内存副本中替换清单，再由 `dev_inspect` 按主宿主版本校验。配套资源仍须匹配。在切换视图或修改源文件前下载已通过校验的 `plugin.json`。tar 预览只读。草稿不会覆盖文件，也不会改变测试使用的原始包。
- **权限与事件**默认无授权。选择面板、本机或远程环境及操作，用空参数探测准入。后台权限仅供查看。触发模拟主题事件后，可查看 SDK 调试器的限量记录和模拟调用耗时汇总。记录不含参数、返回值或错误正文。授权或上下文变化时关闭旧客户端。源文件变化或同内容替换时清空旧视图及授权。需要在沙箱面板内交互运行 JavaScript 时，可对可信输入单独使用 `serve`。
- **发布检查**基于源快照执行准入测试，汇总宿主矩阵结果及复核建议。

## 独立检查

```sh
node "$sdk/dev.mjs" plugin-test "$scratch/demo"
node "$sdk/dev.mjs" compat "$scratch/demo" --against 1.0.0
node "$sdk/dev.mjs" release-check "$scratch/demo" --against 1.0.0
```

主宿主 `--host` 默认取桌面版版本号。`studio`、`compat` 和 `release-check` 可重复传入 `--against`，含主宿主最多八个不同的稳定版本。每一行都用当前平台和当前源码的解析器检查同一份归档，可验证版本要求及归档准入，无法模拟历史二进制或确认外部依赖已安装。

`plugin-test` 检查默认拒绝、本机授权、远程授权和排队期间撤权。计数为零表示没有可测的面板与操作组合。`release-check` 增加归档、依赖和宿主矩阵检查，可像 `check` 一样用 `--screenshots DIR` 检查截图。这些命令输出 JSON，校验或测试失败时返回非零退出码。建议仅供参考，真实授权、截图和已安装资源仍需单独复核。原有 `test SOURCE [--browser]` 已包含新的 SDK 契约测试。所有命令均不提交发布。

## 补全和生成文件

打开 **SDK 与生成文件**，在调用草稿中输入 `work.call("not` 或 `desktop.notify`，点击 `notify`，把选中的 `args` 换成 `{text:"Hello"}`。补全只插入当前源快照已声明的面板操作，草稿不会执行。下方可搜索整个 SDK 的签名。点击文件名即可下载类型、参考文档或首版发布说明。

也可沿用上面的示例，在包目录之外生成文件。

```sh
node "$sdk/dev.mjs" api desktop.data
node "$sdk/dev.mjs" complete "$scratch/demo" --filter notify
cp "$sdk/work.d.mts" "$sdk/scoped-data.d.mts" "$scratch/"
node "$sdk/dev.mjs" types "$scratch/demo" > "$scratch/plugin.d.mts"
node "$sdk/dev.mjs" docs "$scratch/demo" > "$scratch/API.md"
node "$sdk/dev.mjs" release-notes "$scratch/demo" > "$scratch/RELEASE.md"
```

`api` 直接读取可信源码中的 `ProjectOperations` 和 `ScopedDataApi`，无需检查器。`complete` 返回 JSON，按操作 ID 或能力名查找调用片段、限制和签名。筛选最长 96 个字符，仅允许 ASCII 字母、数字、点、下划线和连字符。`types` 为声明的操作生成 `ProjectClient<Actions>` 及输入输出类型，未知签名会阻止生成。将两个 SDK 声明文件和 `plugin.d.mts` 放在同一目录，TypeScript 编辑器可通过 `import type {Work, Input, Output} from './plugin.mjs'` 获取类型。以下代码仅演示如何标注已有客户端。类型不授予权限。

```ts
import type {Work, Input, Output} from './plugin.mjs'
function notify(work: Work, input: Input<'notify'>): Promise<Output<'notify'>> {
  return work.call('notify', input)
}
```

## 组件、故障与迁移检查

在目录模式的 **清单与组件** 中打开 schema 2 草稿。把进度、徽章、指标、提示、空状态或列表拖到卡片或末尾区域，也可点击添加。新增卡片沿用 `card` 模板的项目作用域与 `workspace.tasks.items`，自动避开已有 ID。拖动卡片或用上下移按钮调整清单顺序，保留已有 `order`，宿主会根据自己的排序规则展示。可移除条目，在 JSON 中修改字段，再校验下载。最多 32 项，编辑后须重新校验。外部拖入的文件、网址和文本不会作为组件导入。

以下命令用首次打包的 tar 作基线。修改示例目录后，可重复运行最后两条命令查看变化。

```sh
node "$sdk/dev.mjs" pack "$scratch/demo" --out "$scratch/previous.tar"
node "$sdk/dev.mjs" scan "$scratch/demo"
node "$sdk/dev.mjs" simulate "$scratch/demo" --grant desktop.notify --fault revoke
node "$sdk/dev.mjs" migrate "$scratch/demo" --previous "$scratch/previous.tar"
node "$sdk/dev.mjs" release-notes "$scratch/demo" --previous "$scratch/previous.tar"
```

- **发布检查** 中的离线扫描与 `scan` 使用相同规则。发现动态代码、私钥标记、缺少面板或类型时，`scan` 返回非零。HTML 写入、网络、持久存储、敏感能力、受限探测、未锁定的外部依赖与后台权限需另行复核。规则检查声明与编译后面板中的文本，只报告规则、级别和目标，不执行脚本，不访问网络。注释也可能命中，混淆代码可能漏报。后台源码与资源内容未扫描。
- 在 **权限与事件** 中选择故障，或指定 `--fault failure|timeout|revoke|navigate`。每次故障探测都新建模拟客户端。仅通过授权、位置、作用域与空参数限制后才注入处理失败、SDK 超时、调用中撤权或导航。`injected` 区分是否触发，`outcome` 取 SDK 诊断结果。探测仅测试准入，不会执行实际操作。省略 `--fault` 沿用原输出。
- `migrate` 和 `release-notes` 接受同一插件、同一平台上分别通过检查器的两个版本。旧包可通过 `--previous-host` 指定另一稳定版宿主，默认为 `--host`。比较 schema、宿主要求、面板和槽位、操作及限制、后台权限、依赖版本与摘要。降级、同版本更换归档、缺失签名、存在自定义限制、移除或变更已有条目、新增权限或依赖都使 `migrate` 返回非零。发布说明仍可生成供人工审阅。嵌套键值、配置、状态迁移和脚本行为需另行检查。命令不修改插件、执行迁移或发布。

## 离线验证

执行 `node --test "$sdk"/*.test.mjs`。已安装仓库的 Playwright 和 Chromium 时，可运行 `node --test "$sdk/dev/studio.browser.mjs"`。Rust 工作区具备离线依赖时可运行 `node --test "$sdk/dev/studio.contract.mjs"`。工作室使用固定路由、随机地址前缀、精确 Host 校验，并将同源 JSON POST 绑定到当前快照版本。不提供原始清单、面板 HTML、后台脚本或任意文件路径访问。

## 离线审核市场投稿

```sh
node "$sdk/dev.mjs" listing "$scratch/demo" > "$scratch/LISTING.md"
node "$sdk/dev.mjs" audit "$scratch/demo" --previous "$scratch/previous.tar" --against 1.0.0 > "$scratch/audit.json"
```

`listing` 生成 Markdown 草稿，列出包标识、摘要、宿主要求、界面位置、面板及后台权限、依赖和本机试用步骤。未设 `LC_ALL` 时，可通过 `LANG=zh_CN.UTF-8` 或 `LANG=en_US.UTF-8` 选择语言。请自行核对实际用途、数据处理及操作方法。生成器不复制插件文案、脚本或嵌套槽位的键值。

`audit` 针对同一份归档快照运行 Rust 检查器、宿主版本矩阵、空参数权限模拟、面板扫描及可选的截图校验。传入 `--screenshots DIR` 检查图片结构。更新时可用 `--previous SOURCE` 指定基线，并用 `--previous-host VERSION` 指定旧包的目标宿主。不提供基线时 `baseline` 为 `null`，不会判断版本变更。JSON 包含归档摘要、问题标识、探测计数和变更声明键，排除截图名、面板源码、字段旧值和依赖路径。

- `blocked` 表示宿主版本拒绝、准入测试失败、扫描错误、降级或相同版本更换摘要。
- `review` 提示人工复核外部依赖、后台脚本、自定义限制、扫描提示、迁移或截图。有界面的投稿即使图片结构有效，仍需人工核对截图隐私。
- `checked` 表示本次自动检查没有待处理项。请核对测试计数及未覆盖范围。扫描与权限模拟不会执行投稿代码，无法确认实际运行行为、签名、真实授权或旧版程序的表现。

仅 `checked` 返回零。输入无效或检查器失败时以非零状态退出，简短错误写入标准错误。此命令按需调用，原 `release-check` 保持不变。不会代为批准、签名、安装或发布。

## 独立工作区的原生授权

通过 `desktop.workspace.launch` 声明独立工作区。`api` 也读取 `NativeWorkspaceGrants`，其中 `never` 表示该权限只能由宿主原生控件使用。`complete` 对独立工作区的全部声明标注 `nativeOnly`，包括存储和草稿授权。`types` 仅生成 `WorkspaceGrants` 映射。工作区不挂载面板 RPC，模拟器在本机授权、远端和撤权状态下都应拒绝面板调用。普通面板的存储和草稿声明仍按各自的授权处理。

`audit` 对独立工作区保留 `nativeWorkspace` 人工审核项。请核对运行包摘要、平台、原生确认、授权失效和进程回收。未知权限仍会阻止自动审核。此检查不启动运行包。
