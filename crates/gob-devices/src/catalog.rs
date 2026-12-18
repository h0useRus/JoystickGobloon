//! Every device plugin found: `devices/` next to the program, then the user's own folder
//! (a plugin there with the same id replaces the shipped one). Plugins sit in a folder per
//! brand: `devices/<brand>/<device>/device.gob`.

use std::path::{Path, PathBuf};

use crate::inputs::Inputs;
use crate::plugin::{DevicePlugin, MANIFEST, Manifest};

/// How deep plugin folders are looked for below a plugins folder (brand folders).
const MAX_DEPTH: u8 = 2;

#[derive(Debug, Default)]
pub struct Catalog {
    pub plugins: Vec<DevicePlugin>,
    /// Plugin folders that did not load, with why.
    pub errors: Vec<(PathBuf, String)>,
}

impl Catalog {
    /// Loads every plugin folder (one with a `device.gob`) in `dirs` and their brand folders,
    /// in order; a later plugin replaces an earlier one with the same id.
    pub fn load(dirs: &[PathBuf]) -> Self {
        let mut catalog = Self::default();
        for folder in plugin_folders(dirs) {
            match DevicePlugin::load(&folder) {
                Ok(plugin) => catalog.add(plugin),
                Err(e) => catalog.errors.push((folder, e)),
            }
        }
        catalog
    }

    pub fn add(&mut self, plugin: DevicePlugin) {
        self.plugins.retain(|p| p.id() != plugin.id());
        self.plugins.push(plugin);
    }

    pub fn get(&self, id: &str) -> Option<&DevicePlugin> {
        self.plugins.iter().find(|p| p.id() == id)
    }

    /// The plugin fitting a connected device best, if any (see [`crate::plugin::fit`]).
    pub fn find(&self, vid: u16, pid: u16, name: &str) -> Option<&DevicePlugin> {
        self.plugins
            .iter()
            .filter_map(|p| p.fit(vid, pid, name).map(|f| (f, p)))
            .max_by_key(|(s, _)| *s)
            .map(|(_, p)| p)
    }

    /// Puts the user's taught numbering (`<dir>/<plugin id>.gob`) over every plugin's defaults.
    /// Returns the files that could not be read.
    pub fn load_taught(&mut self, dir: &Path) -> Vec<(PathBuf, String)> {
        let mut errors = Vec::new();
        for plugin in &mut self.plugins {
            let path = taught_path(dir, plugin.id());
            match Inputs::load(&path) {
                Ok(taught) => plugin.set_taught(&taught),
                Err(e) => errors.push((path, e)),
            }
        }
        errors
    }
}

/// The extra buttons of every plugin in `dirs` (see [`Manifest::hid_rules`]), in the order
/// [`Catalog::load`] has them, without loading pictures. Plugins that do not load are left out.
pub fn hid_rules(dirs: &[PathBuf]) -> Vec<gob_input::HidRule> {
    let mut manifests: Vec<Manifest> = Vec::new();
    for folder in plugin_folders(dirs) {
        let Ok(manifest) = Manifest::load(&folder) else {
            continue;
        };
        manifests.retain(|m| m.id != manifest.id);
        manifests.push(manifest);
    }
    manifests.iter().flat_map(Manifest::hid_rules).collect()
}

/// Every plugin folder (one with a `device.gob`) in `dirs` and their brand folders, in order.
fn plugin_folders(dirs: &[PathBuf]) -> Vec<PathBuf> {
    let mut found = Vec::new();
    for dir in dirs {
        collect_folders(dir, 0, &mut found);
    }
    found
}

fn collect_folders(dir: &Path, depth: u8, found: &mut Vec<PathBuf>) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    let mut folders: Vec<PathBuf> = entries
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.is_dir())
        // Folders of downloads and imports still being unpacked (`.download-*`, `.import-*`).
        .filter(|p| {
            !p.file_name()
                .is_some_and(|n| n.to_string_lossy().starts_with('.'))
        })
        .collect();
    folders.sort();
    for folder in folders {
        if folder.join(MANIFEST).is_file() {
            found.push(folder);
        } else if depth < MAX_DEPTH {
            collect_folders(&folder, depth + 1, found);
        }
    }
}

/// Where the user's taught numbering of a plugin lives.
pub fn taught_path(dir: &Path, id: &str) -> PathBuf {
    dir.join(format!("{id}.gob"))
}
