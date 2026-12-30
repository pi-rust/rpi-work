//! Storage shared by the WorkrPi desktop, local node and update installer.

use std::{ffi::OsString, path::PathBuf};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Platform {
    Windows,
    Mac,
    Unix,
}

const PLATFORM: Platform = if cfg!(windows) {
    Platform::Windows
} else if cfg!(target_os = "macos") {
    Platform::Mac
} else {
    Platform::Unix
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Directory {
    Config,
    Node,
    Runtime,
    Updates,
    /// Per-user staging; never write new files to legacy config directories.
    Temporary,
}

/// Resolves a desktop directory without moving files. Existing installations keep their data paths.
/// An absolute `RPI_WORK_HOME` selects a separate root. Explicit config and node paths take priority.
#[must_use]
pub fn directory(kind: Directory) -> Option<PathBuf> {
    resolve(
        kind,
        PLATFORM,
        |name| std::env::var_os(name),
        |path| {
            // Treat inaccessible paths and broken symlinks as occupied. Do not
            // silently create an empty profile when an existing one is unavailable.
            !matches!(path.symlink_metadata(), Err(error) if error.kind() == std::io::ErrorKind::NotFound)
        },
    )
}

fn resolve(
    kind: Directory,
    platform: Platform,
    mut environment: impl FnMut(&str) -> Option<OsString>,
    occupied: impl FnOnce(&std::path::Path) -> bool,
) -> Option<PathBuf> {
    let mut path = |name| environment(name).map(PathBuf::from);
    let explicit = match kind {
        Directory::Config => path("RPI_WORK_CONFIG_DIR"),
        Directory::Node => path("RPI_WORK_DATA_DIR"),
        _ => None,
    };
    if let Some(explicit) = explicit {
        return (kind != Directory::Config || explicit.is_absolute()).then_some(explicit);
    }
    let suffix = match kind {
        Directory::Config => "config",
        Directory::Node => "data/node",
        Directory::Runtime => "runtime",
        Directory::Updates => "cache/updates",
        Directory::Temporary => "tmp",
    };
    if let Some(root) = path("RPI_WORK_HOME") {
        return root.is_absolute().then(|| root.join(suffix));
    }
    let home = path(if platform == Platform::Windows {
        "USERPROFILE"
    } else {
        "HOME"
    });
    let unified = home
        .as_ref()
        .map(|home| home.join(".rpi/workrpi").join(suffix));
    if kind == Directory::Temporary {
        return unified.filter(|path| path.is_absolute());
    }
    let legacy_base = match platform {
        Platform::Windows => path("LOCALAPPDATA")
            .or_else(|| (kind == Directory::Node).then(|| home.clone()).flatten()),
        Platform::Mac => home.as_ref().map(|home| {
            home.join(if kind == Directory::Updates {
                "Library/Caches"
            } else {
                "Library/Application Support"
            })
        }),
        Platform::Unix => match kind {
            Directory::Config => {
                path("XDG_CONFIG_HOME").or_else(|| home.as_ref().map(|home| home.join(".config")))
            }
            Directory::Updates => {
                path("XDG_CACHE_HOME").or_else(|| home.as_ref().map(|home| home.join(".cache")))
            }
            _ => path("XDG_DATA_HOME")
                .or_else(|| home.as_ref().map(|home| home.join(".local/share"))),
        },
    };
    let legacy = legacy_base.map(|base| {
        let root = base.join("rpi-work");
        match kind {
            Directory::Config => root,
            Directory::Node => root.join("node"),
            Directory::Runtime => root.join("runtime"),
            Directory::Updates => root.join("updates"),
            Directory::Temporary => unreachable!(),
        }
    });
    if kind != Directory::Updates
        && let Some(legacy) = legacy.as_ref().filter(|path| occupied(path))
    {
        return Some(legacy.clone());
    }
    unified.or(legacy)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::Path;

    #[test]
    fn platform_layouts_keep_existing_profiles_and_consolidate_new_writes() {
        let home = std::env::temp_dir().join("workrpi-layout-home");
        for (platform, config, data) in [
            (
                Platform::Mac,
                "Library/Application Support",
                "Library/Application Support",
            ),
            (Platform::Windows, "appdata", "appdata"),
            (Platform::Unix, "xdg-config", "xdg-data"),
        ] {
            let env = |name: &str| match name {
                "HOME" | "USERPROFILE" => Some(home.clone().into_os_string()),
                "LOCALAPPDATA" => Some(home.join("appdata").into_os_string()),
                "XDG_CONFIG_HOME" => Some(home.join("xdg-config").into_os_string()),
                "XDG_DATA_HOME" => Some(home.join("xdg-data").into_os_string()),
                _ => None,
            };
            for (kind, unified, legacy_base, legacy_suffix) in [
                (Directory::Config, "config", config, ""),
                (Directory::Node, "data/node", data, "node"),
                (Directory::Runtime, "runtime", data, "runtime"),
                (Directory::Updates, "cache/updates", "", "updates"),
                (Directory::Temporary, "tmp", "", "tmp"),
            ] {
                let expected = home.join(".rpi/workrpi").join(unified);
                assert_eq!(
                    resolve(kind, platform, env, |_| false),
                    Some(expected.clone())
                );
                let legacy = home.join(legacy_base).join("rpi-work").join(legacy_suffix);
                assert_eq!(
                    resolve(kind, platform, env, |_| true),
                    Some(
                        if matches!(kind, Directory::Updates | Directory::Temporary) {
                            expected
                        } else {
                            legacy
                        }
                    )
                );
            }
        }
    }

    #[test]
    fn explicit_paths_precede_the_root_and_legacy_layout() {
        let root = std::env::temp_dir().join("custom-workrpi");
        let env = |name: &str| match name {
            "RPI_WORK_HOME" => Some(root.clone().into_os_string()),
            "RPI_WORK_DATA_DIR" => Some(root.join("node-override").into_os_string()),
            "RPI_WORK_CONFIG_DIR" => Some(root.join("config-override").into_os_string()),
            _ => None,
        };
        for (kind, suffix) in [
            (Directory::Config, "config-override"),
            (Directory::Node, "node-override"),
            (Directory::Runtime, "runtime"),
            (Directory::Updates, "cache/updates"),
            (Directory::Temporary, "tmp"),
        ] {
            assert_eq!(
                resolve(kind, PLATFORM, env, |_| panic!("explicit path should win")),
                Some(root.join(suffix))
            );
        }
        assert_eq!(
            resolve(
                Directory::Node,
                PLATFORM,
                |name| (name == "RPI_WORK_HOME").then(|| Path::new("relative").into()),
                |_| false
            ),
            None
        );
    }
}
