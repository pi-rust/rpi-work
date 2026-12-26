# 会话阅读器

这个示例在用户选定并确认的本机项目会话中读取 `README.md`，显示回合边界，并支持查询上次调用的回执。它不发送模型消息，不申请写入权限。读取范围仍由会话的 `read` 工具决定。示例只传入固定的相对路径。

在仓库根目录执行以下命令。构建脚本使用 Python 标准库，把仓库中的 SDK 和示例入口拼成一个本地模块，输出文件必须尚不存在。

```sh
scratch=$(mktemp -d "${TMPDIR%/}/session-reader.XXXXXX")
python3 examples/work-plugin-session-reader/build.py "$scratch/session-reader-1.0.0.tar"
```

1. 使用包含 `desktop.capabilities.get`、`desktop.tools.status`、`desktop.events.turns` 和 `desktop.sessions.release` 的桌面构建。在「设置 → 资源与扩展 → 资源中心 → 已安装 → 插件」导入归档，核对八个动作后授权。
2. 选择本机项目中的会话，打开右侧「会话阅读器」，点「关联当前会话」。确认后点「读取」，核对 `read` 的文件名并允许一次。会话需启用 `read`，原生运行时需支持 `sessionToolsVersion:1`。
3. 如果显示「正在读取」或没有收到结果，点「查询回执」。查询只发送 `receipt`，不会重新读取文件。点击「读取」则会生成新的请求 ID。
4. 「解除关联」释放该句柄及相关订阅，不会停止原会话。若有工具仍在执行，请先等待结束。面板关闭后不会保存文件内容和回执。

在仓库根目录运行 `node --test crates/foundation/work-plugin-api/sdk/*.test.mjs` 可验证客户端。运行 `cargo test --locked -p work-plugin-api --test session_reader` 可验证归档大小、权限和版本约束。
