# 移动端安装审计与任务接续

[English](mobile-tasks.md)

打开**插件设置**，选择审计状态项。手机仅在打开面板且任务运行时订阅进度。点**开始审计**并确认后，节点会逐项核对本次安装已授权的移动操作，检查包摘要、操作绑定、移动端适用范围和实际授权。进度显示已通过的检查数。点**取消审计**并确认可停止本次任务。若任务已结束，则返回实际终态。

关闭面板只停止观察。操作结果不确定时，请用原登录重新打开面板核实。手机不会在重连后自动重发写请求。切换会话、隐藏条目或连接变化会使旧面板失效。退出登录、授权到期或撤权后无法继续访问。节点在登录授权失效时停止审计，并在每一步重新检查安装登记。目录变化会使旧引用失效，包括用同一份包重装。回执按登录隔离，仅保存在内存，开始十分钟后过期，新一轮任务会替换旧回执。进程内最多保留 64 份。

## 分别授权

默认关闭全部权限。把以下[移动组件](mobile-plugins.zh-CN.md)声明保存为 `mobile.json`。关闭节点后按本机所有者安装流程操作。

```json
{
  "schemaVersion": 1,
  "items": [
    {"id":"audit.status","title":"检查安装","slot":"mobile.settings.sections","operation":"audit"},
    {"id":"audit.start","title":"启动安装审计","slot":"mobile.settings.sections","operation":"audit"},
    {"id":"audit.cancel","title":"停止安装审计","slot":"mobile.settings.sections","operation":"audit"}
  ]
}
```

```sh
rpi-work mobile-install demo.audit 1.0.0 mobile.json --allow audit.status --allow audit.start --allow audit.cancel
```

省略 `--allow audit.cancel` 可禁止取消，省略 `--allow audit.start` 可禁止启动。所有操作都要求 `audit.status`。每项权限须分别明确授权，仅无限制的节点所有者登录可使用。同名普通 `show` 声明不授予审计权限。审计不执行脚本、不调用模型、不读取消息正文或项目文件，也不调用通用作业接口。原有本机专属任务仍限本机使用。

## 协议与兼容性

旧版 v1 客户端看到只读 `show` 条目，其原生详情块包含条目 ID 和目录代次。旧节点拒绝新增的 `audit` 声明。路由缺失或回包不合法时禁用任务操作，不回退到通用组件执行接口。

三个请求均使用 `POST /api/v1/components/mobile/tasks/` 加操作名。`item` 为目录中完整的 `audit.status` 投影。`start` 直接发送该条目。`status` 首次发送 `{"item":…, "taskId":"", "after":0}` 读取当前状态，随后携带返回的任务 ID 和已完成数，最多等待 12 秒。确认后调用 `cancel`，仅发送 `item` 和当前 `taskId`。响应仅含 `plugin`、`generation`、`taskId`、`state`、`completed` 和 `total`。状态为 `idle`、`running`、`completed`、`cancelled` 或 `failed`。节点每个审计每秒最多核对一项，不返回操作载荷。

## 从手机接续桌面任务

在本机按[移动组件安装流程](mobile-plugins.zh-CN.md)复核[看板示例](../../examples/mobile-actions/board.json)，停止持有数据目录的节点后，仅允许看板操作。

```sh
rpi-work mobile-install demo.board 1.0.0 examples/mobile-actions/board.json --allow tasks.board
```

重启节点，用所有者登录连接。在会话侧栏点「工作区插件」，选择已授权的看板，再点「查看项目任务」。按审批与提问、执行中、待接续或查看结果筛选。点会话行进入原会话处理。插件没有审批权限，也不会获得会话内容。

看板采用工作区项目筛选，其次使用已打开会话的项目，最后采用欢迎页的项目。只显示该项目未归档的会话，每页 6 项。状态沿用工作区目录刷新，任务继续在原节点运行。审批时确认原始问题与请求，由原会话的实时连接和权限决定是否可回复。任务提醒仍由已有提醒设置控制。

目录 v1 将看板投影为 `show`，旧手机只显示只读详情。新版手机仅在跟踪授权变化的目录上提供入口。查看任务和打开会话前分别通过 `POST /api/v1/components/mobile/invoke` 发送原条目并指定 `operation=board`。节点在登记锁内校验原始声明、授权、安装摘要及代次。普通 `show` 无法取得看板授权。请求不带项目、会话、输入或输出。隐藏、重装、重连、撤权和切换会话使旧入口失效。确认期间选中行的事件序号、更新时间或分组变化时需重新打开。

看板支持同一节点上的会话任务。桌面面板私有的模型流、离线 Agent Graph 和本机持久作业仍限原有环境，手机无法接管。
