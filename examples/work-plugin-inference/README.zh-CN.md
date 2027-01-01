# 单次推理 · 逐次核对文本请求

[English](README.md) · [SDK 与限制](../../crates/foundation/work-plugin-api/sdk/INFERENCE.zh-CN.md)

这是本机**项目**检查器，可从项目行菜单或检查器标签打开。使用协议 1 和临时 WorkrPi 0.1.94 引擎，独立 TAR 内含完整客户端。模型选择器和费用槽位属于设备作用域，本例在项目面板内选模型。单独做本地规划可参考 [Model Lab](../work-plugin-model-lab/README.zh-CN.md)。

## 断网演练

在仓库根目录使用 Node 22、Python 3 和已有的 Playwright Chromium。浏览器测试禁用网络，在桌面真实沙箱桥后接模拟宿主。可选传入 CLI 路径，在临时用户目录内补验安装、授权和移除。

```sh
node --test crates/foundation/work-plugin-api/sdk/inference.test.mjs
node tests/e2e/inference.cjs
# 可选，使用临时引擎
node tests/e2e/inference.cjs /path/to/rpi-work
python3 examples/work-plugin-inference/pack.py > "${TMPDIR%/}/inference.tar"
```

测试只用合成数据，不访问供应商。实际安装的面板经批准后**可能产生真实费用**，断网演练仅运行测试。打包不发送任何内容。安装需要精确授权 `desktop.models.capabilities`、`desktop.models.stream`、`desktop.models.read` 和 `desktop.models.cancel` 四项本机面板能力。无后台入口、工具、凭据、文件、会话或独立网络权限。

## 测试演示流程

1. 填总预算 1024 token、输出 64 token、上限 1200 微美元。仅手填非敏感示例。点击读取本机模型能力，只显示明确支持文本且已知上限足够的模型。勾选推理能力可以继续筛选。目录截断时有提示。
2. 比较两组虚构单价，单位为每百万 token 的美元数。输入和输出单价为 `2 / 2` 时估算 2048 微美元，超过上限。`1 / 2` 时为 1088 微美元。面板按两项 token 预算内最贵组合试算。单价可成对填写或同时留空，只留在面板内。节点要求已配置价格并独立检查费用上限，供应商实际收费可能不同。
3. 选择一个模型，完整核对正文和预算，30 秒内申请宿主单次批准。另行核对宿主最终确认框，注意钩子可能修改正文。插件不上传项目数据，不在打开时发起推理，不切换模型或重试。每次均需重新读取目录、选择模型和批准。
4. 演练拒绝、取消、核对过期、按纯文本展示不可信输出和卸载后迟到回包。150 秒本地时限包含等待批准的时间。取消或超时后，请拒绝尚未处理的原生提示。停止或失败仍可能产生费用，再次操作前请核对供应商用量。缺少用量或价格时显示未知。清空面板可丢弃输入和结果，文档隐藏或卸载也会清空。
