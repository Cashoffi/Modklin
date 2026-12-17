use crate::{
    jar::{self, Kind, Loader},
    prism,
    project::{Diagnostics, MissingDependency, ProjectFile},
    versions,
};
use std::collections::HashMap;

pub struct Finding {
    pub path: String,
    pub issue: Issue,
}
pub enum Issue {
    Loader(Loader),
    Duplicate(String, String),
    Version {
        owner: String,
        id: String,
        wanted: String,
        actual: String,
    },
    Conflict {
        owner: String,
        id: String,
        range: String,
        actual: String,
        warning: bool,
    },
}
impl Finding {
    pub fn loader(path: &str, found: Loader) -> Self {
        Self {
            path: path.into(),
            issue: Issue::Loader(found),
        }
    }
}
impl Diagnostics {
    pub fn count(&self) -> usize {
        self.missing.len() + self.unreadable.len() + self.findings.len()
    }
    pub fn check(
        &mut self,
        files: &[ProjectFile],
        bundled: &[(String, jar::Mod)],
        instance: Option<&prism::Instance>,
    ) {
        let roots = files
            .iter()
            .filter(|file| file.enabled == Some(true))
            .flat_map(|file| file.mods.iter().map(|m| (file.path.as_str(), m)));
        let mut seen = HashMap::new();
        for (path, m) in roots.clone() {
            if let Some(first) = seen.insert((m.loader, &m.id), path)
                && first != path
            {
                self.findings.push(Finding {
                    path: path.into(),
                    issue: Issue::Duplicate(m.id.clone(), first.into()),
                });
            }
        }
        let mods = roots.chain(bundled.iter().map(|(p, m)| (p.as_str(), m)));
        let mut installed = HashMap::new();
        for (_, m) in mods.clone() {
            for key in m.provided_ids() {
                let version = m.version.as_deref();
                installed
                    .entry(key)
                    .and_modify(|v| {
                        if *v != version {
                            *v = None
                        }
                    })
                    .or_insert(version);
            }
        }
        let target = instance.and_then(|i| i.mod_loader);
        let minecraft = instance.and_then(|i| i.minecraft.as_deref());
        self.connector = target == Some(Loader::NeoForge)
            && installed.contains_key(&(Loader::NeoForge, "connector"));
        self.forgified_api =
            self.connector && installed.contains_key(&(Loader::NeoForge, "forgified_fabric_api"));
        if self.forgified_api {
            // Presence only. The NeoForge port's version isn't a Fabric API version.
            for id in ["fabric", "fabric-api"] {
                installed.entry((Loader::Fabric, id)).or_insert(None);
            }
        }
        for (path, m) in mods {
            if target.is_some_and(|loader| loader != m.loader)
                && !(self.connector && m.loader == Loader::Fabric)
            {
                continue;
            }
            for d in &m.dependencies {
                let id = d.id.as_str();
                let actual = if m.requires_mod(id) {
                    let Some(v) = installed.get(&(m.loader, id)) else {
                        if d.kind == Kind::Required {
                            self.missing.push(MissingDependency {
                                source: path.into(),
                                mod_id: m.id.clone(),
                                mod_name: m.name().into(),
                                dependency_id: id.into(),
                                version_range: d.version_range.clone(),
                                side: d.side,
                            });
                        }
                        continue;
                    };
                    *v
                } else {
                    match id {
                        "minecraft" => instance.and_then(|i| i.minecraft.as_deref()),
                        "neoforge" | "fabricloader" => instance
                            .filter(|i| i.mod_loader == Some(m.loader))
                            .and_then(|i| i.loader.as_deref()?.split_once(' ').map(|(_, v)| v)),
                        _ => continue,
                    }
                };
                let range = d.version_range.as_deref().unwrap_or("*");
                let conflict = matches!(d.kind, Kind::Breaks | Kind::Conflict);
                let matched = if range == "*" && m.requires_mod(id) {
                    Some(true)
                } else {
                    actual.and_then(|v| {
                        versions::dependency_matches(m.loader, minecraft, id, v, range)
                    })
                };
                let Some(matched) = matched else {
                    if range != "*" {
                        self.unchecked += 1
                    }
                    continue;
                };
                if matched != conflict {
                    continue;
                }
                let owner = m.name().to_owned();
                let actual = actual.unwrap_or("—").to_owned();
                let issue = if conflict {
                    Issue::Conflict {
                        owner,
                        id: id.into(),
                        range: range.into(),
                        actual,
                        warning: d.kind == Kind::Conflict,
                    }
                } else {
                    Issue::Version {
                        owner,
                        id: id.into(),
                        wanted: range.into(),
                        actual,
                    }
                };
                self.findings.push(Finding {
                    path: path.into(),
                    issue,
                });
            }
        }
        self.findings.sort_by(|a, b| a.path.cmp(&b.path));
        self.missing.sort_by(|a, b| {
            (&a.source, &a.mod_id, &a.dependency_id).cmp(&(&b.source, &b.mod_id, &b.dependency_id))
        });
    }
}
