//! Only the visual grouping is local. Every result comes from UiSlot::ALL.
use super::{Shell, UiSlot};

// First prefix doubles as a stable control ID. New prefixes stay visible in All.
pub(super) struct Region(
    pub &'static [&'static str],
    pub &'static str,
    pub &'static str,
);
pub(super) const REGIONS: &[Region] = &[
    Region(
        &["workspace", "home", "command", "statusbar"],
        "工作台",
        "Workbench",
    ),
    Region(&["sidebar", "project"], "项目与侧栏", "Projects & sidebar"),
    Region(&["session"], "会话", "Sessions"),
    Region(&["conversation"], "消息", "Messages"),
    Region(&["composer"], "输入区", "Composer"),
    Region(
        &["inspector", "nested"],
        "检查器与嵌套",
        "Inspector & nested",
    ),
    Region(
        &["file", "document", "image", "markdown", "attachment"],
        "文件与预览",
        "Files & previews",
    ),
    Region(&["editor"], "编辑器", "Editor"),
    Region(&["git", "review"], "Git 与审查", "Git & review"),
    Region(
        &["terminal", "debug", "test"],
        "终端与调试",
        "Terminal & debug",
    ),
    Region(&["browser"], "浏览器", "Browser"),
    Region(&["model", "provider"], "模型与供应商", "Models & providers"),
    Region(
        &["agent", "tool", "context"],
        "智能体与工具",
        "Agents & tools",
    ),
    Region(
        &["resource", "plugin", "market", "mcp", "extension", "skill"],
        "资源与插件",
        "Resources & plugins",
    ),
    Region(
        &["settings", "node", "collaboration", "tray", "notification"],
        "设置与系统",
        "Settings & system",
    ),
];

impl Region {
    pub fn includes(&self, slot: UiSlot) -> bool {
        slot.wire_name()
            .split_once('.')
            .is_some_and(|(key, _)| self.0.contains(&key))
    }
    pub fn label(&self, shell: &Shell) -> &'static str {
        shell.tr(self.1, self.2)
    }
}

pub(super) fn region(slot: UiSlot) -> Option<usize> {
    REGIONS.iter().position(|r| r.includes(slot))
}

pub(super) fn results(area: Option<usize>, query: &str) -> Vec<UiSlot> {
    let query = query.trim().to_ascii_lowercase();
    UiSlot::ALL
        .iter()
        .copied()
        .filter(|&slot| {
            let index = region(slot);
            (area.is_none() || area == index)
                && (slot.wire_name().contains(&query)
                    || index.is_some_and(|i| {
                        REGIONS[i].1.contains(&query)
                            || REGIONS[i].2.to_ascii_lowercase().contains(&query)
                    }))
        })
        .collect()
}

pub(super) fn purpose(shell: &Shell, slot: UiSlot) -> &'static str {
    use UiSlot::*;
    match slot {
        NestedComponents => shell.tr("嵌套组件需要单独声明挂载目标。示例挂在首页卡片区。", "Nested components require a placement. This one targets home cards."),
        ToolRenderer | ConversationToolResult => shell.tr("显示匹配工具名的结果。示例仅匹配 sample。", "Shows output for a matching tool. This example matches only sample."),
        CommandShortcuts => shell.tr("注册快捷键。发布前检查键位冲突。", "Registers a shortcut. Check for key conflicts before publishing."),
        ComposerCommands | ComposerCompletions => shell.tr("输入时提供命令或补全。令牌需符合输入区语法。", "Offers a command or suggestion while typing. Its token must follow composer syntax."),
        TerminalSelectionActions => shell.tr("选择输出行后提供操作。模板不读取选中的文本。", "Adds an action after output lines are selected. The template reads no selected text."),
        DebugVariableActions => shell.tr("选择参数名后提供操作。模板不读取参数值。", "Adds an action after selecting a parameter name. The template reads no values."),
        _ if slot.is_panel() => shell.tr("承载插件面板。此模板只显示静态内容。", "Hosts a plugin panel. This template displays static content only."),
        _ if slot.browser_bound() => shell.tr("随浏览器页面显示。页面读取与自动化需要另行授权。", "Follows the browser page. Page reads and automation require separate grants."),
        _ if slot.is_project_action() => shell.tr("从项目入口打开同一项目内的插件面板。", "Opens a plugin panel in the same project from a project action."),
        _ if slot.is_decoration() => shell.tr("在对应条目旁显示标记，不授予读取条目内容的权限。", "Shows a marker beside the item without granting access to its contents."),
        _ if slot.file_outlet() => shell.tr("跟随当前项目文件或审查目标。切换目标后旧实例失效。", "Follows the active project file or review target. Switching targets expires the old instance."),
        _ if slot.is_contextual() => shell.tr("随当前目标提供入口。传递上下文需另行声明并授权。", "Adds an entry for the current target. Context delivery needs a separate declaration and grant."),
        _ => shell.tr("在对应视图增加一项。实际显示取决于视图和作用域。", "Adds an item to the corresponding view. Visibility depends on the view and scope."),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn regions_partition_registry_and_search_intersects_area() {
        for &slot in UiSlot::ALL {
            assert_eq!(
                REGIONS.iter().filter(|r| r.includes(slot)).count(),
                1,
                "{slot:?}"
            );
        }
        let browser = region(UiSlot::BrowserToolbar);
        assert_eq!(results(browser, " ToOLbar "), [UiSlot::BrowserToolbar]);
        assert_eq!(results(None, "浏览器"), results(browser, ""));
        assert_eq!(results(None, "Browser"), results(browser, ""));
        assert!(results(browser, "git").is_empty());
        assert_eq!(results(None, ""), UiSlot::ALL);
    }
}
