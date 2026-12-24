//! The device plugins shown and mapped: ones next to the program (`devices/`, if any: releases
//! ship none, see [`super::download`]) and the user's own and downloaded ones
//! (`<data dir>/devices`), in folders per brand; the user's win by id. Changes always go to the
//! user's folder: a shipped plugin is copied there the first time it changes. Debug
//! builds change the repository's plugins instead. Plugins load again when their files change
//! (edited by hand or by another copy of the program).

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant, SystemTime};

use gob_devices::edit::{self, NewDevice};
use gob_devices::plugin::{INPUTS, MANIFEST};
use gob_devices::{Catalog, DevicePlugin, Inputs};

pub struct Store {
    /// Folders plugins load from, in order (a later plugin replaces one with the same id).
    pub dirs: Vec<PathBuf>,
    /// Where changes and new plugins go.
    pub write_dir: PathBuf,
    pub catalog: Catalog,
    /// When each plugin's files last changed, as loaded.
    stamps: Vec<(PathBuf, Option<SystemTime>)>,
    checked: Option<Instant>,
    /// Downloads finished when the plugins were last loaded ([`super::download::downloaded`]).
    downloads: u64,
    /// Steps to undo, newest last: each holds the plugins it changed as they were before
    /// ([`Self::undo`]).
    undo: Vec<Vec<Snapshot>>,
    /// Steps undone, newest last, as the plugins were before undoing ([`Self::redo`]).
    redo: Vec<Vec<Snapshot>>,
    /// The newest undo step is the current one: later changes in it join it.
    step_open: bool,
}

/// A plugin's two editable files as they were at one moment.
struct Snapshot {
    dir: PathBuf,
    manifest: String,
    /// `None`: the plugin had no inputs file.
    inputs: Option<String>,
}

impl Snapshot {
    fn take(dir: &Path) -> Option<Self> {
        Some(Self {
            dir: dir.to_path_buf(),
            manifest: std::fs::read_to_string(dir.join(MANIFEST)).ok()?,
            inputs: std::fs::read_to_string(dir.join(INPUTS)).ok(),
        })
    }

    fn restore(&self) -> Result<(), String> {
        write_text(&self.dir.join(MANIFEST), &self.manifest)?;
        let inputs = self.dir.join(INPUTS);
        match &self.inputs {
            Some(text) => write_text(&inputs, text),
            None if inputs.exists() => {
                std::fs::remove_file(&inputs).map_err(|e| format!("{}: {e}", inputs.display()))
            }
            None => Ok(()),
        }
    }
}

/// How often plugins were loaded (see [`loaded`]).
static LOADED: AtomicU64 = AtomicU64::new(0);

/// A number that changes whenever a [`Store`] loads the plugins (at start, after downloads and
/// changes to their files).
pub fn loaded() -> u64 {
    LOADED.load(Ordering::Relaxed)
}

/// How many steps undo keeps.
const UNDO_STEPS: usize = 100;

/// How often the plugin files are checked for changes.
const CHECK_EVERY: Duration = Duration::from_secs(2);

impl Store {
    pub fn new() -> Self {
        let (dirs, write_dir) = folders();
        Self::with(dirs, write_dir)
    }

    /// Plugins from `dirs`, changes into `write_dir`.
    pub fn with(dirs: Vec<PathBuf>, write_dir: PathBuf) -> Self {
        let mut store = Self {
            dirs,
            write_dir,
            catalog: Catalog::default(),
            stamps: Vec::new(),
            checked: None,
            downloads: 0,
            undo: Vec::new(),
            redo: Vec::new(),
            step_open: false,
        };
        store.reload();
        store
    }

    pub fn reload(&mut self) {
        self.downloads = super::download::downloaded();
        self.catalog = Catalog::load(&self.dirs);
        LOADED.fetch_add(1, Ordering::Relaxed);
        for (dir, e) in &self.catalog.errors {
            log::warn!("device plugin {}: {e}", dir.display());
        }
        self.stamps = self
            .catalog
            .plugins
            .iter()
            .map(|p| (p.dir.clone(), stamp(&p.dir)))
            .collect();
    }

    /// Loads the plugins again when one's files changed since (checked every few seconds).
    pub fn reload_if_changed(&mut self) -> bool {
        if self.downloads != super::download::downloaded() {
            self.reload();
            return true;
        }
        if self.checked.is_some_and(|t| t.elapsed() < CHECK_EVERY) {
            return false;
        }
        self.checked = Some(Instant::now());
        let changed = self.stamps.iter().any(|(dir, at)| stamp(dir) != *at);
        if changed {
            log::debug!("device plugins changed, loading them again");
            self.reload();
        }
        changed
    }

    pub fn get(&self, id: &str) -> Option<&DevicePlugin> {
        self.catalog.get(id)
    }

    /// Every brand, sorted.
    pub fn brands(&self) -> Vec<String> {
        let mut brands: Vec<String> = self
            .catalog
            .plugins
            .iter()
            .map(|p| p.manifest.brand.clone())
            .collect();
        brands.sort_by_key(|b| b.to_lowercase());
        brands.dedup();
        brands
    }

    /// Whether plugin `id` changes in place (else a change copies it to the user's folder).
    pub fn is_own(&self, id: &str) -> bool {
        self.get(id)
            .is_some_and(|p| p.dir.starts_with(&self.write_dir))
    }

    /// The folder of plugin `id` that changes go to: a plugin outside the user's folder is
    /// copied there first (same brand/device folders).
    fn editable(&mut self, id: &str) -> Result<PathBuf, String> {
        let plugin = self.get(id).ok_or_else(|| format!("no device {id}"))?;
        let dir = plugin.dir.clone();
        if dir.starts_with(&self.write_dir) {
            return Ok(dir);
        }
        let relative = self
            .dirs
            .iter()
            .find_map(|root| dir.strip_prefix(root).ok())
            .map(Path::to_path_buf)
            .unwrap_or_else(|| PathBuf::from(id));
        let target = self.write_dir.join(relative);
        copy_dir(&dir, &target).map_err(|e| format!("{}: {e}", target.display()))?;
        self.load_plugin(&target)?;
        Ok(target)
    }

    fn load_plugin(&mut self, dir: &Path) -> Result<(), String> {
        let plugin = DevicePlugin::load(dir).map_err(|e| format!("{}: {e}", dir.display()))?;
        self.catalog.add(plugin);
        // Our own change is no reason to load everything again.
        self.stamps.retain(|(d, _)| d != dir);
        self.stamps.push((dir.to_path_buf(), stamp(dir)));
        Ok(())
    }

    /// A new step starts: the next change can be undone on its own (the changes one user
    /// action makes in one frame undo together).
    pub fn begin_step(&mut self) {
        self.step_open = false;
    }

    /// Before a change to the plugin in `dir`: how it is now, unless the open step has it
    /// already.
    fn before(&self, dir: &Path) -> Option<Snapshot> {
        let kept = self.step_open
            && self
                .undo
                .last()
                .is_some_and(|step| step.iter().any(|s| s.dir == dir));
        if kept { None } else { Snapshot::take(dir) }
    }

    /// After a change was written: how the plugin was before joins the open step (or starts
    /// one), and what was undone cannot come back.
    fn changed(&mut self, before: Option<Snapshot>) {
        let Some(before) = before else {
            return;
        };
        match self.undo.last_mut() {
            Some(step) if self.step_open => step.push(before),
            _ => {
                self.undo.push(vec![before]);
                if self.undo.len() > UNDO_STEPS {
                    self.undo.remove(0);
                }
                self.step_open = true;
            }
        }
        self.redo.clear();
    }

    pub fn can_undo(&self) -> bool {
        !self.undo.is_empty()
    }

    pub fn can_redo(&self) -> bool {
        !self.redo.is_empty()
    }

    /// Takes the last change back.
    pub fn undo(&mut self) -> Result<(), String> {
        self.step(true)
    }

    /// Makes the last undone change again.
    pub fn redo(&mut self) -> Result<(), String> {
        self.step(false)
    }

    /// Forgets every step (mapping is done).
    pub fn forget_steps(&mut self) {
        self.undo.clear();
        self.redo.clear();
    }

    /// Undo (`back`) or redo one step. A step that cannot be written stays where it was.
    fn step(&mut self, back: bool) -> Result<(), String> {
        self.step_open = false;
        let from = if back { &mut self.undo } else { &mut self.redo };
        let Some(step) = from.pop() else {
            return Ok(());
        };
        let now: Vec<Snapshot> = step.iter().filter_map(|s| Snapshot::take(&s.dir)).collect();
        for (k, s) in step.iter().enumerate() {
            if let Err(e) = s.restore() {
                // The plugins already written go back as they were: the step stays whole.
                for n in now
                    .iter()
                    .filter(|n| step[..k].iter().any(|s| s.dir == n.dir))
                {
                    let _ = n.restore();
                }
                let from = if back { &mut self.undo } else { &mut self.redo };
                from.push(step);
                return Err(e);
            }
        }
        let to = if back { &mut self.redo } else { &mut self.undo };
        to.push(now);
        // Every changed plugin is loaded again, even when one of them fails to.
        let mut result = Ok(());
        for s in &step {
            if let Err(e) = self.load_plugin(&s.dir)
                && result.is_ok()
            {
                result = Err(e);
            }
        }
        result
    }

    /// Writes plugin `id`'s numbering.
    pub fn save_inputs(&mut self, id: &str, inputs: &Inputs) -> Result<(), String> {
        let dir = self.editable(id)?;
        let path = dir.join(INPUTS);
        // The same numbering again is neither written nor a step.
        if Inputs::load(&path).is_ok_and(|old| old == *inputs) {
            return Ok(());
        }
        let before = self.before(&dir);
        inputs
            .save(&path)
            .map_err(|e| format!("{}: {e}", path.display()))?;
        self.changed(before);
        self.load_plugin(&dir)
    }

    /// Changes plugin `id`'s `device.gob` text with `change`.
    pub fn edit_manifest(
        &mut self,
        id: &str,
        change: impl FnOnce(&str) -> String,
    ) -> Result<(), String> {
        let dir = self.editable(id)?;
        let path = dir.join(MANIFEST);
        let text =
            std::fs::read_to_string(&path).map_err(|e| format!("{}: {e}", path.display()))?;
        let changed = change(&text);
        // A change that would not load is not written.
        toml::from_str::<gob_devices::Manifest>(&changed)
            .map_err(|e| format!("{}: {}", path.display(), e.message()))?;
        if changed == text {
            return Ok(());
        }
        let before = self.before(&dir);
        write_text(&path, &changed)?;
        self.changed(before);
        self.load_plugin(&dir)
    }

    /// Makes a new plugin in `<user folder>/<brand>/<name>/` with `picture` as its only view.
    /// Returns its id.
    pub fn create(
        &mut self,
        brand: &str,
        name: &str,
        picture: &Path,
        device: Option<(u16, &str)>,
    ) -> Result<String, String> {
        let (brand_slug, name_slug) = (edit::slug(brand), edit::slug(name));
        if brand_slug.is_empty() || name_slug.is_empty() {
            return Err("empty brand or name".into());
        }
        let id = format!("{brand_slug}-{name_slug}");
        let dir = self.write_dir.join(&brand_slug).join(&name_slug);
        if dir.join(MANIFEST).exists() || self.get(&id).is_some() {
            return Err(format!("{} exists", dir.display()));
        }
        let extension = picture
            .extension()
            .map(|e| e.to_string_lossy().to_lowercase())
            .unwrap_or_default();
        let image = format!("views/main.{extension}");
        let views = dir.join("views");
        std::fs::create_dir_all(&views).map_err(|e| format!("{}: {e}", views.display()))?;
        std::fs::copy(picture, dir.join(&image))
            .map_err(|e| format!("{}: {e}", picture.display()))?;
        let text = edit::new_manifest(&NewDevice {
            id: &id,
            name,
            brand,
            vid: device.map(|(vid, _)| vid),
            pid: None,
            product: device.map(|(_, product)| product),
            image: &image,
        });
        write_text(&dir.join(MANIFEST), &text)?;
        self.load_plugin(&dir)?;
        Ok(id)
    }

    /// Puts plugin `from`'s controls and inputs on plugin `to` in place of its own: each
    /// control keeps its place relative to the picture (mirrored left to right with `mirror`,
    /// for the other hand's device), on the view with the same id or else the first one.
    pub fn copy_controls(&mut self, from: &str, to: &str, mirror: bool) -> Result<(), String> {
        let source = self.get(from).ok_or_else(|| format!("no device {from}"))?;
        let target = self.get(to).ok_or_else(|| format!("no device {to}"))?;
        let size = |plugin: &DevicePlugin, view: &str| {
            plugin
                .pictures
                .get(view)
                .and_then(|p| p.bounds())
                .map(|[_, _, w, h]| [w, h])
        };
        let first_view = target
            .manifest
            .views
            .first()
            .map(|v| v.id.clone())
            .ok_or("the device has no picture")?;
        let old: Vec<String> = target
            .manifest
            .controls
            .iter()
            .map(|c| c.id.clone())
            .collect();
        let mut controls = Vec::new();
        for c in &source.manifest.controls {
            let view = if target.manifest.views.iter().any(|v| v.id == c.view) {
                c.view.clone()
            } else {
                first_view.clone()
            };
            let ([fw, fh], [tw, th]) = match (size(source, &c.view), size(target, &view)) {
                (Some(f), Some(t)) => (f, t),
                _ => continue,
            };
            let place = |[x, y]: [f32; 2]| {
                let x = x / fw * tw;
                let x = if mirror { tw - x } else { x };
                [x.round(), (y / fh * th).round()]
            };
            let mut side = c.side;
            if mirror {
                side = match side {
                    gob_devices::Side::Left => gob_devices::Side::Right,
                    gob_devices::Side::Right => gob_devices::Side::Left,
                };
            }
            let mut c = c.clone();
            c.view = view;
            c.at = place(c.at);
            c.glyph = c.glyph.map(place);
            c.side = side;
            controls.push(c);
        }
        // Only the inputs of the controls copied (a control whose picture size is unknown stays).
        let mut inputs = source.defaults.clone();
        inputs
            .0
            .retain(|id, _| controls.iter().any(|c| c.id == *id));
        self.edit_manifest(to, |text| {
            let mut text = text.to_string();
            for id in &old {
                text = edit::remove_control(&text, id);
            }
            for c in &controls {
                text = edit::set_control(&text, &c.id, c);
            }
            text
        })?;
        self.save_inputs(to, &inputs)
    }
}

fn write_text(path: &Path, text: &str) -> Result<(), String> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    }
    gob_core::file::write_whole(path, text.as_bytes())
        .map_err(|e| format!("{}: {e}", path.display()))
}

/// (folders to load from, folder changes go to).
pub(super) fn folders() -> (Vec<PathBuf>, PathBuf) {
    let user = crate::settings::data_dir()
        .map(|d| d.join("devices"))
        .unwrap_or_else(|| PathBuf::from("devices"));
    if cfg!(debug_assertions) {
        let repo = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../plugins/devices");
        let repo = repo.canonicalize().unwrap_or(repo);
        return (vec![repo.clone(), user], repo);
    }
    let mut dirs = Vec::new();
    if let Some(shipped) = std::env::current_exe()
        .ok()
        .and_then(|e| e.parent().map(|p| p.join("devices")))
    {
        dirs.push(shipped);
    }
    dirs.push(user.clone());
    (dirs, user)
}

/// When a plugin's control files last changed.
fn stamp(dir: &Path) -> Option<SystemTime> {
    [MANIFEST, INPUTS]
        .iter()
        .filter_map(|f| std::fs::metadata(dir.join(f)).ok()?.modified().ok())
        .max()
}

fn copy_dir(from: &Path, to: &Path) -> std::io::Result<()> {
    std::fs::create_dir_all(to)?;
    for entry in std::fs::read_dir(from)? {
        let entry = entry?;
        let target = to.join(entry.file_name());
        if entry.file_type()?.is_dir() {
            copy_dir(&entry.path(), &target)?;
        } else {
            std::fs::copy(entry.path(), target)?;
        }
    }
    Ok(())
}
