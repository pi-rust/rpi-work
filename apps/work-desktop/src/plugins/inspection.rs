//! Compare the parsed TAR with the current in-memory registration snapshot.
//! The node still verifies the installed bytes, ownership and replacement authority.
use super::*;
use semver::{Op, Version, VersionReq};
use std::collections::BTreeSet;

struct Permissions<'a> {
    granted: BTreeSet<&'a str>,
    added: Vec<&'a str>,
    removed: Vec<&'a str>,
}

fn permissions<'a>(archive: &'a Archive, prior: Option<&'a Record>) -> Permissions<'a> {
    let requested = catalog::market::requirements(archive).permissions;
    let granted = prior
        .into_iter()
        .flat_map(|r| &r.inspector_grants)
        .map(String::as_str)
        .collect();
    Permissions {
        added: requested.difference(&granted).copied().collect(),
        removed: granted.difference(&requested).copied().collect(),
        granted,
    }
}

#[derive(Clone, Copy)]
struct Claim<'a> {
    kind: NativeKind,
    name: &'a str,
    version: &'a str,
    exact: bool,
    digest: Option<&'a str>,
}

fn claims(manifest: &Manifest) -> impl Iterator<Item = Claim<'_>> {
    // A resource satisfying its own dependency has already passed Manifest::validate.
    manifest
        .resources
        .iter()
        .map(|r| Claim {
            kind: r.kind,
            name: &r.name,
            version: &r.version,
            exact: true,
            digest: match &r.source {
                Source::Global { sha256 } => Some(sha256),
                _ => None,
            },
        })
        .chain(manifest.external_dependencies().map(|d| Claim {
            kind: d.kind,
            name: &d.name,
            version: &d.version,
            exact: false,
            digest: d.sha256.as_deref(),
        }))
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Conflict {
    Case,
    Digest,
    Version,
}

// Cargo requirements are conjunctions. For stable versions the first shared
// release must be zero or the lower bound of one comparator. A strict partial
// bound (>1 or >1.2) excludes that entire major or minor. Leave prerelease-only
// intersections to the node rather than inferring a conflict from stable bounds.
fn disjoint(left: &VersionReq, right: &VersionReq) -> bool {
    let shared = |v: &Version| left.matches(v) && right.matches(v);
    if shared(&Version::new(0, 0, 0)) {
        return false;
    }
    for c in left.comparators.iter().chain(&right.comparators) {
        if !c.pre.is_empty() {
            return false;
        }
        let mut v = Version::new(
            c.major,
            c.minor.unwrap_or_default(),
            c.patch.unwrap_or_default(),
        );
        if c.op == Op::Greater {
            let part = if c.minor.is_none() {
                &mut v.major
            } else if c.patch.is_none() {
                &mut v.minor
            } else {
                &mut v.patch
            };
            let Some(next) = part.checked_add(1) else {
                return false;
            };
            *part = next;
        }
        if shared(&v) {
            return false;
        }
    }
    true
}

impl Claim<'_> {
    fn conflict(self, other: Self) -> Option<Conflict> {
        if self.name != other.name {
            return Some(Conflict::Case);
        }
        if let (Some(a), Some(b)) = (self.digest, other.digest)
            && a != b
        {
            return Some(Conflict::Digest);
        }
        let incompatible = match (self.exact, other.exact) {
            (true, true) => self.version != other.version,
            (false, true) => return other.conflict(self),
            (true, false) => !VersionReq::parse(other.version)
                .ok()?
                .matches(&Version::parse(self.version).ok()?),
            (false, false) => disjoint(
                &VersionReq::parse(self.version).ok()?,
                &VersionReq::parse(other.version).ok()?,
            ),
        };
        incompatible.then_some(Conflict::Version)
    }
}

struct Edge<'a> {
    incoming: Claim<'a>,
    peers: Vec<(&'a str, Claim<'a>, Option<Conflict>)>,
}

fn graph<'a>(manifest: &'a Manifest, records: &'a [Record]) -> impl Iterator<Item = Edge<'a>> {
    let id = canonical_plugin_id(&manifest.id);
    claims(manifest).map(move |incoming| {
        let mut peers = Vec::new();
        for record in records {
            let other = &record.manifest;
            if !record.enabled || canonical_plugin_id(&other.id) == id {
                continue;
            }
            for peer in claims(other) {
                if incoming.kind == peer.kind && incoming.name.eq_ignore_ascii_case(peer.name) {
                    peers.push((other.id.as_str(), peer, incoming.conflict(peer)));
                }
            }
        }
        Edge { incoming, peers }
    })
}

impl Shell {
    // Command roots are reserved even for disabled registrations (Store::install_at).
    fn reserved_plugin_names(&self, manifest: &Manifest) -> Vec<String> {
        let id = canonical_plugin_id(&manifest.id);
        let legacy = self.desktop_plugins.legacy();
        let mut taken = Vec::new();
        if legacy.iter().any(|p| canonical_plugin_id(&p.id) == id) {
            taken.push(id.to_owned());
        }
        for command in manifest
            .contributions
            .iter()
            .filter_map(Contribution::command_root)
        {
            let token = format!("/{command}");
            if work_host::plugins::is_builtin(&token)
                || legacy
                    .iter()
                    .flat_map(|p| &p.prompts)
                    .any(|p| p.token == token)
                || self
                    .desktop_plugins
                    .archives
                    .records()
                    .iter()
                    .filter(|r| canonical_plugin_id(&r.manifest.id) != id)
                    .flat_map(|r| &r.manifest.contributions)
                    .any(|item| item.command_root() == Some(command))
            {
                taken.push(token);
            }
        }
        taken
    }

    pub(super) fn market_conflict(&self, archive: &Archive) -> bool {
        let manifest = archive.manifest();
        !self.reserved_plugin_names(manifest).is_empty()
            || graph(manifest, self.desktop_plugins.archives.records())
                .any(|edge| edge.peers.iter().any(|(_, _, conflict)| conflict.is_some()))
    }

    // The host renders all archive facts first and owns the separate confirmation bar.
    pub(in crate::shell) fn market_review_sections(&self, body: Div, cx: &Context<Self>) -> Div {
        let page = &self.resource_settings.plugins;
        let body = if let Some(preview) = page
            .awaiting_review()
            .filter(|p| page.release_for(p).is_some())
        {
            body.child(self.market_archive_risk(catalog::market::archive_risk(&preview.archive)))
        } else {
            body
        };
        if (!self.has_plugin_slot(UiSlot::MarketDetailsSections)
            && !self.has_plugin_slot(UiSlot::MarketReviewItems))
            || page.awaiting_review().is_none()
            || self.plugin_install_pending()
        {
            return body;
        }
        let details = page
            .details_open
            .then(|| {
                self.market_plugin_section(
                    UiSlot::MarketDetailsSections,
                    Some(&self.market_review_key(UiSlot::MarketDetailsSections)),
                    self.tr(
                        "第三方插件提供的补充详情",
                        "Additional details from third-party plugins",
                    ),
                    cx,
                )
            })
            .flatten();
        let notes = self.market_plugin_section(
            UiSlot::MarketReviewItems,
            Some(&self.market_review_key(UiSlot::MarketReviewItems)),
            self.tr(
                "第三方插件提示 · 请以 WorkrPi 的权限和来源审核为准",
                "Third-party plugin notes · Rely on WorkrPi for permission and source checks",
            ),
            cx,
        );
        if details.is_none() && notes.is_none() {
            return body;
        }
        body.child(
            div()
                .id(gpui::SharedString::from(page.review_instance.to_string()))
                .flex()
                .flex_col()
                .min_w_0()
                .gap_2()
                .children(details)
                .children(notes),
        )
    }

    pub(super) fn market_inspection(&self, archive: &Archive, _cx: &Context<Self>) -> Div {
        let manifest = archive.manifest();
        let palette = self.palette;
        let prior = self.registered_plugin(manifest);
        let diff = permissions(archive, prior);
        let mut body = div().flex().flex_col().min_w_0().gap_2();
        if !diff.granted.is_empty() || !diff.added.is_empty() {
            let summary = format!(
                "{} {} · {} {} · {} {}",
                self.tr("当前已授权", "Currently granted"),
                diff.granted.len(),
                self.tr("新增", "Added"),
                diff.added.len(),
                self.tr("移除", "Removed"),
                diff.removed.len()
            );
            let mut section = self
                .plugin_review_section(self.tr("权限变化", "Permission changes"))
                .child(self.text(summary, 13., palette.text));
            if prior.is_some() {
                let note = self.tr(
                    "已登记的授权仅适用于原归档。安装时需重新确认所列权限。",
                    "Existing grants apply only to the previous archive. Confirm the requested permissions for this installation.",
                );
                section = section.child(self.text(note, 12., palette.muted));
            }
            for grant in diff
                .added
                .iter()
                .copied()
                .chain(diff.granted.iter().copied())
            {
                let (label, color) = if !diff.granted.contains(grant) {
                    (self.tr("新增", "Added"), palette.warning)
                } else if diff.removed.binary_search(&grant).is_ok() {
                    (self.tr("移除", "Removed"), palette.muted)
                } else {
                    (self.tr("已授权", "Granted"), palette.text)
                };
                section = section.child(self.text(
                    format!(
                        "{label} · {} · {grant}",
                        self.plugin_permission_description(grant)
                    ),
                    12.,
                    color,
                ));
            }
            body = body.child(section);
        }
        for name in self.reserved_plugin_names(manifest) {
            body = body.child(self.text(
                format!(
                    "{} · {name}",
                    self.tr(
                        "插件标识或命令已被占用",
                        "Plugin ID or command already reserved"
                    )
                ),
                13.,
                palette.danger,
            ));
        }
        if manifest.needs_local_resources() {
            let mut section = self.plugin_review_section(self.tr("依赖图", "Dependency graph"));
            for edge in graph(manifest, self.desktop_plugins.archives.records()) {
                let item = edge.incoming;
                let role = if item.exact {
                    self.tr("资源", "Resource")
                } else {
                    self.tr("依赖", "Requires")
                };
                section = section.child(self.plugin_review_row(
                    format!(
                        "{} → {} {} · {}",
                        manifest.id,
                        kind_name(item.kind),
                        item.name,
                        item.version
                    ),
                    role,
                ));
                for (id, peer, issue) in edge.peers {
                    let state = match issue {
                        Some(Conflict::Case) => self.tr("名称大小写冲突", "Name case conflict"),
                        Some(Conflict::Version) => self.tr("版本冲突", "Version conflict"),
                        Some(Conflict::Digest) => self.tr("摘要冲突", "Digest conflict"),
                        None => {
                            self.tr("共享引用，待核验", "Shared reference, verification pending")
                        }
                    };
                    let color = if issue.is_some() {
                        palette.danger
                    } else {
                        palette.muted
                    };
                    let version = if peer.exact {
                        format!("={}", peer.version)
                    } else {
                        peer.version.to_owned()
                    };
                    section = section.child(
                        self.text(
                            format!("↳ {id} → {} {version} · {state}", peer.name),
                            12.,
                            color,
                        )
                        .pl_3(),
                    );
                }
            }
            let note = self.tr(
                "仅比较已启用插件的声明。安装时由本机节点核验全局资源、来源与共享扩展的替换限制。",
                "Compared with enabled plugin declarations. The local node verifies global resources, sources and shared extension replacement at install time.",
            );
            body = body.child(section.child(self.text(note, 12., palette.muted)));
        }
        body
    }
}

#[cfg(test)]
#[path = "inspection/tests.rs"]
mod tests;
