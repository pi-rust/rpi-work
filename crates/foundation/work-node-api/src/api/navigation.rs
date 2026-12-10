use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum NavigationIcon {
    Folder,
    MessageCircle,
    Blocks,
    CodeXml,
    Database,
    FileText,
    GitBranch,
    Globe,
    Goal,
    ListChecks,
    Terminal,
    Layers,
}

#[derive(Clone, Copy, Debug, Default, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct NavigationIcons {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub project: Option<NavigationIcon>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub session: Option<NavigationIcon>,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PackageAppearance {
    pub package: String,
    #[serde(default)]
    pub icons: NavigationIcons,
}
