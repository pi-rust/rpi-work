# 审核两项模型任务并交给第三位 Agent 复核

[English](agent-team.md) · [清单](../../examples/work-plugin-agent-team/plugin.json) · [面板](../../examples/work-plugin-agent-team/panels/team.html) · [SDK](../../crates/foundation/work-plugin-api/sdk/README.md)

Agent Team 是一个独立的本机项目面板。每个角色只执行一项文本请求。它不会使用工具、读取会话和项目文件、保存答案或自动把输出发给另一个模型。请仅使用可以提供给所选供应商的内容。确认请求可能产生实际费用。

## 准备与操作

按 [SDK 打包指南](../../crates/foundation/work-plugin-api/sdk/DEVELOPMENT.zh-CN.md) 将 `examples/work-plugin-agent-team` 打包，目标宿主为 `>=0.1.94, <0.2.0` 且须支持下述四项能力。检查归档与来源后再安装。面板在项目菜单及检查器中打开。原有 Agent Graph 仍可离线工作。

1. 点「读取已配置模型」。`desktop.models.capabilities` 只取本机配置中允许访问的供应商和模型标识、文本输入与推理标记、上下文和输出上限。未声明的值显示为 `?`。已知不支持文本或令牌不足的模型会被排除。勾选「要求支持推理」只保留明确支持的项。配置不代表供应商一定在线或接受生成。
2. 分别为撰写和评估选择模型、填写完整提示词和每次请求的费用上限。每项最多输入 6912 个 UTF-8 字节，预计输出上限 1024 个令牌，总预算 8192 个令牌。费用按本机配置的单价估算，缺失单价时拒绝请求。按供应商实际账单结算。三项均执行时分别计费。
3. 点「申请执行两项任务」。`desktop.models.stream` 逐项要求宿主确认。两项通过后可在节点并行执行。拒绝其中一项不影响另一项。`desktop.models.read` 只读取当前面板的流，按字节游标更新正文，显示供应商返回的用量及估算费用。未提供用量时会明确显示。
4. 勾选已完成的结果，点「将勾选的结果复制到复核草稿」。检查并编辑草稿，选择复核模型，单独申请复核。只发送最后审核的文字，不会自动附带另外的结果。草稿已有内容时先手动清空。
5. 生成期间可以通过 `desktop.models.cancel` 申请取消。超时、断开或返回内容不完整时请先核实实际状态，面板不会自动重发。结束后「清空面板」才可开启下一轮。关闭面板后无法恢复结果。

## 离线验证

运行 `node tests/e2e/agent-team.cjs`，通过断网 Chromium 和生产桥检查交接、取消和迟到结果。运行 `python3 tests/e2e/agent-team.py CLI DESKTOP_TEST_BINARY`，传入本机 CLI 及启用 `ui-tests` 的桌面测试程序绝对路径。夹具使用独立配置及回环服务，等待两个请求同时到达才发送结果。授权决策由测试给出。验证不需要真实账号或付费服务。
