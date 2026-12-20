# 无面板项目后台示例

这个插件在用户绑定的本机项目中每十秒检查一次 `README.md`。它只保存摘要和最后变更时间。只读范围限定到该文件，未申请网络、模型、工具或文件写入权限。请先选择包含 `README.md` 的项目。

```sh
out=$(mktemp -d "${TMPDIR%/}/worker-watch.XXXXXX")
python3 examples/work-plugin-project-watch/build.py "$out/watch.tar"
```

导入归档并核对四项授权。进入「已安装插件」，点击「启动项目后台」并确认，随后可以关闭设置。选择「停止项目后台」或切换会话即可结束监听。项目状态按归档、项目和根目录隔离，原文不会写入插件状态。

[项目脚本接口与权限](../../crates/foundation/work-plugin-api/sdk/background.md)给出了异步调用示例。`tests/e2e/plugin-project-worker.py` 会在独立临时目录安装示例及测试版本，运行 GPUI 审批、项目访问、模型和会话回归。参数依次为 `work-cli`、桌面程序、启用 `ui-tests` 的桌面测试程序、原生 `rpi`。新版原生工具协议可用时设置 `SESSION_TOOLS_EXPECTED=1`，公开版 1.4.0 使用 `0`。
