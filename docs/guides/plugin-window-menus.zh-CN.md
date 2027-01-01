# 插件窗口与系统菜单

[English](plugin-window-menus.md)

工作台只为当前可见的插件面板显示菜单项。没有相关贡献时，窗口菜单和 Dock 中的插件入口会消失。原有顶栏按钮和托盘中的「插件操作与状态…」仍然可用。

- 在 macOS 上，打开菜单栏的「窗口」，或右键点 Dock 中的 WorkrPi 图标并选择「窗口」。后台模式隐藏 Dock 图标时，请从状态栏恢复工作台。
- 在 Windows 上，右键点通知区域图标，选择「窗口」。
- 在 Linux 上，打开支持 StatusNotifierItem 子菜单的系统托盘并选择「窗口」。桌面环境未提供托盘时，请用工作台顶栏。

| 分组 | 入口与对应挂载点 |
| --- | --- |
| 插件视图 | 「插件窗口」`workspace.window`、「插件对话框」`workspace.modal`、「插件抽屉」`workspace.drawer` |
| 工作区活动 | 「通知中心」含 `workspace.notification.items` 和 `notification.actions`。「最近使用与恢复」含 `workspace.recent.items` 和 `workspace.recovery.actions`。「退出前检查」使用 `workspace.shutdown.review`。 |
| 托盘操作 | `tray.menu` 和 `tray.status.items` 共用托盘入口。macOS 还在「工作区活动」中显示该入口。 |

选中菜单项只打开宿主面板。请在面板里再选择具体操作。打开「退出前检查」不会退出应用。

## 独立窗口

再次选择「插件窗口」会激活已有窗口。顶部工具栏显示 `workspace.window` 已声明的可点击操作，操作较多时可横向滚动。静态内容留在正文中。点「回到工作台」返回所属窗口，点关闭按钮或按 Esc 关闭独立窗口。Tab 和 Shift+Tab 可移动焦点。

工具栏通过原工作台执行动作，沿用原挂载点、授权、连接与作用域。工作台被对话框遮挡或正在进行输入法组字时，先完成当前交互。切换绑定或更新插件注册后，请重新打开窗口。独立窗口不会挂载面板 WebView，也不支持表单提交。

## 实现与验证

GPUI 0.2.2 的 `App::set_menus` 和 `App::set_dock_menu` 共用宿主动作。`platform/mac/platform.rs` 已注册 `applicationDockMenu:`，由 `handle_dock_menu` 返回菜单。WorkrPi 保留原代理及退出保护。系统菜单只使用宿主本地化标签。协议、插件权限与上下文字段保持不变，详见[挂载点指南](work-plugin-outlets.zh-CN.md)。

`workspace_native_tests` 覆盖 GPUI 菜单分发、语言切换、旧目标失效与独立窗口点击。GPUI 测试平台不会绘制操作系统菜单。真机验证时应分别检查菜单栏、Dock 和托盘，确认移除插件后相关项消失，并检查遮挡、窗口切换和恢复。
