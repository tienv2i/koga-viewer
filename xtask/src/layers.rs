//! Workspace dependency layering and GUI boundary enforcement (`cargo xtask layers`).

use std::fmt;

use serde_json::Value;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Class {
    Layer(u8),
    ExemptNoGui,
    ExemptUi,
}

impl Class {
    const fn layer(self) -> Option<u8> {
        match self {
            Self::Layer(l) => Some(l),
            Self::ExemptNoGui | Self::ExemptUi => None,
        }
    }

    const fn allows_gui(self) -> bool {
        match self {
            Self::Layer(l) => l >= UI_MIN_LAYER,
            Self::ExemptUi => true,
            Self::ExemptNoGui => false,
        }
    }
}

/// First layer allowed to depend on a GUI toolkit (`iced`, `egui`, `eframe`).
pub const UI_MIN_LAYER: u8 = 5;

/// Workspace crate layer table (package names without `photon-image-viewer-` prefix).
pub const TABLE: &[(&str, Class)] = &[
    ("engine-core", Class::Layer(0)),
    ("codecs", Class::Layer(1)),
    ("engine-ui", Class::Layer(1)),
    ("engine-viewer", Class::Layer(2)),
    ("engine", Class::Layer(3)),
    ("automation", Class::Layer(4)),
    ("ui-kit", Class::Layer(4)),
    ("system-dialog", Class::Layer(5)),
    ("ui-iced-kit", Class::Layer(5)),
    ("ui-iced", Class::Layer(6)),
    ("photon-image-viewer", Class::ExemptUi),
    ("xtask", Class::ExemptNoGui),
];

/// GUI / windowing toolkits forbidden in all non-UI layers (`L0`-`L4`, `xtask`).
pub const GUI_CRATES: &[&str] =
    &["iced", "egui", "eframe", "winit", "rfd", "slint", "tauri", "gtk", "gtk4", "fltk", "druid", "dioxus", "relm4"];

pub fn short_name(pkg: &str) -> &str {
    pkg.strip_prefix("photon-image-viewer-").unwrap_or(pkg)
}

pub fn classify(pkg: &str) -> Option<Class> {
    let s = short_name(pkg);
    TABLE.iter().find(|(n, _)| *n == s).map(|(_, c)| *c)
}

fn matches_prefix_list(dep_name: &str, list: &[&str]) -> bool {
    list.iter().any(|&g| dep_name == g || dep_name.starts_with(&format!("{g}-")))
}

#[derive(Debug, Clone)]
pub struct Dep {
    pub name: String,
    pub workspace: bool,
}

#[derive(Debug, Clone)]
pub struct Crate {
    pub name: String,
    pub deps: Vec<Dep>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Violation {
    Unregistered { krate: String },
    UpwardOrSideways { krate: String, dep: String, from: u8, to: u8 },
    GuiInHeadlessCrate { krate: String, dep: String },
}

impl fmt::Display for Violation {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Unregistered { krate } => {
                write!(f, "{krate}: unregistered workspace crate; add it to xtask/src/layers.rs TABLE")
            }
            Self::UpwardOrSideways { krate, dep, from, to } => {
                write!(f, "{krate} (L{from}) -> {dep} (L{to}): may only depend on strictly lower layers")
            }
            Self::GuiInHeadlessCrate { krate, dep } => {
                write!(f, "{krate}: depends on GUI crate `{dep}`, but must remain 100% headless")
            }
        }
    }
}

pub fn check(crates: &[Crate]) -> Vec<Violation> {
    let mut out = Vec::new();
    for c in crates {
        let Some(class) = classify(&c.name) else {
            out.push(Violation::Unregistered { krate: c.name.clone() });
            continue;
        };
        for d in &c.deps {
            if !class.allows_gui() && matches_prefix_list(&d.name, GUI_CRATES) {
                out.push(Violation::GuiInHeadlessCrate { krate: c.name.clone(), dep: d.name.clone() });
            }
            if !d.workspace || d.name == c.name {
                continue;
            }
            if let (Some(from), Some(to)) = (class.layer(), classify(&d.name).and_then(Class::layer))
                && to >= from
            {
                out.push(Violation::UpwardOrSideways { krate: c.name.clone(), dep: d.name.clone(), from, to });
            }
        }
    }
    out.sort_by_key(ToString::to_string);
    out.dedup();
    out
}

pub fn from_metadata(meta: &Value) -> Result<Vec<Crate>, String> {
    let pkgs = meta["packages"].as_array().ok_or("cargo metadata missing `packages` array")?;
    let members: Vec<&str> = pkgs.iter().filter_map(|p| p["name"].as_str()).collect();
    let mut out = Vec::with_capacity(pkgs.len());
    for p in pkgs {
        let name = p["name"].as_str().ok_or("package missing `name`")?.to_owned();
        let mut deps = Vec::new();
        for d in p["dependencies"].as_array().into_iter().flatten() {
            let dname = d["name"].as_str().unwrap_or_default().to_owned();
            let workspace = members.contains(&dname.as_str()) || d["path"].is_string();
            deps.push(Dep { name: dname, workspace });
        }
        out.push(Crate { name, deps });
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn c(name: &str, deps: &[(&str, bool)]) -> Crate {
        Crate {
            name: name.to_string(),
            deps: deps.iter().map(|(n, w)| Dep { name: (*n).to_string(), workspace: *w }).collect(),
        }
    }

    #[test]
    fn valid_downward_graph_passes() {
        let graph = [
            c("photon-image-viewer-engine-core", &[("serde", false)]),
            c("photon-image-viewer-engine-ui", &[("photon-image-viewer-engine-core", true)]),
            c(
                "photon-image-viewer-engine-viewer",
                &[("photon-image-viewer-engine-core", true), ("photon-image-viewer-engine-ui", true)],
            ),
            c(
                "photon-image-viewer-engine",
                &[
                    ("photon-image-viewer-engine-core", true),
                    ("photon-image-viewer-engine-ui", true),
                    ("photon-image-viewer-engine-viewer", true),
                ],
            ),
            c("photon-image-viewer-automation", &[("photon-image-viewer-engine", true)]),
            c(
                "photon-image-viewer-ui-kit",
                &[("photon-image-viewer-engine-ui", true), ("photon-image-viewer-engine-core", true)],
            ),
            c("photon-image-viewer-ui-iced-kit", &[("photon-image-viewer-ui-kit", true), ("iced", false)]),
            c(
                "photon-image-viewer-ui-iced",
                &[("photon-image-viewer-engine", true), ("photon-image-viewer-ui-iced-kit", true), ("iced", false)],
            ),
            c("photon-image-viewer", &[("photon-image-viewer-ui-iced", true)]),
        ];
        assert!(check(&graph).is_empty());
    }

    #[test]
    fn gui_in_core_or_xtask_and_upward_deps_are_rejected() {
        let v = check(&[
            c("photon-image-viewer-engine-core", &[("iced", false)]),
            c("photon-image-viewer-engine-viewer", &[("winit", false)]),
            c("xtask", &[("iced", false)]),
            c("photon-image-viewer-ui-kit", &[("photon-image-viewer-ui-iced-kit", true)]),
        ]);
        assert_eq!(v.len(), 4);
    }
}
