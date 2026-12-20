# 后台服务与事件示例

`example.counter` 按需启动，提供 `increment` 服务。`example.monitor` 随桌面启动，订阅 `changed` 事件并通过本机项目面板发起调用。双方只允许与对方通信。完整接口见[后台插件 SDK](../../crates/foundation/work-plugin-api/sdk/background.md)。

在仓库根目录执行以下命令生成两个独立归档。

```sh
out=$(mktemp -d "${TMPDIR%/}/worker-example.XXXXXX")
python3 examples/work-plugin-workers/build.py "$out"
```

1. 在支持后台插件的桌面端依次导入 `counter.tar` 和 `monitor.tar`，核对各自的后台权限和通信对象。监视器另需两项面板授权。
2. 在本机项目右侧打开「后台计数器」，点击「加一」。第一次应显示 `1`。点击「最近事件」应看到相同的值和调用者 `example.monitor`。
3. 关闭面板再打开，点击「最近事件」可查看后台保存的值。服务空闲回收后，服务中的计数从零开始。
4. 点击「保存快照」，记下返回的事件 ID。点击「读取快照」，退出桌面再打开，重新读取仍返回同一 ID 和计数。点击「确认已读」后再次读取会返回下一条快照，信箱为空时返回 `null`。
5. 计数器需要 `background.events.enqueue`，监视器需要 `background.events.receive`。撤销任一方的通信权限后，快照操作应失败。重新授权后旧信箱不会交给新实例。

`cargo test --locked -p work-host --features background --test plugin_workers` 使用临时配置和两个独立进程验证后台运行及权限边界。
