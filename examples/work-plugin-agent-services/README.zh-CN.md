# Agent 协作台

[English](README.md) · [SDK 指南](../../crates/foundation/work-plugin-api/sdk/AGENT-SERVICES.zh-CN.md)

在仓库根目录使用 Python 标准库打包。请使用新目录，脚本拒绝覆盖已有归档。

```sh
out=$(mktemp -d "${TMPDIR%/}/agents.XXXXXX")
python3 examples/work-plugin-agent-services/pack.py "$out"
```

在支持后台插件的桌面端先导入两个提供方，再导入消费方，逐包核对授权。三者均为按需激活，都需要 `background.run`。使用 CLI 安装时，每项后台权限分别指定 `--grant-background`，只有协作台另需 `--grant-panel desktop.runtime.message`。

| 归档与插件 ID | 其他后台授权 |
| --- | --- |
| `clean.tar` · `example.agent-clean` | `background.services.provide`、`background.services.bind`、`background.connect.example.agent-desk` |
| `count.tar` · `example.agent-count` | `background.services.provide`、`background.services.bind`、`background.connect.example.agent-desk` |
| `desk.tar` · `example.agent-desk` | `background.services.call`、`background.services.resolve`、`background.connect.example.agent-clean`、`background.connect.example.agent-count` |

从本机项目右侧检查器打开 **Agents · 协作**。打开时不调用后台。点击「发现服务」绑定三个必选能力，有效期最长 45 秒。按插件或能力筛选，选中后点击「执行所选」。也可以输入 `  two   words  `，点击「执行团队」，核对 `two words`，再逐步确认词数和字符数，结果应分别为 `2` 和 `9`。词以空白分隔，字符数按 Unicode 码点计算，包含空格。

只向选定的服务传入手填样本（最多 1024 个 UTF-16 单元）或整理结果。面板保留结果至下一次发现或关闭。各面板使用独立随机票据，设备后台最多保留八个待处理票据。取消会停止后续步骤并忽略迟到回包。关闭面板清空界面，遗留任务到期释放，不再执行。提供方重载或撤权后，下一步可能失效。请核实结果后手动重新发现。不落盘，不使用模型、项目读取、网络、对外发信或外部命令。

## 离线验证

```sh
node --test crates/foundation/work-plugin-api/sdk/agent-services.test.mjs
node tests/e2e/agent-services.cjs
cargo test --locked -p work-host --features background --test plugin_workers
```

浏览器测试需要已安装的 Playwright 与 Chromium，运行真实打包模块和桌面桥，模拟设备传输。最后一条命令使用独立 QuickJS 进程，覆盖单向授权拒绝、重载、取消和撤权。
