# 连接器实验室

[English](README.md) · [SDK、服务适配表和限制](../../crates/foundation/work-plugin-api/sdk/CONNECTORS.zh-CN.md)

在桌面检查器打开**连接器**。设备级面板展示 11 个开发、11 个办公和 9 个 AI 候选服务的合成计数。面板无文本输入、宿主动作、网络、后台进程、凭据访问、模型调用和存储。桌面只提供语言和主题。每次授权仅对当前面板中选定的服务和样本账户组合生效。

1. 选择 GitHub 和 A，保留默认的**总数**和 30 秒，点击**授权查看样本**。此时子集预览禁用。
2. 点击**准备 · 总数**，再点击**查询回执**，仍会显示待本地确认。点击**确认预览**后可看到 12 个合成拉取请求。确认后也不会对外发送。
3. 切换到 B，此时历史为空。选择**总数与子集**并授权，准备和确认后可看到 13 个拉取请求，其中 4 个待评审。在 A 授权有效期内切回，可查看它自己的历史。
4. 60 秒内准备 3 次即可观察限流。重新授权会清空回执并保留限流。展开**最近本地事件**可查看最近 8 条事件。**撤权**、过期和**断开**均清空回执，**重连**后需重新手动授权。关闭面板会清空全部状态。

## 离线打包与验证

在仓库根目录使用 Python 3、Node 22 和项目已有的 Playwright、Chromium，将归档写入新建临时目录。打包脚本直接嵌入 SDK，向标准输出写出可复现的 USTAR。可在桌面端导入本地 TAR，无需授予权限。

```sh
out=$(mktemp -d "${TMPDIR%/}/connector-lab.XXXXXX")
python3 examples/work-plugin-connector-lab/pack.py > "$out/connector-lab.tar"
node --test crates/foundation/work-plugin-api/sdk/connectors.test.mjs
node tests/e2e/connector-lab.cjs
node tests/e2e/connector-lab.cjs target/debug/rpi-work
```

最后一条命令需要已有的兼容 CLI。它在临时用户目录中检查未声明的网络授权被拒绝，逐字节比对安装后编译文档，并验证卸载和重装。浏览器测试通过桌面桥接脚本挂载归档，在 320 像素宽的断网 Chromium 中检查双语、协议不匹配、零网络请求和零宿主动作。未覆盖原生 WebKit 或任何外部供应商。
