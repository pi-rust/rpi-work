# 任务中心

[English](README.md) · [桌面持久任务协议](../../crates/foundation/work-plugin-api/sdk/background.md)

`example.job-center` 使用同一归档内按需启动的 worker，在本机计算 1 到 N 的和。适用于支持交互面板和后台脚本的 WorkrPi 桌面端 `>=0.1.94, <0.2.0`。在本机项目中，从检查器的「任务中心」或顶栏铃铛下的「核对任务回执」打开同一面板。通知中心提供快捷入口，插件不发送系统通知。

## 打包与授权

在仓库根目录执行以下命令。打包只需 Python 3 标准库和仓库自带的面板 SDK，标准输出是可复现的 USTAR 归档，安装后可独立运行。

```sh
out=$(mktemp -d "${TMPDIR%/}/job-center.XXXXXX")
python3 examples/work-plugin-job-center/pack.py > "$out/job-center.tar"
```

在桌面端导入归档、启用插件并逐项审核授权。在隔离测试配置中也可使用 CLI 安装并授予相同权限。

```sh
rpi-work install "$out/job-center.tar" --grant-background background.run \
  --grant-panel desktop.jobs.list --grant-panel desktop.jobs.get \
  --grant-panel desktop.jobs.create --grant-panel desktop.jobs.resume \
  --grant-panel desktop.jobs.pause --grant-panel desktop.jobs.cancel
```

`list` 和 `get` 读取本插件的回执和详情。每个变更操作分别申请本机授权，执行前由宿主逐次确认。`background.run` 允许宿主分步调度计算。清单用 `limits.commands: []` 禁止所有命令套件。worker 无需文件、账号、外部程序、网络、模型或其他插件。打开面板不会调用宿主。面板不重试、归档或删除任务。

## 运行与核对

1. 打开「任务中心」，点击「刷新回执」。勾选「待处理」可筛选停止后可恢复的任务。同一项目和归档范围同时只能运行一个任务。面板手动更新，点击「中文」或「English」切换语言。
2. 输入 1 到 120 的整数，默认 100，点击「创建任务」并核对宿主提示。每次创建使用新的请求 ID。受理仅表示已登记。选择回执，点击「刷新详情」查看进度。100 项求和完成后应得到 5050。
3. 测试恢复时可输入 120，运行中点击「暂停」或「取消任务」。提交后再次刷新详情，任务可能在请求生效前已经完成。这两项操作仅按任务 ID 定位。面板在宿主弹窗前复查尝试次数，确认期间请避免在其他窗口操作同一任务。
4. 关闭面板后已受理的任务仍会继续。重新打开面板或重启宿主后，先刷新并选择原回执，核对任务 ID、尝试次数、输入及最近保存的和。已暂停、已中断、已取消、失败或超时且未归档的任务可点击「恢复」。确认后沿用原任务 ID，增加尝试次数。除末项外，每项保存一个前缀和检查点，末项返回结果。重复计算未保存的步骤不会产生外部副作用。

宿主按项目、项目根路径及归档摘要在本机隔离保存任务数据。最多保留 128 条详情，创建时可能回收较早的已完成或已归档记录。查不到记录不能证明请求失败。拒绝、过期、异常回包或超时都可能让写入结果无法确认。请记下创建请求 ID，刷新回执并选择匹配项核对。手动确认已核对只会解锁操作，不能证明请求结果。请勿重发结果不明的操作。面板只在本次打开期间保留待核对标识。读取失败时检查授权和项目绑定。插件没有远程回退、后台轮询或自动恢复。

## 离线验收

使用仓库已有的 Playwright 和 Chromium 运行 `node tests/e2e/job-center.cjs`。测试使用真实 JavaScript 桥接脚本、模拟宿主回包和独立的 Node VM 上下文，检查打包、双语、权限声明、过期回包、超时及检查点恢复。原生确认、实际授权拦截、QuickJS 执行及跨进程持久化仍需在桌面宿主中单独验收。
