# 离线开发插件

[English](DEVELOPMENT.md) · [SDK](README.md)

在 WorkrPi 仓库根目录运行。准备 Node 22.13+ 和根工作区锁定依赖的 Cargo 离线缓存。命令行只用 Node 内置模块。浏览器测试另用 `tools` 已有的 Playwright 和已安装的 Chromium。无需安装插件或修改桌面配置。

```sh
sdk=crates/foundation/work-plugin-api/sdk
scratch=$(mktemp -d "${TMPDIR%/}/work-sdk.XXXXXX")
node "$sdk/dev.mjs" init "$scratch/panel" --id example.hello
node "$sdk/dev.mjs" report "$scratch/panel"
node "$sdk/dev.mjs" simulate "$scratch/panel" --grant desktop.notify
node "$sdk/dev.mjs" simulate "$scratch/panel" --remote
node "$sdk/dev.mjs" test "$scratch/panel" --browser
node "$sdk/dev.mjs" pack "$scratch/panel" --out "$scratch/panel.tar"
node "$sdk/dev.mjs" check "$scratch/panel.tar"
node "$sdk/dev.mjs" serve "$scratch/panel"
```

`init` 在新目录创建项目检查器面板、通知动作和一份 `work.mjs`。预览时编辑 `panels/index.html`，把测试、截图和输出留在输入目录外。所有命令都可用 `--host 1.2.3` 指定目标版本，默认读取 `apps/work-desktop/Cargo.toml`。模板把该稳定版本设为最低宿主版本。

## 报告与打包

`check` 和 `report` 都接受插件目录或未压缩 tar。成功时向标准输出写 JSON，失败时向标准错误写 JSON 诊断并以非零状态退出。报告包括目标版本、宿主要求、归档 SHA-256、清单版本、界面与嵌套槽位、动作权限、后台权限、依赖和各面板编译后的字节数。`external` 列出安装时还需解析的外部依赖。指定版本用于核对 `engines.work`，槽位和能力按当前源码及本机编译平台检查，无法还原旧版实现或确认本机资源是否已安装。

`pack` 将通过验证的确定性 POSIX ustar 字节写入新文件。输入目录仅保留声明的内容。读取时拒绝隐藏路径、大小写冲突、链接、特殊文件和空目录。检查器在当前仓库运行 `cargo run --offline --locked -q -p work-plugin-api --example dev_inspect -- VERSION`，通过标准输入传入归档。`Archive::parse` 校验文件归属、路径、权限、依赖、槽位和作用域并编译面板。每项 HTML 源文件和编译结果均不得超过 64 KiB。归档上限为 32 MiB、512 项。Node 不执行插件脚本。

给 `check`、`report`、`test` 或 `pack` 添加 `--screenshots DIR` 可启用本地截图检查。单独目录放 1 到 8 张小写文件名的 PNG，例如 `panel-1.png`。本地检查限制每张 8 MiB，每边最多 4096 像素。使用非交错的 8 位 RGB 或 RGBA，去除文本和 EXIF 块。工具检查 PNG 签名、分块校验和、解压上限和行过滤器。截图不进入归档。发布前仍需人工检查隐私内容和发布渠道要求。

## 预览与权限模拟

在本机浏览器打开终端打印的随机链接并妥善保管。服务器只监听 `127.0.0.1`，默认临时端口，可用 `--port` 指定。固定路由、精确匹配 Host、校验请求中出现的 Origin、沙箱 `srcdoc`、受限 CSP 和每个面板独立的消息端口共同隔离预览。按 Ctrl+C 停止。插件数据只向浏览器提供已验证的编译面板及动作元数据。

模拟授权默认全部关闭。勾选 `desktop.notify` 可试用示例。切换面板、本地或远程模式、增减授权时会替换 iframe，关闭旧端口和模拟客户端。轮询发现内容变化后重载并清除模拟授权。校验失败时移除旧预览，修正源文件后恢复。不传真实授权、凭据或项目文件，不启动后台脚本。浏览器只为 `desktop.notify` 提供模拟响应，其他动作拒绝执行。可信测试可用 [devtools.mjs](devtools.mjs) 显式提供模拟处理函数。

`simulate` 可重复传入 `--grant 能力名`，添加 `--remote` 模拟远程。`probes` 数组逐面板、逐动作以空参数检查声明、作用域、检查器限制、`localOnly`、清单限额及模拟授权。通过只表示模拟器准入。真实调用还需要合法参数、有效注册和相应的原生确认。

## 分析独立的 Node 测试

仅在独立 Node 进程中分析自己信任的离线夹具。先准备一个临时目录并将 `PROFILE_DIR` 指向它，再从仓库根目录用 `node --input-type=module` 运行示例。分析器在当前线程连接 V8，不打开调试端口。回调只运行一次，需自行确保结束。不要载入来源不明的插件代码。

```js
import {profileFixture} from './crates/foundation/work-plugin-api/sdk/local-profile.mjs'
import {writeFile} from 'node:fs/promises'
import {join} from 'node:path'

const result = await profileFixture(function calculate() {
  const end = performance.now() + 100
  let sum = 0
  while (performance.now() < end) sum += Math.sqrt(sum + 1)
  return sum
}, {labels: ['calculate']})
const {before, after, samples, truncated, svg} = result
console.log({before, after, samples, truncated})
await writeFile(join(process.env.PROFILE_DIR, 'samples.svg'), svg, {flag:'wx'})
```

宽度表示 CPU 样本数，子调用位于父调用上方。默认用编号代替函数名。`labels` 最多允许 128 个长度不超过 64 的 ASCII 标识符，仅允许公开的名字。V8 的内联优化可能合并函数。图形最多 64 层、2048 个方块，省略部分时 `truncated` 为真。短任务可能没有样本。`memorySnapshot()` 也可单独调用，返回以字节计的 V8 堆分区和 Node 内存统计，不转储堆对象。RSS 包含整个测试进程，其他运行时活动也会影响结果。此处数据仅代表开发测试环境，无法代替桌面或 QuickJS 进程实测。

## 验证

```sh
node --test "$sdk"/*.test.mjs
node --test "$sdk/dev.browser.mjs"
node --test "$sdk/dev.contract.mjs"
```

前两条可离线运行，无需编译 Rust。浏览器夹具使用真实 SDK 端口握手和脚手架。第三条通过 CLI 调用 Rust，覆盖打包成功和拒绝场景。`test SOURCE` 统一运行 SDK 和 Rust 检查，并对传入插件验证默认拒绝。添加 `--browser` 会用 Rust 编译的 HTML 在 Chromium 中运行同一交互场景。测试日志写入标准错误。工具不会加载插件提供的 Node 测试或后台脚本。

## 用 Python 打包并准备签名参数

[work_plugin.py](work_plugin.py) 是可信仓库内可选的 Python 3.10+ 构建助手，只使用标准库和前述 Node 命令行、Rust 检查器，不加载插件中的 Python。沿用前面创建的 `sdk` 和 `scratch`，请为输出选择新文件。

```sh
PYTHONPATH="$sdk" python3 -B - "$scratch" <<'PY'
from pathlib import Path
from sys import argv
from work_plugin import pack, audit
folder = Path(argv[1])
archive = folder / 'review.tar'
package = pack(folder / 'panel', archive, host='0.1.94')
report = audit(archive, host='0.1.94', against=('0.1.95',))
print(package, report['status'], report['errors'], report['manual'])
PY
```

1. `pack` 经原生检查器校验后在源目录外写入新文件。`audit` 返回[离线审核报告](STUDIO.zh-CN.md)，可指定 `previous`、`previous_host`、`screenshots` 和 `against`。输入无效会抛出 `ReviewError`。遇到 `blocked` 必须停止。逐项处理人工复核提示，独立核实身份、摘要、来源、实际目标版本及权限。
2. 审核通过后，用独立确认的摘要调用 `signing_args(archive, host='0.1.94', approved_sha256=reviewed_digest)`。助手针对主宿主重新核验文件，返回现有离线签名工具的参数元组。摘要本身不能证明审批，该步骤也不会重跑先前的多版本检查。请勿自动回填未经复核的摘要。
3. 单独遵循[发布者签名流程](../../../../docs/guides/plugin-policy.zh-CN.md)，仅经标准输入提供受保护的密钥，不把密钥交给 Python 或放进命令行。文件路径可能变化，请再次对照已审核的归档核实签名结果的 ID、版本与 SHA-256。助手不会签名、安装或发布。可在仓库根目录运行 `python3 -I -B tests/e2e/plugin-python-sdk.py` 验证。

## 从 Rust、TypeScript 或 Python 生成插件

`init --language` 生成独立的构建期源码和操作说明。选择 `rust`、`typescript` 或 `python` 之一，使用已有的 Rust 2021 编译器、支持 ES2022 的 TypeScript 编译器和 Node，或 Python 3。不可与 `--template` 同用。目录必须尚不存在。

```sh
sdk=crates/foundation/work-plugin-api/sdk
scratch=$(mktemp -d "${TMPDIR%/}/work-generator.XXXXXX")
node "$sdk/dev.mjs" init "$scratch/project" --id example.progress --language python
(cd "$scratch/project" && mkdir package && python3 -I main.py > package/plugin.json)
node "$sdk/dev.mjs" pack "$scratch/project/package" --out "$scratch/card.tar"
node "$sdk/dev.mjs" sbom "$scratch/card.tar" > "$scratch/card.cdx.json"
```

三种工程依据完成数和总数生成同一种进度卡片。生成的 README 提供各语言的构建命令。宿主只加载打包后的声明式清单，无需执行生成器或安装编译器。开发工具不会自动编译或运行工程。

`sbom SOURCE` 接受目录或归档，可指定 `--host VERSION`。宿主校验通过后输出 CycloneDX 1.5 JSON，列出归档摘要、直接声明的资源、版本、内置或外部来源及已声明的摘要。`workrpi:coverage` 为 `declared-direct-only`，不推断传递依赖、许可证或外部资源的实际安装状态，不读取凭据或执行插件。
