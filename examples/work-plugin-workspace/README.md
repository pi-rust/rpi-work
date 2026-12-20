# 项目笔记与工作区动态

这个插件有三个独立的工作区入口。中央页签保存项目笔记，底部面板订阅 Git 状态，编辑器页签显示使用指南。消息和工具卡片使用宿主原生文本渲染，不把会话内容发给插件脚本。

```sh
out=$(mktemp -d "${TMPDIR%/}/workspace-example.XXXXXX")
python3 examples/work-plugin-workspace/build.py "$out/workspace.tar"
```

在本机项目中导入生成的 TAR，核对五项授权。打开中央的「项目笔记」并保存内容。用「对话」返回聊天，再切换回来检查笔记。用 macOS 的 Cmd+Shift+J 或其他平台的 Ctrl+Shift+J 打开工作区动态。快捷键冲突时可通过「搜索与操作」找到「查看工作区动态」。点击页脚「打开指南」进入编辑器页签，通过「文件」返回文件树。关闭页签前请先保存草稿。

项目需要是 Git 仓库根目录才能显示 Git 状态。每个页签使用自己的挂载和订阅，切换项目会释放关联的监听。插件不请求写入项目文件或执行命令的权限。

macOS 可在 AppKit 会话运行 `python3 tests/e2e/plugin-workspace.py target/debug/work-cli`。测试通过 CLI 将真实 TAR 安装到临时注册表，使用生产版 WebKit 桥同时挂载中央和底部文档，在两个独立端口上核对配置、笔记和 Git 订阅请求，并确认销毁其中一个面板不会移除另一个面板。此用例使用固定的宿主响应，实际持久化和 Git 监听另有桌面集成测试。
