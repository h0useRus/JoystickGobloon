use std::path::{Path, PathBuf};

use eframe::egui::{self, Align, Layout, RichText, Vec2};
use gob_i18n::I18n;

use crate::activation::{Activation, Job};
use crate::apps_view::AppsView;
use crate::devices_view::DevicesView;
use crate::hidhide_view::HidHideView;
use crate::platform::Process;
use crate::profile_view::{LoadedProfile, important_warnings};
use crate::settings::Settings;
use crate::settings_view::{self, Change, SettingsTab};
use crate::style::{self, icon};
use crate::substitute_view::{SubstituteDialog, missing_devices};
use crate::vjoy_view::VJoyView;

const LOGO_PNG: &[u8] = include_bytes!("../../../assets/icon/JoystickGobloon-256.png");

#[derive(Clone, Copy, PartialEq, Eq)]
enum Page {
    Devices,
    Apps,
    VJoy,
    Viewer,
    Calibration,
    Scripts,
    Game,
    Settings,
}

pub struct JoystickGobloonApp {
    i18n: I18n,
    settings: Settings,
    page: Page,
    settings_tab: SettingsTab,
    /// Warnings and errors for the user, shown one at a time as dialogs.
    alerts: Vec<Alert>,
    status: String,
    profile: Option<LoadedProfile>,
    logo: egui::TextureHandle,
    input: gob_input::InputService,
    /// Device plugin loads ([`crate::mapping::plugins_loaded`]) when their extra buttons were
    /// last given to the input service.
    hid_rules_seen: Option<u64>,
    devices_view: DevicesView,
    substitute: Option<SubstituteDialog>,
    wizard: Option<crate::wizard_view::Wizard>,
    /// The Devices page banner started setting up the profile's virtual devices.
    virtual_setup: bool,
    vjoy_view: VJoyView,
    viewer_view: crate::viewer_view::ViewerView,
    /// The input viewer is shown in its own window.
    viewer_window: bool,
    scripts_view: crate::scripts_view::ScriptsView,
    /// When the running profile's script files were last checked for changes.
    scripts_checked: std::time::Instant,
    calibration_view: crate::calibration_view::CalibrationView,
    /// The calibration is shown in its own window.
    calibration_window: bool,
    game_view: crate::game_view::GameView,
    /// The game bindings are shown in their own window.
    game_window: bool,
    /// Saved axis calibrations (also applied in the input service).
    calibrations: gob_input::Calibrations,
    hidhide_view: HidHideView,
    /// The device hiding window is open.
    hidhide_window: bool,
    apps_view: AppsView,
    /// Banner for device access the user still has to grant (Linux).
    device_access: crate::device_access::DeviceAccess,
    system_part: crate::system_part_view::SystemPartView,
    /// The settings' Voice tab: speech model download and microphone test.
    voice_panel: crate::voice::VoicePanel,
    /// The game overlay (Settings, Overlay).
    overlay: crate::overlay::Overlay,
    /// Running profile, if activated.
    /// New releases from GitHub (About page, check on start).
    updater: crate::update::Updater,
    /// A downloaded update waiting for the app to close.
    update: Option<crate::update::Prepared>,
    /// The running profile; shared with the tray menu, which works while the window is hidden.
    activation: Activation,
    /// Active in the last frame: a change made from the tray updates the status bar.
    was_active: bool,
    /// Switching profiles by program: on from Activate until the profile is stopped.
    switching: bool,
    switcher: crate::program_switch::Switcher,
    watcher: crate::program_switch::Watcher,
    /// The program in front, as the watcher last said.
    front: Option<crate::platform::Program>,
    /// The watcher was on last frame: turned on again, its old reading of the front is dropped.
    watching: bool,
    /// Switching started and the watcher has not read the program in front yet: nothing
    /// switches until it has.
    front_stale: bool,
    /// Settings changed on every frame of a drag (the accent picker): saved once this passes.
    settings_save_at: Option<std::time::Instant>,
    /// This program's file name: it never chooses a profile.
    own_exe: String,
    autosave_writer: crate::autosave::Writer,
    /// The program whose profile runs now by switching: (its Applications entry's path, its
    /// name, the profile file); by path, as copies of one program may have profiles of their own.
    switched: Option<(PathBuf, String, String)>,
    /// A profile switch by program handed to the engine, waiting for its result.
    pending_switch: Option<PendingSwitch>,
    /// The program whose start activated the running profile: the profile stops when it and
    /// the programs switched to after it have all ended (Settings > General).
    started_by: Option<StartedBy>,
    /// Processes that do not start a profile (again): one started already, or they ran when
    /// the profile stopped.
    no_start_pids: Vec<Process>,
    /// When [`Self::stop_when_program_ends`] last looked whether the program still runs.
    started_by_checked: std::time::Instant,
    /// The program that ended and stopped the profile, for the status bar.
    ended_program: Option<String>,
    /// The process whose start waits for unsaved changes, said once in the status bar.
    start_waits_told: Option<u32>,
    /// Programs with a profile that ran when the profile was stopped, read off the GUI thread
    /// ([`Self::hold_back_running_programs`]): they join [`Self::no_start_pids`].
    held_back: Option<std::sync::mpsc::Receiver<Vec<Process>>>,
    /// Win+Alt+Z keep alive (Settings > General); `None` if its thread did not start.
    keep_alive: Option<crate::keep_alive::KeepAlive>,
    profile_shortcut: Option<crate::profile_shortcut::ProfileShortcut>,
    /// Activated with unsaved changes while programs have profiles: ask to save first.
    ask_switch_unsaved: bool,
    /// The program (its Applications entry's path) whose waiting switch the user put off (no
    /// question again for it).
    held_dismissed: Option<PathBuf>,
    /// Switching waits for unsaved changes (said once in the status bar).
    switch_paused: bool,
    device_baseline: Option<DeviceBaseline>,
    /// When [`Self::watch_devices`] last looked (it looks twice a second, not every frame).
    devices_checked: std::time::Instant,
    stopped: Option<Stopped>,
    /// Time of the last edit; a running profile restarts once edits settle.
    edited: Option<std::time::Instant>,
    /// Action waiting for the "save changes?" answer.
    pending: Option<Pending>,
    /// Save waiting for "Joystick Gremlin will not open it": the file, then the action to run.
    gremlin_warning: Option<(PathBuf, Option<Pending>)>,
    /// The "don't ask again" switch of that dialog.
    gremlin_dont_ask: bool,
    /// Time of a single click on the device hiding eye, waiting to see if a second one follows.
    cloak_click: Option<f64>,
    /// Memory and CPU the program uses, for the status bar and the overlay.
    usage: crate::usage::UsageMeter,
    /// The box asking for a star on GitHub.
    star: gob_ui::StarPrompt,
    /// Asking whether to switch device hiding to this state.
    cloak_confirm: Option<bool>,
    /// The user already agreed to close without saving.
    allow_close: bool,
    /// The window was minimized last frame ("minimize to tray" acts once per minimize).
    was_minimized: bool,
    show_modes: bool,
    modes_window: crate::modes_view::ModesWindow,
    show_modifiers: bool,
    modifiers_window: crate::modifiers_view::ModifiersWindow,
    /// Sound and speech previews from the editor.
    media: gob_engine::Media,
    leds: crate::leds::Leds,
    tray: Option<crate::tray::Tray>,
    /// The system cannot show a tray icon (a library missing): Settings says so.
    tray_missing: bool,
    /// Voice commands and panels last handed to the activation ([`Self::set_services`]).
    services: gob_engine::Services,
    /// The page shown, whether the window was in the tray and whether the Game and Input viewer
    /// pages had their own windows, last frame ([`Self::release_unseen`]).
    shown: (Page, bool, bool, bool),
    /// In the tray or behind another program: when to look at the memory next, and how much was
    /// left after the last trim (`None` before the first).
    trim: Option<(std::time::Instant, Option<u64>)>,
    /// The window was shown from outside winit (tray, second start): sync it next frame.
    restored: std::sync::Arc<std::sync::atomic::AtomicBool>,
    /// Started at logon with a tray icon: frames left in which the window is hidden again
    /// (eframe shows it after its first frame whatever the viewport said).
    hide_frames: u8,
    /// Main window handle, for showing it from the tray.
    main_window: Option<crate::platform::Window>,
    /// Input changes repaint the window only while it shows live input values.
    live_input: std::sync::Arc<std::sync::atomic::AtomicBool>,
    /// The window was on screen last frame (not in the tray, not minimized).
    was_shown: bool,
    /// The main window was resized or (un)maximized: its settings are saved once it settles.
    window_changed: Option<std::time::Instant>,
    /// Plugin DLLs from `<exe folder>\plugins`, kept loaded while the app runs.
    /// Window title last sent to the viewport.
    title: String,
}

/// A dialog with a title and lines of text; technical details go to the log file.
/// A profile switch by program waiting for the engine (see `switch_done`).
struct PendingSwitch {
    app: crate::settings::AppEntry,
    program: String,
    file: String,
    path: PathBuf,
    previous: Option<PathBuf>,
    previous_mode: Option<String>,
    current: bool,
}

struct Alert {
    title: String,
    lines: Vec<String>,
}

/// The profile's devices when switching by program started (or last switched), to stop the
/// profile when they change.
struct DeviceBaseline {
    /// Ids of every attached controller: a cheap check whether anything changed.
    attached: Vec<String>,
    served: Vec<crate::program_switch::Served>,
    /// The virtual devices as set up then (not whether they are in use).
    virtual_shape: Vec<String>,
    /// What the virtual devices lacked for the profile then.
    virtual_missing: usize,
}

/// A program's profile, opened for it.
struct ProgramProfile {
    path: PathBuf,
    /// Its file name, for the status bar.
    file: String,
    /// It was the open profile already.
    current: bool,
}

/// The program whose start activated the running profile.
struct StartedBy {
    app: crate::settings::AppEntry,
    program: String,
    file: String,
    /// The program that started it and those switched to after it (process, name): the
    /// profile runs while any of them does.
    programs: Vec<(Process, String)>,
}

/// Why the profile stopped while switching by program ("What changed").
struct Stopped {
    devices: Vec<crate::program_switch::DeviceChange>,
    /// The virtual devices no longer have what the profile needs.
    virtual_devices: bool,
}

/// Who opens a profile.
#[derive(Clone, Copy, PartialEq, Eq)]
enum OpenAs {
    /// The user: import warnings are shown, not only logged; a running profile stops.
    User,
    /// Reopened on start: warnings only logged.
    Reopen,
    /// A program of the Applications page came to the front: the running profile keeps
    /// running (with its virtual devices) and errors go to the status bar, not a dialog.
    Program,
}

#[derive(Clone)]
enum Pending {
    Close,
    /// A downloaded update: the app closes and the update takes over.
    Update,
    /// A load-profile action asked for this file; it is activated after loading.
    Load(PathBuf),
    New,
    /// Switching profiles by program starts once the running profile is saved.
    Switching,
    /// A new profile through the wizard (`wizard_view`).
    Wizard,
    Open,
}

impl JoystickGobloonApp {
    /// `instance`: the single-instance wake-up event (another start shows this window);
    /// `None` when several copies may run.
    pub fn new(
        cc: &eframe::CreationContext<'_>,
        instance: Option<crate::platform::InstanceEvent>,
    ) -> Self {
        let settings = Settings::load();
        let lang_dir = std::env::current_exe()
            .ok()
            .and_then(|p| p.parent().map(|d| d.join("lang")));
        let mut i18n = I18n::new(crate::LANGUAGES, lang_dir.as_deref());
        i18n.set_language(&settings.language);
        // The UI language's own text (a Chinese, Korean or added language) decides the fonts.
        style::install_fonts(&cc.egui_ctx, style::has_cjk(&i18n.tr("language-name")));
        style::apply(&cc.egui_ctx, settings.theme, settings.accent);
        style::follow_system_theme(&cc.egui_ctx);
        // Double clicks (curve points, the hide button) follow the system's setting.
        let double_click = crate::platform::double_click_time().as_secs_f64();
        cc.egui_ctx
            .options_mut(|o| o.input_options.max_double_click_delay = double_click);

        let logo =
            eframe::icon_data::from_png_bytes(LOGO_PNG).expect("embedded logo is a valid PNG");
        let logo = cc.egui_ctx.load_texture(
            "logo",
            egui::ColorImage::from_rgba_unmultiplied(
                [logo.width as usize, logo.height as usize],
                &logo.rgba,
            ),
            egui::TextureOptions::LINEAR,
        );

        let status = i18n.tr("status-ready");
        let reopen = match &settings.last_profile {
            Some(path) if settings.reopen_last => Some(path.clone()),
            Some(_) => {
                log::debug!("reopening the last profile is off");
                None
            }
            None => {
                log::debug!("no last profile to reopen");
                None
            }
        };
        let live_input = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(true));
        let main_window = crate::platform::main_window(cc);
        let input = {
            let (ctx, live) = (cc.egui_ctx.clone(), live_input.clone());
            gob_input::InputService::start(move || {
                // `live` is set per frame; the tray check covers the time after hiding.
                if live.load(std::sync::atomic::Ordering::Relaxed)
                    && !main_window.is_some_and(crate::platform::in_tray)
                {
                    ctx.request_repaint();
                }
            })
        };
        let activation = Activation::new(input.handle(), cc.egui_ctx.clone());
        let keep_alive = crate::keep_alive::KeepAlive::start(cc.egui_ctx.clone());
        let profile_shortcut = crate::profile_shortcut::ProfileShortcut::start(
            activation.clone(),
            cc.egui_ctx.clone(),
        );
        let mut app = Self {
            i18n,
            settings,
            page: Page::Devices,
            settings_tab: SettingsTab::default(),
            alerts: Vec::new(),
            status,
            profile: None,
            logo,
            input,
            hid_rules_seen: None,
            devices_view: DevicesView::default(),
            substitute: None,
            wizard: None,
            virtual_setup: false,
            vjoy_view: VJoyView::new(),
            viewer_view: Default::default(),
            viewer_window: false,
            scripts_view: Default::default(),
            scripts_checked: std::time::Instant::now(),
            calibration_view: Default::default(),
            calibration_window: false,
            game_view: Default::default(),
            game_window: false,
            calibrations: Default::default(),
            hidhide_view: HidHideView::new(cc.egui_ctx.clone()),
            hidhide_window: false,
            apps_view: AppsView::new(),
            device_access: crate::device_access::DeviceAccess::new(),
            system_part: crate::system_part_view::SystemPartView::new(),
            voice_panel: Default::default(),
            overlay: crate::overlay::Overlay::new(),
            activation,
            keep_alive,
            profile_shortcut,
            was_active: false,
            switching: false,
            switcher: Default::default(),
            watcher: crate::program_switch::Watcher::start(cc.egui_ctx.clone()),
            front: None,
            watching: false,
            front_stale: false,
            settings_save_at: None,
            started_by: None,
            no_start_pids: Vec::new(),
            started_by_checked: std::time::Instant::now(),
            ended_program: None,
            start_waits_told: None,
            held_back: None,
            own_exe: std::env::current_exe()
                .ok()
                .and_then(|e| e.file_name().map(|n| n.to_string_lossy().into_owned()))
                .unwrap_or_else(|| crate::platform::exe_name().into()),
            ask_switch_unsaved: false,
            autosave_writer: crate::autosave::Writer::start(),
            switched: None,
            pending_switch: None,
            held_dismissed: None,
            switch_paused: false,
            device_baseline: None,
            devices_checked: std::time::Instant::now(),
            stopped: None,
            edited: None,
            pending: None,
            gremlin_warning: None,
            gremlin_dont_ask: false,
            cloak_click: None,
            usage: Default::default(),
            star: gob_ui::StarPrompt::new(
                crate::settings::data_dir().map(std::path::Path::to_path_buf),
            ),
            cloak_confirm: None,
            allow_close: false,
            was_minimized: false,
            show_modes: false,
            modes_window: Default::default(),
            show_modifiers: false,
            modifiers_window: Default::default(),
            title: crate::APP_NAME.into(),
            media: Default::default(),
            leds: Default::default(),
            updater: Default::default(),
            update: None,
            tray: None,
            tray_missing: crate::platform::tray_supported().is_err(),
            services: Default::default(),
            shown: (Page::Devices, false, false, false),
            trim: None,
            restored: Default::default(),
            hide_frames: 0,
            main_window,
            live_input,
            was_shown: true,
            window_changed: None,
        };
        app.update_tray(&cc.egui_ctx);
        app.activation.set_led_defaults(app.settings.led_defaults());
        app.set_services();
        app.calibrations = app.settings.calibrations();
        for ((device, slot), c) in &app.calibrations {
            app.input.set_calibration(device, *slot, Some(*c));
        }
        for (device, ms) in &app.settings.debounce {
            app.input.set_debounce(&device.to_ascii_lowercase(), *ms);
        }
        if let (Some(main_window), Some(instance)) = (app.main_window, instance) {
            let (restored, ctx) = (app.restored.clone(), cc.egui_ctx.clone());
            crate::platform::listen_instance(instance, move || {
                log::debug!("started again: showing the running window");
                restored.store(true, std::sync::atomic::Ordering::Relaxed);
                crate::platform::show_window(main_window);
                ctx.request_repaint();
            });
        }
        // Debug builds: open a page at start for screenshot checks without clicking.
        #[cfg(debug_assertions)]
        match std::env::var("JOYSTICK_GOBLOON_START_PAGE").as_deref() {
            Ok("hidhide") => app.hidhide_window = true,
            Ok("modifiers") => app.show_modifiers = true,
            Ok("modes") => app.show_modes = true,
            Ok("apps") => app.page = Page::Apps,
            Ok("vjoy") => app.page = Page::VJoy,
            Ok("viewer") => app.page = Page::Viewer,
            Ok("calibration") => app.page = Page::Calibration,
            Ok("scripts") => app.page = Page::Scripts,
            Ok("game") => app.page = Page::Game,
            Ok("wizard") => app.wizard = Some(crate::wizard_view::Wizard::new()),
            Ok("switch-unsaved") => app.ask_switch_unsaved = true,
            Ok("switch-stopped") => {
                use crate::program_switch::DeviceChange;
                app.stopped = Some(Stopped {
                    devices: vec![
                        DeviceChange::Disconnected("Right stick".into()),
                        DeviceChange::Replaced("Throttle".into()),
                    ],
                    virtual_devices: true,
                });
            }
            Ok("viewer-window") => {
                app.page = Page::Viewer;
                app.viewer_window = true;
            }
            Ok("settings") => app.page = Page::Settings,
            Ok("general") => {
                app.page = Page::Settings;
                app.settings_tab = SettingsTab::General;
            }
            Ok("about") => {
                app.page = Page::Settings;
                app.settings_tab = SettingsTab::About;
            }
            Ok("lighting") => {
                app.page = Page::Settings;
                app.settings_tab = SettingsTab::Lighting;
            }
            Ok("voice") => {
                app.page = Page::Settings;
                app.settings_tab = SettingsTab::Voice;
            }
            Ok("panels") => {
                app.page = Page::Settings;
                app.settings_tab = SettingsTab::Panels;
            }
            Ok("overlay") => {
                app.page = Page::Settings;
                app.settings_tab = SettingsTab::Overlay;
                app.overlay.calibrating = true;
            }
            _ => {}
        }
        // Started at logon without a (working) tray icon: show the window, minimized, so it
        // can never stay hidden with no way back.
        let at_logon = std::env::args().any(|a| a == crate::tray::autostart::ARG);
        if at_logon && app.tray.is_some() {
            app.hide_frames = 3;
        }
        if at_logon && app.tray.is_none() {
            cc.egui_ctx
                .send_viewport_cmd(egui::ViewportCommand::Visible(true));
            cc.egui_ctx
                .send_viewport_cmd(egui::ViewportCommand::Minimized(true));
        }
        if app.settings.hidhide_whitelist_self {
            match app.apps_view.whitelist_self() {
                Some(Ok(true)) => {
                    log::debug!("added to the HidHide whitelist");
                    app.status = app.i18n.tr("status-whitelisted");
                }
                Some(Err(e)) => {
                    let text = app
                        .i18n
                        .trf("hidhide-whitelist-error", &[("error", e.into())]);
                    app.error(text);
                }
                _ => {}
            }
        }
        crate::update::cleanup();
        crate::autosave::prune(&mut app.settings.autosave);
        if app.settings.check_updates && crate::update::enabled() {
            app.updater
                .check(&cc.egui_ctx, true, app.settings.update_channel);
        }
        if let Some(path) = reopen.filter(|p| {
            let found = p.is_file();
            if !found {
                log::warn!("last profile {} not found", p.display());
                app.status = app.i18n.trf(
                    "status-last-missing",
                    &[("file", p.display().to_string().into())],
                );
            }
            found
        }) {
            app.open_profile(path, OpenAs::Reopen);
            if app.settings.activate_on_start && app.profile.is_some() {
                app.toggle_runner(&cc.egui_ctx);
            }
        }
        // Nothing (re)opened: start with a new profile, so bindings can be added right away.
        if app.profile.is_none() {
            let status = std::mem::take(&mut app.status);
            app.new_profile();
            app.status = status;
        }
        app
    }

    /// Hands voice commands and panels as set to the activation. Switched on or off while a
    /// profile runs: it reloads, so voice-input and send-osc actions follow at once and the
    /// speech model is freed; other changes wait for the next start (a reload releases what
    /// the profile holds down).
    /// Gives the input service the extra buttons of the device plugins (raw HID bits such as a
    /// grip's mode switch), at start and whenever the plugins load again.
    fn set_hid_rules(&mut self) {
        let loaded = crate::mapping::plugins_loaded();
        if !gob_input::reads_hid_buttons() || self.hid_rules_seen == Some(loaded) {
            return;
        }
        self.hid_rules_seen = Some(loaded);
        let rules = gob_devices::catalog::hid_rules(&crate::mapping::plugin_dirs());
        self.input.set_hid_rules(rules);
    }

    fn set_services(&mut self) {
        let services = gob_engine::Services {
            voice: crate::voice::config(&self.settings),
            osc: self.settings.osc_on,
        };
        let switched = (services.voice.is_some(), services.osc)
            != (self.services.voice.is_some(), self.services.osc);
        self.services = services.clone();
        self.activation.set_services(services);
        if switched && self.activation.is_active() {
            self.activation.reload(Job::Edit, false);
        }
    }

    /// Another page came up, or the window went to the tray: what the pages out of sight
    /// loaded lets go of its memory, and loads again when they are shown. Only on the change,
    /// so text that needs a released font loads it once and keeps it. A while after going to
    /// the tray, the memory left unused goes back to the system, and again whenever it grew
    /// there (a profile started from the tray, a speech model loaded after the first trim); once
    /// also when the window stays open but another program (a game) is in front.
    fn release_unseen(&mut self, ctx: &egui::Context) {
        use std::time::Duration;
        /// Long enough for the frames that free the released textures and fonts.
        const TRIM_AFTER: Duration = Duration::from_secs(3);
        /// Switching to another program for a moment keeps everything at hand.
        const TRIM_BEHIND: Duration = Duration::from_secs(20);
        /// How often the memory is looked at then: one frame, a cheap system call.
        const TRIM_EVERY: Duration = Duration::from_secs(30);
        /// Growth since the last trim that trims again.
        const TRIM_GROWTH: u64 = 24 << 20;
        let in_tray = self.main_window.is_some_and(crate::platform::in_tray);
        let now = std::time::Instant::now();
        // Where the system does not tell the window in front, only the tray counts.
        let behind =
            crate::platform::front_window().is_some_and(|w| !crate::platform::own_window(w));
        if behind && !in_tray && self.trim.is_none() {
            self.trim = Some((now + TRIM_BEHIND, None));
        }
        if let Some((at, floor)) = self.trim {
            if !in_tray && !behind {
                self.trim = None;
            } else if !in_tray && floor.is_some() {
                // Trimmed once: the window is still drawn, so what it needs came back, and
                // trimming again and again would only slow the program down.
            } else if now >= at {
                let memory = || crate::platform::usage().map(|u| u.memory);
                let mut after = floor;
                // Where the memory cannot be read, every time.
                let grown = memory().is_none_or(|m| floor.is_none_or(|f| m > f + TRIM_GROWTH));
                if grown {
                    crate::platform::trim_memory();
                    after = memory();
                }
                // Behind another program it is done with either way.
                self.trim = Some((now + TRIM_EVERY, after.or((!in_tray).then_some(0))));
                ctx.request_repaint_after(TRIM_EVERY);
            } else {
                ctx.request_repaint_after(at - now);
            }
        }
        // A detached page's window closing counts too: that page is then out of sight.
        let shown = (self.page, in_tray, self.game_window, self.viewer_window);
        if shown == self.shown {
            return;
        }
        if in_tray && !self.shown.1 {
            self.trim = Some((now + TRIM_AFTER, None));
            ctx.request_repaint_after(TRIM_AFTER);
        }
        self.shown = shown;
        let away = |page: Page, own_window: bool| in_tray || (self.page != page && !own_window);
        // The language list of Settings asked for the Chinese and Korean fonts. Kept while the
        // language, the profile or a device name needs them: those are noted only when they
        // load, so their text would lose its glyphs.
        if away(Page::Settings, false) {
            let keep = style::has_cjk(&self.i18n.tr("language-name"))
                || self.profile.as_ref().is_some_and(|p| {
                    style::has_cjk(&p.file_name())
                        || style::has_cjk(&gob_gremlin::to_string(&p.profile))
                })
                || self
                    .input
                    .devices()
                    .iter()
                    .any(|d| style::has_cjk(&d.info.name));
            style::release_cjk(ctx, keep);
        }
        if away(Page::Game, self.game_window) {
            self.game_view.release_pictures();
        }
        if away(Page::Viewer, self.viewer_window) {
            self.viewer_view.release_pictures();
        }
    }

    /// Creates or drops the tray icon to match the settings.
    fn update_tray(&mut self, ctx: &egui::Context) {
        match (
            self.settings.show_tray,
            self.tray.is_some(),
            self.main_window,
        ) {
            (true, false, Some(main_window)) => {
                let (show, quit) = (self.i18n.tr("tray-show"), self.i18n.tr("tray-quit"));
                let hiding = self.i18n.tr("tray-hiding");
                let restored = self.restored.clone();
                let tray = crate::tray::Tray::new(
                    ctx,
                    main_window,
                    restored,
                    self.activation.clone(),
                    crate::APP_NAME,
                    &show,
                    &hiding,
                    &quit,
                );
                match tray {
                    Ok(t) => {
                        log::debug!("tray icon shown");
                        self.tray = Some(t);
                    }
                    Err(e) => log::error!("tray icon: {e}"),
                }
            }
            (true, false, None) => log::error!("tray icon: no window handle"),
            (false, true, _) => self.tray = None,
            _ => {}
        }
    }

    /// Logs an error and shows it to the user.
    fn error(&mut self, text: String) {
        log::error!("{text}");
        self.alerts.push(Alert {
            title: self.i18n.tr("alert-error"),
            lines: vec![text],
        });
    }

    /// `interactive`: opened by the user, so import warnings are shown, not only logged.
    /// Opens a profile file; `false` when it could not be read.
    fn open_profile(&mut self, path: PathBuf, how: OpenAs) -> bool {
        // A program's profile runs as saved; its unsaved copy reopens when the user opens it.
        if let Some(entry) = crate::autosave::find(&self.settings.autosave, &path)
            .filter(|_| how != OpenAs::Program)
            .cloned()
        {
            match gob_gremlin::load(&entry.file) {
                Ok(profile) => {
                    self.restore(profile, entry);
                    return true;
                }
                Err(e) => log::error!("autosave {}: {e}", entry.file.display()),
            }
            if entry.origin.is_none() {
                return false;
            }
        }
        match gob_gremlin::load(&path) {
            Ok(profile) => {
                let report = gob_gremlin::report(&profile);
                log::info!("loaded {}: {report}", path.display());
                for w in &report.warnings {
                    log::warn!("{}: {w}", path.display());
                }
                let loaded = LoadedProfile::new(profile, Some(path.clone()));
                self.status = self
                    .i18n
                    .trf("status-loaded", &[("file", loaded.file_name().into())]);
                let lines = important_warnings(&self.i18n, &report);
                if how == OpenAs::User && !lines.is_empty() {
                    self.alerts.push(Alert {
                        title: self
                            .i18n
                            .trf("alert-import", &[("file", loaded.file_name().into())]),
                        lines,
                    });
                }
                self.drop_autosave(false);
                style::note_text(&gob_gremlin::to_string(&loaded.profile));
                style::note_text(&loaded.file_name());
                self.profile = Some(loaded);
                if how != OpenAs::Program {
                    self.activation.stop();
                    self.activation.set_start_mode(None);
                }
                self.devices_view.reset_mode();
                self.settings.last_profile = Some(path);
                self.settings.save();
                true
            }
            Err(e) => {
                log::error!("loading {}: {e}", path.display());
                if how != OpenAs::Program {
                    let text = match e {
                        gob_gremlin::Error::GremlinEx(_) => self.i18n.tr("import-gremlin-ex"),
                        e => self
                            .i18n
                            .trf("import-error", &[("error", e.to_string().into())]),
                    };
                    self.error(text);
                }
                false
            }
        }
    }

    /// Switching profiles by program, every frame: follows the program in front while a
    /// profile runs. Unsaved changes pause it; the program in front then counts once they are
    /// saved or discarded.
    fn switch_by_program(&mut self, ctx: &egui::Context) {
        let any_profile = self.apps_view.apps().iter().any(|a| a.profile.is_some());
        let active = self.activation.is_active();
        let wanted = self.switching && active && any_profile;
        // With no profile active, the program in front may start one.
        let may_start = self.settings.program_starts_profile && !active && any_profile;
        let watch = wanted || may_start;
        if watch && !self.watching {
            // What it read before it was off is old: nothing counts until it reads again.
            let _ = self.watcher.changed();
            self.watcher.refresh();
            self.front_stale = true;
        }
        self.watching = watch;
        self.watcher.set_enabled(watch);
        // Not in the frame the profile stopped: `logic` first holds back what runs then.
        let may_start = may_start && !self.was_active;
        if wanted || may_start {
            self.watcher.set_programs(self.apps_view.apps());
            // Any of its windows (detached pages too) in front is Joystick Gobloon itself.
            let focused = ctx.input(|i| i.raw.viewports.values().any(|v| v.focused == Some(true)));
            self.watcher.set_own_focused(focused);
        }
        if let Some(front) = self.watcher.changed() {
            self.front = front;
            self.front_stale = false;
            self.switcher.front_changed();
        }
        self.stop_when_program_ends(ctx);
        self.take_held_back();
        if may_start {
            self.start_by_program();
        }
        if !wanted {
            self.switch_paused = false;
            self.switched = None;
            return;
        }
        if self.front_stale {
            return;
        }
        let dirty = self.profile.as_ref().is_some_and(|p| p.dirty);
        if dirty != self.switch_paused {
            self.switch_paused = dirty;
            if dirty {
                self.status = self.i18n.tr("status-switch-paused");
            }
        }
        if dirty || self.pending_switch.is_some() {
            return;
        }
        let Some(app) = self
            .switcher
            .due(self.front.as_ref(), self.apps_view.apps(), &self.own_exe)
            .cloned()
        else {
            return;
        };
        let Some(path) = app.profile.clone() else {
            return;
        };
        // Nothing readable in front (the desktop): the "any other program" entry chose.
        let program = self
            .front
            .as_ref()
            .map_or_else(|| self.i18n.tr("apps-other"), |p| p.name.clone());
        let previous = self.profile.as_ref().and_then(|p| p.path.clone());
        let previous_mode = self.activation.start_mode();
        let Some(ProgramProfile {
            path,
            file,
            current,
        }) = self.open_program_profile(&app, &path, &program, "status-switch-failed")
        else {
            self.switcher.failed(&app);
            return;
        };
        self.activation.reload(Job::Switch, true);
        self.pending_switch = Some(PendingSwitch {
            app,
            program,
            file,
            path,
            previous,
            previous_mode,
            current,
        });
    }

    /// Opens `app`'s profile (`path`) for `program`, unless it is the open one, and readies the
    /// activation for it in the app's mode. `None` when it does not load, said in the status
    /// bar with `failed` (a text with `program` and `file`).
    fn open_program_profile(
        &mut self,
        app: &crate::settings::AppEntry,
        path: &Path,
        program: &str,
        failed: &str,
    ) -> Option<ProgramProfile> {
        let file = path.file_name().map_or_else(
            || path.display().to_string(),
            |n| n.to_string_lossy().into_owned(),
        );
        let current = self.profile.as_ref().and_then(|p| p.path.as_deref()) == Some(path);
        if !current && !self.open_profile(path.to_path_buf(), OpenAs::Program) {
            self.status = self.i18n.trf(
                failed,
                &[
                    ("program", program.to_string().into()),
                    ("file", file.into()),
                ],
            );
            return None;
        }
        self.activation.set_start_mode(app.mode.clone());
        self.sync_activation();
        // The vJoy tester must not hold a device the profile needs.
        self.vjoy_view.release();
        Some(ProgramProfile {
            path: path.to_path_buf(),
            file,
            current,
        })
    }

    /// No profile runs and a program with a profile is in front (it started): its profile
    /// opens and runs in its starting mode, until the program ends.
    fn start_by_program(&mut self) {
        let Some(front) = self.front.clone() else {
            return;
        };
        if self.front_stale || self.pending.is_some() || self.is_held_back(front.pid) {
            return;
        }
        let Some(app) =
            crate::program_switch::starter(&front, self.apps_view.apps(), &self.own_exe).cloned()
        else {
            return;
        };
        let Some(path) = app.profile.clone() else {
            return;
        };
        let (pid, program) = (front.pid, front.name);
        // Opening the program's profile would close the unsaved changes: wait for them.
        if self.profile.as_ref().is_some_and(|p| p.dirty) {
            if self.start_waits_told != Some(pid) {
                self.start_waits_told = Some(pid);
                self.status = self.i18n.trf(
                    "status-program-start-unsaved",
                    &[("program", program.into())],
                );
            }
            return;
        }
        // The watcher reads the program in front once a second: it may have ended meanwhile
        // (it just stopped the profile it started).
        if !crate::platform::process_running(pid) {
            return;
        }
        // Once per process: a failed start or a stop by hand is not tried again.
        let process = Process::of(pid);
        self.no_start_pids.push(process);
        let Some(ProgramProfile { path, file, .. }) =
            self.open_program_profile(&app, &path, &program, "status-program-start-failed")
        else {
            return;
        };
        log::info!(
            "{program} started (pid {pid}): activating {}",
            path.display()
        );
        self.started_by = Some(StartedBy {
            app,
            programs: vec![(process, program.clone())],
            program,
            file,
        });
        self.activation.start(Job::Program);
    }

    /// The programs that started the running profile (the one that started it and those
    /// switched to after it) have all ended: the profile stops. Looks once a second (also while
    /// the window is in the tray). Turning the setting off keeps the profile running.
    fn stop_when_program_ends(&mut self, ctx: &egui::Context) {
        if !self.settings.program_starts_profile {
            self.started_by = None;
        }
        let Some(started) = &mut self.started_by else {
            return;
        };
        let second = std::time::Duration::from_secs(1);
        ctx.request_repaint_after(second);
        if self.started_by_checked.elapsed() < second {
            return;
        }
        self.started_by_checked = std::time::Instant::now();
        let mut ended = None;
        started.programs.retain(|(process, name)| {
            let running = process.running();
            if !running {
                ended = Some((process.pid, name.clone()));
            }
            running
        });
        let Some((pid, program)) = ended.filter(|_| started.programs.is_empty()) else {
            return;
        };
        log::info!("{program} ended (pid {pid}): profile stopped");
        self.ended_program = Some(program);
        // The stop itself (and what it resets) follows in `logic`, as for a stop by hand.
        self.activation.stop();
    }

    /// The profile stopped. By hand (or its devices changed): the programs with a profile
    /// running now do not start it again until they are started anew. Because its programs
    /// ended: nothing more is held back, so another game running may start its own.
    fn hold_back_running_programs(&mut self) {
        let started = self.started_by.take();
        self.no_start_pids.retain(Process::running);
        if self.ended_program.is_some() {
            return;
        }
        let mut held: Vec<Process> = self.front.iter().map(|p| Process::of(p.pid)).collect();
        held.extend(
            started
                .iter()
                .flat_map(|s| s.programs.iter().map(|(process, _)| *process)),
        );
        for process in held {
            if !self.no_start_pids.contains(&process) {
                self.no_start_pids.push(process);
            }
        }
        // The other running programs: listing them may take a while, so off this thread. Not
        // needed while no program may start a profile.
        let starts = self.settings.program_starts_profile
            && self
                .apps_view
                .apps()
                .iter()
                .any(|a| !a.is_other() && a.profile.is_some());
        if !starts {
            self.held_back = None;
            return;
        }
        let apps = self.apps_view.apps().to_vec();
        let own = self.own_exe.clone();
        let (tx, rx) = std::sync::mpsc::channel();
        self.held_back = Some(rx);
        let spawned = std::thread::Builder::new()
            .name("held-back-programs".into())
            .spawn(move || {
                let pids = crate::platform::running_programs()
                    .into_iter()
                    .chain(crate::platform::hidden_programs())
                    .filter(|p| crate::program_switch::starter(p, &apps, &own).is_some())
                    .map(|p| Process::of(p.pid))
                    .collect();
                let _ = tx.send(pids);
            });
        if let Err(e) = spawned {
            log::warn!("listing the running programs after a stop: {e}");
            self.held_back = None;
        }
    }

    /// Whether process `pid` may not start a profile ([`Self::no_start_pids`]); an ended
    /// process held back leaves the list, so a later one given its id is not held back.
    fn is_held_back(&mut self, pid: u32) -> bool {
        let Some(at) = self.no_start_pids.iter().position(|p| p.pid == pid) else {
            return false;
        };
        if self.no_start_pids[at].is(pid) {
            return true;
        }
        self.no_start_pids.remove(at);
        false
    }

    /// The programs [`Self::hold_back_running_programs`] listed, once they are in.
    fn take_held_back(&mut self) {
        let Some(rx) = &self.held_back else {
            return;
        };
        match rx.try_recv() {
            Ok(processes) => {
                for process in processes {
                    if !self.no_start_pids.contains(&process) {
                        self.no_start_pids.push(process);
                    }
                }
                self.held_back = None;
            }
            Err(std::sync::mpsc::TryRecvError::Empty) => {}
            Err(std::sync::mpsc::TryRecvError::Disconnected) => self.held_back = None,
        }
    }

    /// The engine took the profile of the program in front, or kept the old one.
    fn switch_done(&mut self, result: Result<(), String>) {
        let Some(PendingSwitch {
            app,
            program,
            file,
            path,
            previous,
            previous_mode,
            current,
        }) = self.pending_switch.take()
        else {
            return;
        };
        match result {
            Ok(()) => {
                // A profile a program started runs on while the program switched to does
                // too: it stops once all of them have ended.
                if let Some(started) = &mut self.started_by
                    && !app.is_other()
                    && let Some(front) = &self.front
                    && crate::settings::program_key(&front.name) == app.key()
                    && !started.programs.iter().any(|(p, _)| p.is(front.pid))
                {
                    started
                        .programs
                        .push((Process::of(front.pid), program.clone()));
                }
                self.switcher.applied(&app);
                self.switched = Some((app.path.clone(), program.clone(), file.clone()));
                self.held_dismissed = None;
                self.device_baseline = self.device_snapshot();
                log::info!("{program} in front: {} runs", path.display());
                self.status = self.i18n.trf(
                    "status-switched",
                    &[("program", program.into()), ("file", file.into())],
                );
            }
            // Stopped (or another profile opened) while the engine took it: nothing to undo.
            Err(e) if !self.activation.is_active() => {
                log::info!(
                    "{program} in front: {}: stopped meanwhile ({e})",
                    path.display()
                );
            }
            Err(e) => {
                log::error!("{program} in front: {}: {e}", path.display());
                // The engine keeps the old profile: the window shows it again too.
                self.switcher.failed(&app);
                self.activation.set_start_mode(previous_mode);
                if !current && let Some(previous) = previous {
                    self.open_profile(previous, OpenAs::Program);
                }
                self.sync_activation();
                self.status = self.i18n.trf(
                    "status-switch-failed",
                    &[("program", program.into()), ("file", file.into())],
                );
            }
        }
    }

    /// Results of starts and reloads the activation thread finished.
    fn activation_done(&mut self) {
        while let Some(done) = self.activation.take_done() {
            match (done.job, done.result) {
                (Job::Switch, result) => self.switch_done(result),
                (Job::Program, Ok(())) => {
                    if let Some(s) = &self.started_by {
                        self.status = self.i18n.trf(
                            "status-program-started",
                            &[
                                ("program", s.program.clone().into()),
                                ("file", s.file.clone().into()),
                            ],
                        );
                    }
                }
                (Job::Program, Err(e)) => {
                    self.started_by = None;
                    log::error!("starting the profile of a program: {e}");
                    let text = self.i18n.trf("activate-error", &[("error", e.into())]);
                    self.error(text);
                }
                (_, Ok(())) => self.status = self.i18n.tr("status-active"),
                // A reload that failed because the profile was stopped meanwhile.
                (Job::Edit, Err(_)) if !self.activation.is_active() => {}
                (_, Err(e)) => {
                    let text = self.i18n.trf("activate-error", &[("error", e.into())]);
                    self.error(text);
                }
            }
        }
    }

    /// What the virtual devices lack for the profile (changes the set-up banner would make).
    fn virtual_changes(&mut self) -> Vec<gob_virtual::Change> {
        let Some(p) = &self.profile else {
            return Vec::new();
        };
        let wanted = crate::virtual_setup::wanted(&p.profile);
        if wanted.is_empty() {
            return Vec::new();
        }
        let Some(caps) = self.vjoy_view.capabilities() else {
            return Vec::new();
        };
        let devices = self.vjoy_view.device_list();
        let (_, pads) = self.vjoy_view.gamepad_list();
        crate::virtual_setup::changes(&wanted, &devices, self.vjoy_view.configs(), &pads, &caps)
    }

    /// The virtual devices' setup (ids, axes, buttons, hats, names; gamepads), without their
    /// state: a program taking one in use is no change.
    fn virtual_shape(&mut self) -> Vec<String> {
        let mut shape: Vec<String> = self
            .vjoy_view
            .device_list()
            .iter()
            .map(|d| {
                format!(
                    "joystick {} {:?} {} {} {} {:?}",
                    d.id, d.axes, d.buttons, d.cont_hats, d.disc_hats, d.name
                )
            })
            .collect();
        let (_, pads) = self.vjoy_view.gamepad_list();
        shape.extend(pads.iter().map(|p| format!("gamepad {}", p.id)));
        shape
    }

    /// `None` until the input thread has looked for devices once: the controllers it has not
    /// found yet would count as connected later and stop the profile.
    fn device_snapshot(&mut self) -> Option<DeviceBaseline> {
        if !self.input.scanned() {
            return None;
        }
        let devices = self.input.devices();
        let served = crate::program_switch::served(&self.profile.as_ref()?.profile, &devices);
        Some(DeviceBaseline {
            attached: attached_ids(&devices),
            served,
            virtual_shape: self.virtual_shape(),
            virtual_missing: self.virtual_changes().len(),
        })
    }

    /// While switching by program, a change to the profile's controllers or to the virtual
    /// devices it needs stops the profile and says what changed.
    fn watch_devices(&mut self) {
        if !(self.switching && self.activation.is_active())
            || self.devices_checked.elapsed() < std::time::Duration::from_millis(500)
        {
            return;
        }
        self.devices_checked = std::time::Instant::now();
        let Some(base) = &self.device_baseline else {
            // Started before the first look for devices: the baseline is taken once it is done.
            self.device_baseline = self.device_snapshot();
            return;
        };
        let devices = self.input.devices();
        let attached = attached_ids(&devices);
        let base_attached = attached == base.attached;
        let base_missing = base.virtual_missing;
        let base_shape = base.virtual_shape.clone();
        let shape = self.virtual_shape();
        if base_attached && shape == base_shape {
            return;
        }
        let virtual_missing = self.virtual_changes().len();
        let Some(p) = &self.profile else {
            return;
        };
        let served = crate::program_switch::served(&p.profile, &devices);
        let Some(base) = &mut self.device_baseline else {
            return;
        };
        let changes = crate::program_switch::device_changes(&base.served, &served);
        let virtual_devices = virtual_missing > base_missing;
        if changes.is_empty() && !virtual_devices {
            // Another controller came or went: nothing of the profile's.
            base.attached = attached;
            base.virtual_shape = shape;
            base.virtual_missing = virtual_missing;
            return;
        }
        log::warn!(
            "the devices of the running profile changed ({changes:?}, virtual devices {}): stopped",
            if virtual_devices { "short" } else { "fine" }
        );
        self.activation.stop();
        self.switching = false;
        self.was_active = false;
        // As for a stop by hand: the game that started it must not start it again at once.
        self.ended_program = None;
        self.hold_back_running_programs();
        self.device_baseline = None;
        self.status = self.i18n.tr("status-switch-stopped");
        self.stopped = Some(Stopped {
            devices: changes,
            virtual_devices,
        });
    }

    /// Questions of switching by program: activated with unsaved changes, a switch waiting for
    /// them, the profile stopped by a device change.
    fn switch_dialogs(&mut self, ctx: &egui::Context) {
        let file = self
            .profile
            .as_ref()
            .map(|p| p.file_name())
            .unwrap_or_default();
        if self.stopped.is_some() {
            self.stopped_dialog(ctx, file);
        } else if self.ask_switch_unsaved {
            let mut choice = None;
            style::modal(ctx, "switch-unsaved").show(ctx, |ui| {
                ui.set_width(440.0);
                let title = self.i18n.tr("switch-unsaved-title");
                style::dialog_title(ui, Some((icon::SWAP, None)), &title);
                ui.label(
                    self.i18n
                        .trf("switch-unsaved-text", &[("file", file.into())]),
                );
                let save = format!("{}  {}", icon::FLOPPY_DISK, self.i18n.tr("switch-save"));
                let buttons = [
                    style::DialogButton::primary(save),
                    style::DialogButton::secondary(self.i18n.tr("switch-without")),
                ];
                choice = style::dialog_buttons(ui, &buttons);
            });
            match choice {
                Some(0) => {
                    self.ask_switch_unsaved = false;
                    // Saving may first ask about the Joystick Gremlin format; it starts
                    // switching itself then.
                    if self.save_then(Some(Pending::Switching)) {
                        self.start_switching();
                    }
                }
                Some(_) => self.ask_switch_unsaved = false,
                None => {}
            }
        } else if let Some(app) = self.held_switch() {
            let program = self
                .front
                .as_ref()
                .map(|p| p.name.clone())
                .unwrap_or_default();
            let mut choice = None;
            style::modal(ctx, "switch-held").show(ctx, |ui| {
                ui.set_width(440.0);
                let title = self.i18n.tr("switch-held-title");
                style::dialog_title(ui, Some((icon::PAUSE, None)), &title);
                ui.label(self.i18n.trf(
                    "switch-held-text",
                    &[("program", program.into()), ("file", file.into())],
                ));
                let save = format!(
                    "{}  {}",
                    icon::FLOPPY_DISK,
                    self.i18n.tr("switch-save-continue")
                );
                let buttons = [
                    style::DialogButton::primary(save),
                    style::DialogButton::secondary(self.i18n.tr("switch-stop")),
                    style::DialogButton::secondary(self.i18n.tr("cancel")),
                ];
                choice = style::dialog_buttons(ui, &buttons);
            });
            match choice {
                // Saved: the switch follows in the next frame.
                Some(0) => {
                    self.save();
                }
                Some(1) => {
                    self.switching = false;
                    self.status = self.i18n.tr("status-switch-off");
                }
                Some(_) => self.held_dismissed = Some(app.path.clone()),
                None => {}
            }
        }
    }

    /// The program whose profile waits for unsaved changes, unless the user put it off.
    fn held_switch(&self) -> Option<crate::settings::AppEntry> {
        if !(self.switching && self.activation.is_active())
            || self.front_stale
            || !self.profile.as_ref().is_some_and(|p| p.dirty)
        {
            return None;
        }
        self.switcher
            .due(self.front.as_ref(), self.apps_view.apps(), &self.own_exe)
            .filter(|a| self.held_dismissed.as_ref() != Some(&a.path))
            .cloned()
    }

    /// Turns switching by program on for the running profile.
    fn start_switching(&mut self) {
        self.switching = true;
        self.switcher.reset();
        self.held_dismissed = None;
        // The watcher reads the program in front off this thread, within a second: until
        // then nothing switches. A reading from before does not count.
        let _ = self.watcher.changed();
        self.watcher.refresh();
        self.front_stale = true;
        self.device_baseline = self.device_snapshot();
    }

    /// "What changed": the profile stopped because its devices changed.
    fn stopped_dialog(&mut self, ctx: &egui::Context, file: String) {
        use crate::program_switch::DeviceChange;
        let Some(stopped) = &self.stopped else {
            return;
        };
        let mut lines: Vec<String> = stopped
            .devices
            .iter()
            .map(|c| match c {
                DeviceChange::Disconnected(d) => self.i18n.trf(
                    "switch-device-disconnected",
                    &[("device", d.clone().into())],
                ),
                DeviceChange::Connected(d) => self
                    .i18n
                    .trf("switch-device-connected", &[("device", d.clone().into())]),
                DeviceChange::Replaced(d) => self
                    .i18n
                    .trf("switch-device-replaced", &[("device", d.clone().into())]),
            })
            .collect();
        if stopped.virtual_devices {
            lines.push(self.i18n.tr("switch-virtual-changed"));
        }
        let can_map = stopped
            .devices
            .iter()
            .any(|c| !matches!(c, DeviceChange::Connected(_)));
        let can_setup = stopped.virtual_devices;
        let (mut map, mut setup, mut choice) = (false, false, None);
        style::modal(ctx, "switch-stopped").show(ctx, |ui| {
            ui.set_width(460.0);
            let title = self.i18n.tr("switch-stopped-title");
            style::dialog_title(ui, Some((icon::STOP, None)), &title);
            ui.label(
                self.i18n
                    .trf("switch-stopped-text", &[("file", file.into())]),
            );
            for line in &lines {
                ui.label(format!("•  {line}"));
            }
            ui.horizontal(|ui| {
                if can_map {
                    let text = format!("{}  {}", icon::SWAP, self.i18n.tr("subst-title"));
                    map = ui.button(text).clicked();
                }
                if can_setup {
                    let text = format!("{}  {}", icon::WRENCH, self.i18n.tr("virtual-setup"));
                    setup = ui.button(text).clicked();
                }
            });
            let activate = format!("{}  {}", icon::PLAY, self.i18n.tr("switch-activate"));
            let buttons = [
                style::DialogButton::primary(activate),
                style::DialogButton::secondary(self.i18n.tr("cancel")),
            ];
            choice = style::dialog_buttons(ui, &buttons);
        });
        if map {
            self.stopped = None;
            if let Some(p) = &self.profile {
                self.substitute = Some(SubstituteDialog::new(&p.profile, &self.input.devices()));
            }
        } else if setup {
            if let Some(s) = &mut self.stopped {
                s.virtual_devices = false;
            }
            let changes = self.virtual_changes();
            if !changes.is_empty() {
                self.virtual_setup = true;
                self.vjoy_view.apply(changes);
            }
        } else {
            match choice {
                Some(0) => {
                    self.stopped = None;
                    self.toggle_runner(ctx);
                }
                Some(_) => self.stopped = None,
                None => {}
            }
        }
    }

    /// Opens the copy of a profile's unsaved changes (after a crash), still unsaved.
    fn restore(&mut self, profile: gob_core::Profile, entry: crate::autosave::Entry) {
        log::info!(
            "restored unsaved changes from {} (profile {})",
            entry.file.display(),
            entry
                .origin
                .as_ref()
                .map_or_else(|| "new".into(), |p| p.display().to_string())
        );
        let mut loaded = LoadedProfile::new(profile, entry.origin.clone());
        loaded.dirty = true;
        loaded.autosave = Some(entry.file.clone());
        self.status = self
            .i18n
            .trf("status-restored", &[("file", loaded.file_name().into())]);
        self.drop_autosave(false);
        style::note_text(&gob_gremlin::to_string(&loaded.profile));
        style::note_text(&loaded.file_name());
        self.profile = Some(loaded);
        self.activation.stop();
        self.activation.set_start_mode(None);
        self.devices_view.reset_mode();
        self.settings.last_profile = Some(entry.origin.unwrap_or(entry.file));
        self.settings.save();
    }

    /// Writes the copy of the unsaved changes a moment after the last edit.
    fn autosave_tick(&mut self, ctx: &egui::Context) {
        let Some(loaded) = &mut self.profile else {
            return;
        };
        let Some(edited) = loaded.autosave_after.filter(|_| loaded.dirty) else {
            return;
        };
        if edited.elapsed() < crate::autosave::DELAY {
            ctx.request_repaint_after(crate::autosave::DELAY - edited.elapsed());
            return;
        }
        loaded.autosave_after = None;
        let file = match &loaded.autosave {
            Some(file) => file.clone(),
            None => {
                let Some(dir) = crate::autosave::dir() else {
                    return;
                };
                let file = crate::autosave::next_file(&dir, &self.settings.autosave);
                loaded.autosave = Some(file.clone());
                file
            }
        };
        self.autosave_writer.write(file.clone(), &loaded.profile);
        let entry = crate::autosave::Entry {
            file: file.clone(),
            origin: loaded.path.clone(),
        };
        let mut changed = false;
        if !self.settings.autosave.contains(&entry) {
            self.settings.autosave.retain(|e| e.file != file);
            self.settings.autosave.push(entry);
            changed = true;
        }
        // A new profile reopens from its copy.
        if loaded.path.is_none() && self.settings.last_profile.as_ref() != Some(&file) {
            self.settings.last_profile = Some(file);
            changed = true;
        }
        if changed {
            self.settings.save();
        }
    }

    /// Removes the copy of the current profile's unsaved changes. `all`: they were saved or
    /// discarded, which makes every copy of that profile old (also one left by a crash);
    /// otherwise (another profile opens in its place) only its own.
    fn drop_autosave(&mut self, all: bool) {
        let Some(loaded) = &mut self.profile else {
            return;
        };
        loaded.autosave_after = None;
        let file = loaded.autosave.clone();
        let origin = loaded.path.clone().filter(|_| all);
        if file.is_none() && origin.is_none() {
            return;
        }
        let gone = crate::autosave::take(
            &mut self.settings.autosave,
            file.as_deref(),
            origin.as_deref(),
        );
        if gone.is_empty() {
            return;
        }
        let last = self
            .settings
            .last_profile
            .as_ref()
            .is_some_and(|l| gone.contains(l));
        if last {
            self.settings.last_profile = None;
        }
        for file in gone {
            self.autosave_writer.remove(file);
        }
        self.settings.save();
    }

    /// File dialog for profiles, starting in `dir`, else where the last one was opened or
    /// saved, else in the documents folder.
    fn profile_dialog(&self, dir: Option<&Path>) -> rfd::FileDialog {
        let dialog =
            rfd::FileDialog::new().add_filter(self.i18n.tr("file-filter-gremlin"), &["xml"]);
        let dir = dir
            .map(Path::to_path_buf)
            .or_else(|| self.settings.profile_dir.clone().filter(|d| d.is_dir()))
            .or_else(crate::platform::documents_dir);
        match dir {
            Some(dir) => dialog.set_directory(dir),
            None => dialog,
        }
    }

    /// Remembers the folder of a profile picked in a file dialog.
    fn remember_profile_dir(&mut self, path: &Path) {
        self.settings.profile_dir = path.parent().map(Path::to_path_buf);
        self.settings.save();
    }

    fn import_dialog(&mut self) {
        if let Some(path) = self.profile_dialog(None).pick_file() {
            self.remember_profile_dir(&path);
            self.open_profile(path, OpenAs::User);
        }
    }

    /// Saves to the current file, asking for one when the profile is new.
    fn save(&mut self) -> bool {
        self.save_then(None)
    }

    /// [`Self::save`], then `after` once saved. Returns `false` when not saved now (cancelled,
    /// failed, or waiting for the Joystick Gremlin question, which runs `after` itself).
    fn save_then(&mut self, after: Option<Pending>) -> bool {
        match self.profile.as_ref().and_then(|p| p.path.clone()) {
            Some(path) => self.save_checked(path, after),
            None => self.save_as_then(after),
        }
    }

    /// Saves, unless that makes a file Joystick Gremlin opens one it cannot: then asks first.
    fn save_checked(&mut self, path: PathBuf, after: Option<Pending>) -> bool {
        self.store_virtual_devices();
        let ask = self.settings.warn_gremlin_format
            && self
                .profile
                .as_ref()
                .is_some_and(|p| p.gremlin_file && p.profile.needs_own_format());
        if ask {
            self.gremlin_dont_ask = false;
            self.gremlin_warning = Some((path, after));
            return false;
        }
        self.save_to(path)
    }

    /// Puts the virtual devices the profile writes to, as set up here, into the profile.
    fn store_virtual_devices(&mut self) {
        let devices = self.vjoy_view.device_list();
        let Some(loaded) = &mut self.profile else {
            return;
        };
        let configs = self.vjoy_view.configs();
        let taken = crate::virtual_setup::capture(&loaded.profile, &devices, configs);
        if taken != loaded.profile.virtual_devices {
            loaded.profile.set_virtual_devices(taken);
        }
    }

    /// Banner when the profile's virtual devices are missing here or smaller than stored or
    /// than its outputs need, with
    /// a button that sets them up.
    fn virtual_devices_banner(&mut self, ui: &mut egui::Ui) {
        let Some(p) = &self.profile else { return };
        let wanted = crate::virtual_setup::wanted(&p.profile);
        if wanted.is_empty() {
            return;
        }
        let Some(caps) = self.vjoy_view.capabilities() else {
            return;
        };
        let devices = self.vjoy_view.device_list();
        let (_, pads) = self.vjoy_view.gamepad_list();
        let changes = crate::virtual_setup::changes(
            &wanted,
            &devices,
            self.vjoy_view.configs(),
            &pads,
            &caps,
        );
        if changes.is_empty() {
            return;
        }
        let names: Vec<String> = changes
            .iter()
            .filter_map(|c| match c {
                gob_virtual::Change::Set(c) => Some(match &c.name {
                    Some(name) if caps.custom_names => name.clone(),
                    _ if caps.custom_names => gob_virtual::DeviceConfig::default_name(c.id),
                    _ => self.i18n.trf("vjoy-device-n", &[("n", c.id.into())]),
                }),
                gob_virtual::Change::AddGamepad(id) => {
                    Some(self.i18n.trf("gamepad-n", &[("n", (*id).into())]))
                }
                _ => None,
            })
            .collect();
        let busy = self.vjoy_view.busy();
        let active = self.activation.is_active();
        let banner = egui::Frame::new()
            .fill(ui.visuals().faint_bg_color)
            .corner_radius(8)
            .inner_margin(8);
        banner.show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.label(RichText::new(icon::GAME_CONTROLLER).size(style::ICON_SIZE));
                ui.label(
                    self.i18n
                        .trf("virtual-banner", &[("devices", names.join(", ").into())]),
                );
                let text = format!("{}  {}", icon::WRENCH, self.i18n.tr("virtual-setup"));
                let tip = self.i18n.tr(if active {
                    "virtual-setup-active"
                } else if caps.needs_admin {
                    "virtual-setup-admin"
                } else {
                    "virtual-setup-tip"
                });
                let r = ui
                    .add_enabled(!busy && !active, egui::Button::new(text))
                    .on_hover_text(&tip)
                    .on_disabled_hover_text(&tip);
                if r.clicked() {
                    self.virtual_setup = true;
                    self.vjoy_view.apply(changes);
                }
                if busy {
                    ui.spinner();
                }
            });
        });
        ui.add_space(4.0);
    }

    fn save_as(&mut self) -> bool {
        self.save_as_then(None)
    }

    fn save_as_then(&mut self, after: Option<Pending>) -> bool {
        let Some(loaded) = &self.profile else {
            return false;
        };
        let dir = loaded.path.as_ref().and_then(|p| p.parent());
        let dialog = self.profile_dialog(dir).set_file_name(loaded.file_name());
        match dialog.save_file() {
            Some(path) => {
                self.remember_profile_dir(&path);
                self.save_checked(path, after)
            }
            None => false,
        }
    }

    fn save_to(&mut self, path: PathBuf) -> bool {
        let Some(loaded) = &mut self.profile else {
            return false;
        };
        match gob_gremlin::save(&path, &loaded.profile) {
            Ok(()) => {
                log::info!("saved {}", path.display());
                self.status = self.i18n.trf(
                    "status-saved",
                    &[("file", path.display().to_string().into())],
                );
                loaded.path = Some(path.clone());
                loaded.dirty = false;
                loaded.gremlin_file = !loaded.profile.needs_own_format();
                self.drop_autosave(true);
                if let Some(loaded) = &mut self.profile {
                    loaded.autosave = None;
                }
                self.settings.last_profile = Some(path);
                self.settings.save();
                true
            }
            Err(e) => {
                log::error!("saving {}: {e}", path.display());
                let text = self
                    .i18n
                    .trf("save-error", &[("error", e.to_string().into())]);
                self.error(text);
                false
            }
        }
    }

    fn new_profile(&mut self) {
        let mut profile = gob_core::Profile::default();
        profile.set_startup_mode("Default");
        self.drop_autosave(false);
        let mut loaded = LoadedProfile::new(profile, None);
        // Named now, written after the first edit.
        loaded.autosave = crate::autosave::dir()
            .map(|dir| crate::autosave::next_file(&dir, &self.settings.autosave));
        style::note_text(&gob_gremlin::to_string(&loaded.profile));
        style::note_text(&loaded.file_name());
        self.profile = Some(loaded);
        self.activation.stop();
        self.activation.set_start_mode(None);
        self.devices_view.reset_mode();
        self.status = self.i18n.tr("status-new");
    }

    /// A new profile with every controller automapped onto the virtual joystick the wizard
    /// chose for it; controllers sharing one fill it in the wizard's order.
    fn create_from_wizard(&mut self, plan: crate::wizard_view::Plan) {
        self.new_profile();
        let Some(loaded) = &mut self.profile else {
            return;
        };
        let mut used: std::collections::HashMap<u32, gob_core::InputLayout> =
            std::collections::HashMap::new();
        for m in &plan.maps {
            let missing = loaded.profile.automap(
                &m.device,
                &m.device_name,
                &m.from,
                m.vjoy,
                &m.to,
                used.entry(m.vjoy).or_default(),
                "Default",
            );
            log::info!(
                "wizard: {} -> vJoy {}, unmapped: {} axes, {} buttons, {} hats",
                m.device,
                m.vjoy,
                missing.axes.len(),
                missing.buttons,
                missing.hats
            );
        }
        loaded.name = Some(plan.name.clone());
        loaded.refresh();
        self.status = self
            .i18n
            .trf("status-wizard", &[("name", plan.name.into())]);
    }

    /// Runs `action`, first asking to save unsaved changes.
    /// Close or minimize to tray. Without a window handle (not Windows) the window is hidden.
    fn hide_to_tray(&self, ctx: &egui::Context) {
        match self.main_window {
            Some(main_window) => crate::platform::hide_to_tray(main_window),
            None => ctx.send_viewport_cmd(egui::ViewportCommand::Visible(false)),
        }
    }

    fn request(&mut self, action: Pending, ctx: &egui::Context) {
        // An empty profile has nothing worth keeping: no question for it.
        if self
            .profile
            .as_ref()
            .is_some_and(|p| p.dirty && !p.profile.inputs.is_empty())
        {
            self.pending = Some(action);
        } else {
            // Unsaved changes of an empty profile go without asking, and so does their copy.
            if self.profile.as_ref().is_some_and(|p| p.dirty) {
                self.drop_autosave(true);
            }
            self.perform(action, ctx);
        }
    }

    fn perform(&mut self, action: Pending, ctx: &egui::Context) {
        match action {
            Pending::Close => {
                self.allow_close = true;
                ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            }
            Pending::Update => {
                let Some(prepared) = self.update.take() else {
                    return;
                };
                match crate::update::apply(&prepared) {
                    Ok(()) => {
                        self.allow_close = true;
                        ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                    }
                    Err(e) => {
                        let text = self
                            .i18n
                            .trf("update-install-error", &[("error", e.into())]);
                        self.error(text);
                    }
                }
            }
            Pending::New => self.new_profile(),
            Pending::Switching => {
                if self.activation.is_active() {
                    self.start_switching();
                }
            }
            Pending::Wizard => self.wizard = Some(crate::wizard_view::Wizard::new()),
            Pending::Open => self.import_dialog(),
            Pending::Load(path) => {
                self.open_profile(path, OpenAs::User);
                if self.profile.is_some() && !self.activation.is_active() {
                    self.toggle_runner(ctx);
                }
            }
        }
    }

    /// The input viewer and the calibration in their own native windows, when detached.
    fn detached_windows(&mut self, ctx: &egui::Context) {
        let devices = self.input.devices();
        if self.viewer_window {
            let mut devices = devices.clone();
            devices.extend(self.logical_device());
            let (viewer, i18n) = (&mut self.viewer_view, &self.i18n);
            let title = i18n.tr("nav-viewer");
            let attach = detached_window(ctx, "input-viewer", &title, BIG_WINDOW, |ui| {
                viewer.show(ui, i18n, &devices, true)
            });
            if attach {
                self.viewer_window = false;
            }
        }
        if self.calibration_window {
            let (view, i18n, saved) = (&mut self.calibration_view, &self.i18n, &self.calibrations);
            let debounce = &self.settings.debounce;
            let title = i18n.tr("nav-calibration");
            let mut out = crate::calibration_view::Output::default();
            let attach = detached_window(ctx, "calibration", &title, BIG_WINDOW, |ui| {
                out = view.show(ui, i18n, &devices, saved, debounce, true);
                out.toggle_window
            });
            self.apply_calibration(out);
            if attach {
                self.calibration_window = false;
            }
        }
        if self.game_window {
            let title = self.i18n.tr("nav-game");
            let mut ops = Vec::new();
            let mut status = None;
            let mut folder = None;
            let vjoy = self.vjoy_view.device_list();
            let (view, i18n) = (&mut self.game_view, &self.i18n);
            let attach = match &self.profile {
                Some(p) => {
                    let name = p.file_name();
                    let name = name.trim_end_matches(".xml");
                    let mode = self.devices_view.mode(&p.profile);
                    let game_ctx = crate::game_view::Context {
                        profile: &p.profile,
                        profile_name: name,
                        devices: &devices,
                        vjoy: &vjoy,
                        sent: self.activation.outputs(),
                        mode: &mode,
                        folders: &self.settings.game_folders,
                    };
                    detached_window(ctx, "game", &title, BIG_WINDOW, |ui| {
                        let out = view.show(ui, i18n, &game_ctx, &mut ops, true);
                        status = status.take().or(out.status);
                        folder = folder.take().or(out.add_folder);
                        out.toggle_window
                    })
                }
                None => true,
            };
            if let Some(s) = status {
                self.status = s;
            }
            if let Some(f) = folder {
                self.settings.game_folders.push(f);
                self.settings.save();
            }
            self.apply_ops(ops);
            if attach {
                self.game_window = false;
            }
        }
        if self.hidhide_window {
            let (view, i18n, settings) = (&mut self.hidhide_view, &self.i18n, &mut self.settings);
            let title = i18n.tr("nav-hidhide");
            let mut changed = false;
            let close = detached_window(ctx, "hidhide", &title, [720.0, 420.0], |ui| {
                changed |= view.show(ui, i18n, settings);
                false
            });
            if changed {
                self.settings.save();
            }
            if close {
                self.hidhide_window = false;
            }
        }
    }

    /// Saves and applies calibrations from the calibration page.
    fn apply_calibration(&mut self, out: crate::calibration_view::Output) {
        for (device, slot, c) in out.save {
            log::debug!("calibration saved: {device} axis {slot}: {c:?}");
            self.settings
                .calibration
                .entry(device.clone())
                .or_default()
                .insert(slot.to_string(), c.into());
            self.input.set_calibration(&device, slot, Some(c));
            self.calibrations.insert((device, slot), c);
        }
        if let Some((device, ms)) = out.debounce {
            log::debug!("debounce of {device}: {ms} ms");
            self.input.set_debounce(&device, ms);
            if ms == 0 {
                self.settings.debounce.remove(&device);
            } else {
                self.settings.debounce.insert(device, ms);
            }
            self.settings.save();
        } else if !self.calibrations.is_empty() {
            self.settings.save();
        }
    }

    /// Warning/error dialogs, one at a time.
    fn alert_dialog(&mut self, ctx: &egui::Context) {
        let Some(alert) = self.alerts.first() else {
            return;
        };
        let mut close = false;
        style::modal(ctx, "alert").show(ctx, |ui| {
            ui.set_width(420.0);
            let warn = ui.visuals().warn_fg_color;
            style::dialog_title(ui, Some((icon::WARNING, Some(warn))), &alert.title);
            for line in &alert.lines {
                ui.label(line);
            }
            let log = crate::logfile::path();
            let mut buttons = Vec::new();
            if log.is_some() {
                let text = format!("{}  {}", icon::FILE_TEXT, self.i18n.tr("alert-open-log"));
                buttons.push(style::DialogButton::secondary(text));
            }
            buttons.push(style::DialogButton::primary(self.i18n.tr("ok")));
            match style::dialog_buttons(ui, &buttons) {
                Some(i) if i + 1 == buttons.len() => close = true,
                Some(_) => {
                    if let Some(path) = &log {
                        crate::platform::open_text_file(path);
                    }
                }
                None => {}
            }
        });
        if close {
            self.alerts.remove(0);
        }
    }

    /// "Joystick Gremlin will not open it" before a save that makes it so.
    fn gremlin_dialog(&mut self, ctx: &egui::Context) {
        let Some((path, _)) = &self.gremlin_warning else {
            return;
        };
        let file = path
            .file_name()
            .map(|f| f.to_string_lossy().into_owned())
            .unwrap_or_default();
        let mut choice = None;
        style::modal(ctx, "gremlin-format").show(ctx, |ui| {
            ui.set_width(420.0);
            let warn = ui.visuals().warn_fg_color;
            let title = self.i18n.tr("gremlin-format-title");
            style::dialog_title(ui, Some((icon::WARNING, Some(warn))), &title);
            ui.label(
                self.i18n
                    .trf("gremlin-format-text", &[("file", file.into())]),
            );
            ui.add_space(style::SPACE_M);
            ui.add(style::switch(
                &mut self.gremlin_dont_ask,
                self.i18n.tr("gremlin-format-dont-ask"),
            ));
            let save = format!("{}  {}", icon::FLOPPY_DISK, self.i18n.tr("action-save"));
            let buttons = [
                style::DialogButton::primary(save),
                style::DialogButton::secondary(self.i18n.tr("cancel")),
            ];
            if let Some(i) = style::dialog_buttons(ui, &buttons) {
                choice = Some(i == 0);
            }
        });
        let Some(save) = choice else { return };
        let Some((path, after)) = self.gremlin_warning.take() else {
            return;
        };
        if self.gremlin_dont_ask {
            self.settings.warn_gremlin_format = false;
            self.settings.save();
        }
        if save
            && self.save_to(path)
            && let Some(action) = after
        {
            self.perform(action, ctx);
        }
    }

    /// "Turn device hiding on / off?" after a single click on the status bar eye.
    fn cloak_dialog(&mut self, ctx: &egui::Context) {
        let Some(on) = self.cloak_confirm else {
            return;
        };
        let (glyph, title, text, action) = if on {
            (
                icon::EYE_SLASH,
                "hidhide-confirm-on-title",
                "hidhide-confirm-on-text",
                "action-turn-on",
            )
        } else {
            (
                icon::EYE,
                "hidhide-confirm-off-title",
                "hidhide-confirm-off-text",
                "action-turn-off",
            )
        };
        let mut choice = None;
        let modal = style::modal(ctx, "cloak-confirm").show(ctx, |ui| {
            ui.set_width(380.0);
            style::dialog_title(ui, Some((glyph, None)), &self.i18n.tr(title));
            ui.label(self.i18n.tr(text));
            ui.add_space(style::SPACE_M);
            egui::Frame::group(ui.style()).show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.horizontal(|ui| {
                    ui.label(RichText::new(icon::INFO).color(style::accent(ui)));
                    ui.label(RichText::new(self.i18n.tr("hidhide-confirm-hint")).weak());
                });
            });
            let buttons = [
                style::DialogButton::primary(format!("{glyph}  {}", self.i18n.tr(action))),
                style::DialogButton::secondary(self.i18n.tr("cancel")),
            ];
            if let Some(i) = style::dialog_buttons(ui, &buttons) {
                choice = Some(i == 0);
            }
        });
        if modal.should_close() {
            choice.get_or_insert(false);
        }
        if let Some(switch) = choice {
            self.cloak_confirm = None;
            if switch {
                self.hidhide_view.set_cloak(on);
            }
        }
    }

    /// "Save changes?" dialog for a pending action.
    fn unsaved_dialog(&mut self, ctx: &egui::Context) {
        let Some(action) = self.pending.clone() else {
            return;
        };
        let file = self
            .profile
            .as_ref()
            .map(|p| p.file_name())
            .unwrap_or_default();
        let mut choice = None;
        style::modal(ctx, "unsaved").show(ctx, |ui| {
            ui.set_width(420.0);
            let title = self.i18n.tr("unsaved-title");
            style::dialog_title(ui, Some((icon::FLOPPY_DISK, None)), &title);
            ui.label(self.i18n.trf("unsaved-text", &[("file", file.into())]));
            let save = format!("{}  {}", icon::FLOPPY_DISK, self.i18n.tr("unsaved-save"));
            let buttons = [
                style::DialogButton::primary(save),
                style::DialogButton::secondary(self.i18n.tr("unsaved-discard")),
                style::DialogButton::secondary(self.i18n.tr("cancel")),
            ];
            choice = style::dialog_buttons(ui, &buttons);
        });
        match choice {
            Some(0) => {
                self.pending = None;
                if self.save_then(Some(action.clone())) {
                    self.perform(action, ctx);
                }
            }
            Some(1) => {
                self.pending = None;
                self.drop_autosave(true);
                self.perform(action, ctx);
            }
            Some(_) => self.pending = None,
            None => {}
        }
    }

    /// The rail's pages: page, icon (empty: drawn, the Game page), short label, tooltip.
    const NAV_PAGES: [(Page, &'static str, &'static str, &'static str); 8] = [
        (
            Page::Devices,
            icon::JOYSTICK,
            "nav-label-devices",
            "nav-devices",
        ),
        (Page::Apps, icon::APP_WINDOW, "nav-label-apps", "nav-apps"),
        (
            Page::VJoy,
            icon::GAME_CONTROLLER,
            "nav-label-vjoy",
            "nav-vjoy",
        ),
        (
            Page::Viewer,
            icon::CHART_LINE,
            "nav-label-viewer",
            "nav-viewer",
        ),
        (
            Page::Calibration,
            icon::CROSSHAIR_SIMPLE,
            "nav-label-calibration",
            "nav-calibration",
        ),
        (
            Page::Scripts,
            icon::CODE,
            "nav-label-scripts",
            "nav-scripts",
        ),
        (Page::Game, "", "nav-label-game", "nav-game"),
        (
            Page::Settings,
            icon::GEAR_SIX,
            "nav-label-settings",
            "nav-settings",
        ),
    ];

    /// The rail's width: its icons, and with labels on the widest label beside them.
    fn nav_width(&self, ui: &egui::Ui) -> f32 {
        let inner = if self.settings.nav_labels {
            let labels: Vec<String> = Self::NAV_PAGES
                .iter()
                .map(|(_, _, label, _)| self.i18n.tr(label))
                .collect();
            let labels: Vec<&str> = labels.iter().map(String::as_str).collect();
            style::nav_width(ui, &labels)
        } else {
            style::NAV_ICON_COLUMN
        };
        // The panel's margins, 8 on each side.
        inner + 16.0
    }

    fn nav_rail(&mut self, ui: &mut egui::Ui) {
        let open = self.settings.nav_labels;
        let item = |this: &mut Self,
                    ui: &mut egui::Ui,
                    (page, glyph, label, tip): (Page, &str, &str, &str)| {
            // Collapsed, the tooltip says more than the one-word label.
            let label = this.i18n.tr(if open { label } else { tip });
            let selected = this.page == page;
            let response = if glyph.is_empty() {
                // The Game page has its own drawn icon: the icon font has none like it.
                style::game_nav_item(ui, selected, &label, open)
            } else {
                style::nav_item(ui, selected, glyph, &label, open)
            };
            let more = this.i18n.tr(tip);
            let response = if open && more != label {
                response.on_hover_text(more)
            } else {
                response
            };
            if response.clicked() {
                this.page = page;
            }
        };
        let (top, settings) = Self::NAV_PAGES.split_at(Self::NAV_PAGES.len() - 1);
        // The logo is in the window title bar; the rail starts with the pages.
        ui.add_space(8.0);
        for &entry in top {
            item(self, ui, entry);
        }
        ui.with_layout(Layout::bottom_up(Align::Min), |ui| {
            ui.add_space(8.0);
            let tip = self
                .i18n
                .tr(if open { "nav-collapse" } else { "nav-expand" });
            if style::nav_expander(ui, open, &tip).clicked() {
                self.settings.nav_labels = !open;
                self.settings.save();
            }
            item(self, ui, settings[0]);
        });
    }

    /// "{app} | {profile file}[*] | {Active|Inactive}"; just the app name without a profile.
    fn update_title(&mut self, ctx: &egui::Context) {
        let title = match &self.profile {
            None => crate::APP_NAME.to_string(),
            Some(p) => {
                let state = if self.activation.is_active() {
                    "title-active"
                } else {
                    "title-inactive"
                };
                let modified = match (&p.path, p.dirty) {
                    (None, _) => format!(" ({})", self.i18n.tr("title-not-saved")),
                    (Some(_), true) => "*".into(),
                    (Some(_), false) => String::new(),
                };
                format!(
                    "{} | {}{modified} | {}",
                    crate::APP_NAME,
                    p.file_name(),
                    self.i18n.tr(state)
                )
            }
        };
        if title != self.title {
            ctx.send_viewport_cmd(egui::ViewportCommand::Title(title.clone()));
            self.title = title;
        }
    }

    fn toggle_runner(&mut self, _ctx: &egui::Context) {
        if self.activation.stop() {
            self.status = self.i18n.tr("status-stopped");
            return;
        }
        if self.profile.is_none() {
            return;
        }
        self.sync_activation();
        // The vJoy tester must not hold a device the profile needs.
        self.vjoy_view.release();
        self.activation.start(Job::Start);
    }

    /// Applies the edited profile to the running engine without releasing its virtual devices.
    fn reload_runner(&mut self) {
        self.sync_activation();
        // The vJoy tester must not hold a device the profile now needs.
        self.vjoy_view.release();
        self.activation.reload(Job::Edit, false);
    }

    /// Hands the current profile to the shared activation (for the tray menu too).
    fn sync_activation(&mut self) {
        self.activation
            .set_profile(self.profile.as_ref().map(|p| (&p.profile, p.file_name())));
        self.activation.set_profile_folder(self.profile_folder());
    }

    /// The profile's folder: relative script file paths start there.
    fn profile_folder(&self) -> Option<PathBuf> {
        self.profile
            .as_ref()
            .and_then(|p| p.path.as_deref())
            .and_then(Path::parent)
            .map(Path::to_path_buf)
    }

    /// Script errors become alerts; a changed script file reloads the running profile.
    fn watch_scripts(&mut self) {
        let errors = self.activation.take_script_errors();
        if !errors.is_empty() {
            self.alerts.push(Alert {
                title: self.i18n.tr("alert-script-error"),
                lines: errors,
            });
        }
        if self.scripts_checked.elapsed() < std::time::Duration::from_secs(1) {
            return;
        }
        self.scripts_checked = std::time::Instant::now();
        // Against the files as the running profile read them.
        if self.activation.script_files_changed() {
            log::info!("script file changed: reloading the profile");
            self.activation.reload(Job::Edit, false);
        }
    }

    /// Main toolbar: always shown, above every page. On the left the actions of the page shown,
    /// on the right what every page has: device hiding and activating the profile.
    fn toolbar(&mut self, ui: &mut egui::Ui) {
        style::set_toolbar_labels(ui.ctx(), self.settings.toolbar_labels);
        let loaded = self.profile.is_some();
        let row = Vec2::new(ui.available_width(), style::toolbar_height(ui.ctx()) + 8.0);
        ui.allocate_ui_with_layout(row, Layout::left_to_right(Align::Center), |ui| {
            match self.page {
                Page::Devices => self.profile_tools(ui),
                Page::Apps => self.apps_view.toolbar(ui, &self.i18n, &self.settings),
                Page::VJoy => {
                    let locked = self.activation.is_active();
                    self.vjoy_view.toolbar(ui, &self.i18n, locked);
                }
                // In its own window the viewer keeps its buttons there.
                Page::Viewer if !self.viewer_window => self.viewer_view.toolbar(ui, &self.i18n),
                Page::Scripts => {
                    if let Some(p) = &self.profile {
                        let mut ops = Vec::new();
                        self.scripts_view
                            .toolbar(ui, &self.i18n, &p.profile, &mut ops);
                        self.apply_ops(ops);
                    }
                }
                // Calibration has nothing to add or remove; the Game page and the viewer keep
                // their buttons with them, as both can move into their own window.
                Page::Viewer | Page::Calibration | Page::Game | Page::Settings => {}
            }
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let active = self.activation.is_active();
                let (glyph, label, tip) = if active {
                    (icon::STOP, "tb-stop", "action-deactivate")
                } else {
                    (icon::PLAY, "tb-activate", "action-activate")
                };
                let (label, tip) = (self.i18n.tr(label), self.i18n.tr(tip));
                let toggle = style::ToolbarItem::new(glyph, &label, &tip)
                    .enabled(loaded)
                    .selected(active)
                    .show(ui);
                if toggle.clicked() {
                    self.toggle_runner(ui.ctx());
                }
                ui.separator();
                // Device hiding configuration (its own window); on/off is in the status bar.
                let open = self.hidhide_window;
                let (label, tip) = (self.i18n.tr("tb-hiding"), self.i18n.tr("nav-hidhide"));
                if style::ToolbarItem::new(icon::EYE_SLASH, &label, &tip)
                    .selected(open)
                    .show(ui)
                    .clicked()
                {
                    self.hidhide_window = !open;
                }
            });
        });
    }

    /// One toolbar button: `label` (a short name, under the icon when labels are on) and `tip`
    /// are i18n keys.
    fn tool(&self, ui: &mut egui::Ui, enabled: bool, glyph: &str, label: &str, tip: &str) -> bool {
        let (label, tip) = (self.i18n.tr(label), self.i18n.tr(tip));
        style::ToolbarItem::new(glyph, &label, &tip)
            .enabled(enabled)
            .show(ui)
            .clicked()
    }

    /// The Profile page's toolbar buttons: the new profile wizard, new, open, save, save as,
    /// undo and redo.
    fn profile_tools(&mut self, ui: &mut egui::Ui) {
        let loaded = self.profile.is_some();
        if self.tool(ui, true, icon::MAGIC_WAND, "tb-wizard", "wizard-open") {
            self.request(Pending::Wizard, ui.ctx());
        }
        if self.tool(ui, true, icon::FILE_PLUS, "tb-new", "action-new") {
            self.request(Pending::New, ui.ctx());
        }
        if self.tool(ui, true, icon::FOLDER_OPEN, "tb-open", "action-open") {
            self.request(Pending::Open, ui.ctx());
        }
        let dirty = self.profile.as_ref().is_some_and(|p| p.dirty);
        let save = if dirty {
            icon::FLOPPY_DISK_BACK
        } else {
            icon::FLOPPY_DISK
        };
        if self.tool(ui, loaded, save, "tb-save", "action-save") {
            self.save();
        }
        if self.tool(
            ui,
            loaded,
            icon::FILE_ARROW_DOWN,
            "tb-save-as",
            "action-save-as",
        ) {
            self.save_as();
        }
        ui.separator();
        let (can_undo, can_redo) = self
            .profile
            .as_ref()
            .map_or((false, false), |p| (p.can_undo(), p.can_redo()));
        if self.tool(
            ui,
            can_undo,
            icon::ARROW_COUNTER_CLOCKWISE,
            "tb-undo",
            "action-undo",
        ) {
            self.history(true);
        }
        if self.tool(
            ui,
            can_redo,
            icon::ARROW_CLOCKWISE,
            "tb-redo",
            "action-redo",
        ) {
            self.history(false);
        }
    }

    /// Keeps the main window's size and maximized state in the settings for the next start;
    /// saved half a second after the last change, so dragging a border writes once.
    fn remember_window(&mut self, ctx: &egui::Context) {
        const SETTLE: std::time::Duration = std::time::Duration::from_millis(500);
        let (size, maximized, minimized) = ctx.input(|i| {
            let v = i.viewport();
            (
                v.inner_rect.map(|r| r.size()),
                v.maximized,
                v.minimized == Some(true),
            )
        });
        let in_tray = self.main_window.is_some_and(crate::platform::in_tray);
        if !minimized && !in_tray {
            if let Some(maximized) = maximized
                && maximized != self.settings.window_maximized
            {
                self.settings.window_maximized = maximized;
                self.window_changed = Some(std::time::Instant::now());
            }
            // A maximized window keeps the size it goes back to.
            if let Some(size) = size
                && maximized == Some(false)
                && size.x >= 1.0
                && size.y >= 1.0
            {
                let size = [size.x.round(), size.y.round()];
                if size != self.settings.window_size {
                    self.settings.window_size = size;
                    self.window_changed = Some(std::time::Instant::now());
                }
            }
        }
        if let Some(t) = self.window_changed {
            if t.elapsed() >= SETTLE {
                self.window_changed = None;
                self.settings.save();
            } else {
                ctx.request_repaint_after(SETTLE - t.elapsed());
            }
        }
    }

    /// The profile's logical device with the values of the running profile.
    fn logical_device(&self) -> Option<gob_input::DeviceState> {
        crate::viewer_view::logical_device(
            &self.profile.as_ref()?.profile,
            self.activation.logical().as_ref(),
            self.i18n.tr("logical-device"),
        )
    }

    /// After the system part was installed or removed, the pages find their backends again
    /// (the service's, or their own).
    fn poll_system_part(&mut self) {
        use crate::system_part_view::Job;
        let Some((job, result)) = self.system_part.poll() else {
            return;
        };
        match result {
            Ok(()) => {
                let key = match job {
                    Job::Install => "system-installed",
                    Job::Remove => "system-removed",
                };
                self.status = self.i18n.tr(key);
                self.vjoy_view.release();
                self.vjoy_view = VJoyView::new();
                self.hidhide_view.renew();
                self.device_access = crate::device_access::DeviceAccess::new();
            }
            Err(e) => {
                let text = self.i18n.trf("system-error", &[("error", e.into())]);
                self.error(text);
            }
        }
    }

    fn devices_page(&mut self, ui: &mut egui::Ui) {
        // Installing the system part gives the access too: one offer at a time.
        let offered = self.system_part.banner(ui, &self.i18n);
        let access = if offered {
            None
        } else {
            self.device_access.show(ui, &self.i18n)
        };
        match access {
            Some(Ok(())) => {
                log::info!("device access granted");
                self.status = self.i18n.tr("access-granted");
                // They found no access when they were made: make them again.
                self.vjoy_view = VJoyView::new();
                self.hidhide_view.renew();
            }
            Some(Err(e)) => {
                let text = self.i18n.trf("access-error", &[("error", e.into())]);
                self.error(text);
            }
            None => {}
        }
        let no_devices = self.input.devices().iter().all(|d| d.info.is_own());
        if self.profile.is_none() && no_devices {
            empty_state(ui, icon::JOYSTICK, &self.i18n.tr("no-profile"));
            ui.vertical_centered(|ui| {
                let open = format!("{}  {}", icon::FOLDER_OPEN, self.i18n.tr("action-open"));
                if ui.button(open).clicked() {
                    self.import_dialog();
                }
            });
            return;
        }
        let missing = self.profile.as_ref().map_or(0, |p| {
            missing_devices(&p.profile, &self.input.devices()).len()
        });
        let any_physical = self.input.devices().iter().any(|d| !d.info.is_own());
        if missing > 0 && any_physical {
            let banner = egui::Frame::new()
                .fill(ui.visuals().faint_bg_color)
                .corner_radius(8)
                .inner_margin(8);
            banner.show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.label(RichText::new(icon::PLUGS).size(style::ICON_SIZE));
                    ui.label(self.i18n.trf("subst-banner", &[("count", missing.into())]));
                    let text = format!("{}  {}", icon::SWAP, self.i18n.tr("subst-title"));
                    if ui.button(text).clicked()
                        && let Some(p) = &self.profile
                    {
                        self.substitute =
                            Some(SubstituteDialog::new(&p.profile, &self.input.devices()));
                    }
                });
            });
            ui.add_space(4.0);
        }
        self.virtual_devices_banner(ui);
        self.devices_view.logical = self.logical_device();
        self.devices_view.voice = self.activation.status().and_then(|s| s.voice);
        self.devices_view.osc.receiving = self.input.osc_status();
        let devices = self.input.devices();
        let mut ops = Vec::new();
        let vjoy = self.vjoy_view.device_list();
        (self.devices_view.max_gamepads, self.devices_view.gamepads) =
            self.vjoy_view.gamepad_list();
        let gaming_only = self.settings.hidhide_gaming_only;
        for d in &devices {
            style::note_text(&d.info.name);
        }
        self.hidhide_view
            .track_inputs(devices.iter().map(|d| d.info.guid.clone()).collect());
        self.devices_view.hiding_on = self.hidhide_view.cloak(gaming_only) == Some(true);
        self.devices_view.hidden = devices
            .iter()
            .filter(|d| !d.info.is_own())
            .filter_map(|d| {
                let hidden = self.hidhide_view.device_hidden(&d.info, gaming_only)?;
                Some((d.info.guid.clone(), hidden))
            })
            .collect();
        self.devices_view.exposed = devices
            .iter()
            .filter(|d| self.hidhide_view.device_exposed(&d.info))
            .map(|d| d.info.guid.clone())
            .collect();
        self.devices_view.experimental = self.settings.experimental;
        self.devices_view.voice_on = self.settings.voice_on;
        self.devices_view.osc_on = self.settings.osc_on;
        self.devices_view.monotonic_curves = self.settings.monotonic_curves;
        self.devices_view.lane_editor = self.settings.lane_editor;
        self.devices_view.curve_right_click_invert = self.settings.curve_right_click_invert;
        if self.devices_view.curve_presets != self.settings.curve_presets {
            self.devices_view
                .curve_presets
                .clone_from(&self.settings.curve_presets);
        }
        self.devices_view.leds = if self.settings.experimental {
            self.leds.update(&devices, ui.ctx());
            self.leds.guids(&devices)
        } else {
            Default::default()
        };
        self.devices_view.system_part_offered = offered;
        self.devices_view.show(
            ui,
            &self.i18n,
            self.profile.as_ref(),
            &devices,
            &mut ops,
            &vjoy,
        );
        if let Some((guid, hide)) = self.devices_view.hide_request.take()
            && let Some(d) = devices.iter().find(|d| d.info.guid == guid)
        {
            self.hidhide_view.set_device_hidden(&d.info, hide);
        }
        if let Some(text) = self.devices_view.status.take() {
            self.status = text;
        }
        match self.devices_view.all_buttons_result.take() {
            Some(Ok(())) => {
                log::info!("all buttons allowed");
                self.status = self.i18n.tr("all-buttons-allowed");
            }
            Some(Err(e)) => {
                let text = self.i18n.trf("all-buttons-error", &[("error", e.into())]);
                self.error(text);
            }
            None => {}
        }
        match self.devices_view.keyboard_result.take() {
            Some((allow, Ok(()))) => {
                log::info!(
                    "keyboard access {}",
                    if allow { "allowed" } else { "removed" }
                );
                self.status = self.i18n.tr(if allow {
                    "keyboard-access-allowed"
                } else {
                    "keyboard-access-removed"
                });
            }
            Some((_, Err(e))) => {
                let text = self
                    .i18n
                    .trf("keyboard-access-error", &[("error", e.into())]);
                self.error(text);
            }
            None => {}
        }
        if std::mem::take(&mut self.devices_view.open_modes) {
            self.show_modes = true;
        }
        if std::mem::take(&mut self.devices_view.open_modifiers) {
            self.show_modifiers = true;
        }
        if std::mem::take(&mut self.devices_view.osc.open_settings) {
            self.page = Page::Settings;
            self.settings_tab = SettingsTab::Panels;
        }
        self.apply_ops(ops);
    }

    /// Undo (`true`) or redo (`false`) the last edit.
    fn history(&mut self, undo: bool) {
        let Some(loaded) = &mut self.profile else {
            return;
        };
        let done = if undo { loaded.undo() } else { loaded.redo() };
        if done {
            self.edited = Some(std::time::Instant::now());
            self.status = self.i18n.tr(if undo {
                "status-undone"
            } else {
                "status-redone"
            });
        }
    }

    /// Applies queued edits, marks the profile unsaved and restarts a running profile.
    fn apply_ops(&mut self, ops: Vec<crate::action_editor::Op>) {
        use crate::action_editor::Op;
        let (previews, ops): (Vec<Op>, Vec<Op>) = ops.into_iter().partition(|op| {
            matches!(
                op,
                Op::PreviewSound { .. }
                    | Op::PreviewSpeech(_)
                    | Op::PreviewLight { .. }
                    | Op::SaveCurvePreset(_)
                    | Op::DeleteCurvePreset(_)
            )
        });
        for op in previews {
            match op {
                // Presets live in the settings, not in the profile.
                Op::SaveCurvePreset(curve) => {
                    let presets = &mut self.settings.curve_presets;
                    match presets.iter_mut().find(|p| p.name == curve.name) {
                        Some(p) => *p = curve,
                        None => presets.push(curve),
                    }
                    self.settings.save();
                }
                Op::DeleteCurvePreset(name) => {
                    self.settings.curve_presets.retain(|p| p.name != name);
                    self.settings.save();
                }
                Op::PreviewSound { file, volume } => self.media.play(&file, volume),
                Op::PreviewSpeech(request) => self.media.speak(request),
                Op::PreviewLight { device, led } => {
                    let devices = self.input.devices();
                    // A profile device from another PC lights the attached one standing in.
                    let device = self
                        .profile
                        .as_ref()
                        .map(|p| crate::substitute_view::auto_aliases(&p.profile, &devices))
                        .and_then(|a| a.get(&device).cloned())
                        .unwrap_or(device);
                    self.leds.preview(&devices, &device, vec![led.to_led()]);
                }
                _ => {}
            }
        }
        let Some(loaded) = &mut self.profile else {
            return;
        };
        if ops.is_empty() {
            return;
        }
        loaded.checkpoint();
        for op in ops {
            crate::action_editor::apply(&mut loaded.profile, op);
        }
        loaded.refresh();
        self.edited = Some(std::time::Instant::now());
    }

    fn apply_change(&mut self, ctx: &egui::Context, change: Change) {
        match change {
            Change::Theme(theme) => {
                self.settings.theme = theme;
                style::apply(ctx, theme, self.settings.accent);
            }
            Change::Accent(accent) => {
                self.settings.accent = accent;
                style::apply(ctx, self.settings.theme, accent);
                // Dragging in the picker changes it every frame: save once it rests.
                const REST: std::time::Duration = std::time::Duration::from_millis(500);
                self.settings_save_at = Some(std::time::Instant::now() + REST);
                ctx.request_repaint_after(REST);
                return;
            }
            Change::Tray => self.update_tray(ctx),
            Change::Autostart(on) => {
                if let Err(e) = crate::tray::autostart::set(on) {
                    let text = self.i18n.trf("autostart-error", &[("error", e.into())]);
                    self.error(text);
                } else {
                    log::info!("start with Windows: {on}");
                }
            }
            Change::Language(code) => {
                self.i18n.set_language(&code);
                self.settings.language = self.i18n.language().to_string();
                self.status = self.i18n.tr("status-ready");
                // Voice commands use the speech model of the language.
                self.set_services();
            }
            Change::PreviewLeds { device, leds } => {
                let leds = leds
                    .into_iter()
                    .map(crate::leds::LedValue::to_led)
                    .collect();
                self.leds.preview(&self.input.devices(), &device, leds);
            }
            Change::LedDefaults => {
                self.activation
                    .set_led_defaults(self.settings.led_defaults());
            }
            Change::Voice | Change::Panels => self.set_services(),
            Change::Overlay => {}
        }
        self.settings.save();
    }
}

impl eframe::App for JoystickGobloonApp {
    /// Runs every frame, and also while the window is in the tray or minimized (eframe then
    /// draws nothing and skips [`Self::ui`]).
    /// Fully transparent: the overlay window needs it, and the main window's panels paint all
    /// of it.
    fn clear_color(&self, _visuals: &egui::Visuals) -> [f32; 4] {
        [0.0; 4]
    }

    /// The running profile stops now: the activation thread and the tray keep the activation
    /// alive past the window, and `main` waits for the stop actions only of runners already
    /// stopped ([`gob_engine::wait_stopped`]).
    fn on_exit(&mut self, _gl: Option<&eframe::glow::Context>) {
        self.activation.stop();
        if self.settings_save_at.take().is_some() {
            self.settings.save();
        }
    }

    fn logic(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        crate::mapping::download::set_alpha(
            self.settings.update_channel == crate::settings::UpdateChannel::Alpha,
        );
        // Here too: nothing is drawn while the window is in the tray.
        self.star.watch(ctx);
        self.sync_activation();
        self.release_unseen(ctx);
        self.set_hid_rules();
        // Placing the overlay ends when its tab is not shown: another page, or the window
        // hidden or minimized (otherwise it would stay on screen catching clicks).
        let minimized = ctx.input(|i| i.viewport().minimized).unwrap_or(false);
        let in_tray = self.main_window.is_some_and(crate::platform::in_tray);
        if self.page != Page::Settings
            || self.settings_tab != SettingsTab::Overlay
            || minimized
            || in_tray
        {
            self.overlay.calibrating = false;
        }
        // The overlay follows the running profile, also while this window is in the tray.
        let status = self.activation.status();
        let recording = crate::key_capture::recording(ctx);
        // Memory and CPU for the overlay: read here, so it follows them in the tray too.
        let usage = (self.settings.overlay_on && self.settings.overlay_usage)
            .then(|| self.usage.read())
            .flatten();
        if usage.is_some() {
            ctx.request_repaint_after(crate::usage::EVERY);
        }
        if let Some(pos) = self.overlay.update(
            ctx,
            &self.i18n,
            &self.settings,
            status.as_ref(),
            self.profile.as_ref().map(|p| &p.profile),
            usage,
            recording,
            self.keep_alive.as_ref().is_some_and(|k| k.is_on()),
        ) {
            // Placing is done.
            self.settings.overlay_pos = Some(pos);
            self.settings.save();
        }
        if let Some(at) = self.settings_save_at {
            let now = std::time::Instant::now();
            if now >= at {
                self.settings_save_at = None;
                self.settings.save();
            } else {
                ctx.request_repaint_after(at - now);
            }
        }
        self.watch_scripts();
        self.switch_by_program(ctx);
        // Started or stopped from the tray menu (maybe while the window was hidden).
        let active = self.activation.is_active();
        if active != self.was_active {
            // Activate (window or tray) starts switching by program; any stop ends it. With
            // unsaved changes it first asks to save them (switching would close them).
            self.switching = false;
            self.device_baseline = None;
            if active {
                self.stopped = None;
                let programs = self.apps_view.apps().iter().any(|a| a.profile.is_some());
                if programs && self.profile.as_ref().is_some_and(|p| p.dirty) {
                    self.ask_switch_unsaved = true;
                } else {
                    self.start_switching();
                }
                // Started by a program: its profile runs already, switching goes on from it.
                if let Some(s) = &self.started_by {
                    self.switcher.applied(&s.app);
                    self.switched = Some((s.app.path.clone(), s.program.clone(), s.file.clone()));
                }
            } else {
                // Stopped (by hand, the start failed, or its program ended): the programs
                // running now do not start it again.
                self.hold_back_running_programs();
                self.ask_switch_unsaved = false;
                // A program's mode was for that run only.
                self.activation.set_start_mode(None);
            }
            self.was_active = active;
            self.status = match self.ended_program.take() {
                Some(program) if !active => self
                    .i18n
                    .trf("status-program-ended", &[("program", program.into())]),
                _ => self.i18n.tr(if active {
                    "status-active"
                } else {
                    "status-stopped"
                }),
            };
        }
        self.watch_devices();
        if let Some(ok) = self.vjoy_view.poll(&self.i18n)
            && std::mem::take(&mut self.virtual_setup)
        {
            if ok {
                self.status = self.i18n.tr("virtual-setup-done");
            } else if let Some(Err(e)) = self.vjoy_view.config_message() {
                let text = e.clone();
                self.error(text);
            }
        }
        if self.vjoy_view.busy() {
            ctx.request_repaint_after(std::time::Duration::from_millis(300));
        }
        if let Some(prepared) = self.updater.poll(ctx) {
            self.update = Some(prepared);
            self.request(Pending::Update, ctx);
        }
        self.activation_done();
        if let Some(k) = &mut self.keep_alive {
            let recording = crate::key_capture::recording(ctx);
            if recording {
                // A frame after the recording's grace ends, so the shortcut works again even
                // when nothing else repaints the window.
                ctx.request_repaint_after(std::time::Duration::from_millis(100));
            }
            k.configure(
                self.settings.keep_alive,
                !recording,
                self.settings.keep_alive_secs,
                self.settings.keep_alive_front,
                &self.settings.keep_alive_keys,
            );
        }
        let mut start = false;
        if let Some(s) = &mut self.profile_shortcut {
            s.set_tester(self.vjoy_view.testing());
            start = s.take_start() && !self.activation.is_active();
            s.configure(
                self.settings.profile_shortcut,
                !crate::key_capture::recording(ctx),
                &self.settings.profile_shortcut_keys,
            );
            if s.take_stopped() {
                self.status = self.i18n.tr("status-stopped");
            }
        }
        if start {
            self.toggle_runner(ctx);
        }
        if let Some(on) = self.keep_alive.as_mut().and_then(|k| k.changed()) {
            self.status = self.i18n.tr(if on {
                "status-keep-alive-on"
            } else {
                "status-keep-alive-off"
            });
        }
        style::load_cjk_if_wanted(ctx);
        self.update_title(ctx);
        if self.hide_frames > 0 {
            self.vjoy_view.release();
            self.hide_frames -= 1;
            self.hide_to_tray(ctx);
            ctx.request_repaint();
        }
        if let Some(tray) = &mut self.tray {
            let active = self.activation.is_active();
            let tip = |key: &str| format!("{} | {}", crate::APP_NAME, self.i18n.tr(key));
            let running = match &self.switched {
                Some((_, program, file)) if active => format!(
                    "{} | {}",
                    crate::APP_NAME,
                    self.i18n.trf(
                        "status-switched",
                        &[
                            ("program", program.clone().into()),
                            ("file", file.clone().into())
                        ],
                    )
                ),
                _ => tip("title-active"),
            };
            tray.set_active(active, [tip("title-inactive"), running]);
            tray.set_double_click_activates(self.settings.tray_double_click_activates);
            match self.activation.profile_name() {
                Some(name) => {
                    let caption = self.i18n.trf("tray-activate", &[("name", name.into())]);
                    tray.set_profile(&caption, true);
                }
                None => tray.set_profile(&self.i18n.tr("tray-activate-none"), false),
            }
            if tray.take_cloak_changed() {
                self.hidhide_view.reload();
            }
            if let Some(on) = self.hidhide_view.cloak(self.settings.hidhide_gaming_only) {
                tray.set_cloaked(on);
            }
        }
        if self
            .restored
            .swap(false, std::sync::atomic::Ordering::Relaxed)
        {
            // Shown from the tray behind winit's back: make winit agree, and focus it.
            ctx.send_viewport_cmd(egui::ViewportCommand::Visible(true));
            ctx.send_viewport_cmd(egui::ViewportCommand::Minimized(false));
            ctx.send_viewport_cmd(egui::ViewportCommand::Focus);
        }
        if self.tray.as_ref().is_some_and(|t| t.take_quit()) {
            self.request(Pending::Close, ctx);
        }
        self.remember_window(ctx);
        // Close button with "close to tray": hide instead of quitting (Quit is in the tray menu).
        let to_tray = self.settings.close_to_tray && self.tray.is_some() && !self.allow_close;
        if to_tray && ctx.input(|i| i.viewport().close_requested()) {
            ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
            self.hide_to_tray(ctx);
            self.vjoy_view.release();
        }
        // "Minimize to tray": a minimized window leaves the taskbar; the tray brings it back.
        let minimized = ctx.input(|i| i.viewport().minimized) == Some(true);
        if minimized {
            // The vJoy tester lets go of its device: nobody can see or use it now.
            self.vjoy_view.release();
        }
        if minimized && !self.was_minimized && self.settings.minimize_to_tray && self.tray.is_some()
        {
            self.hide_to_tray(ctx);
        }
        self.was_minimized = minimized;
        if let Some(file) = self.activation.take_load_request() {
            self.request(Pending::Load(PathBuf::from(file)), ctx);
        }
        let dirty = self.profile.as_ref().is_some_and(|p| p.dirty);
        if ctx.input(|i| i.viewport().close_requested()) && dirty && !self.allow_close && !to_tray {
            ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
            self.pending = Some(Pending::Close);
        }
        let save_key = egui::KeyboardShortcut::new(egui::Modifiers::COMMAND, egui::Key::S);
        if self.profile.is_some() && ctx.input_mut(|i| i.consume_shortcut(&save_key)) {
            self.save();
        }
        // Text fields keep their own Ctrl+Z while focused.
        if !ctx.egui_wants_keyboard_input() {
            let undo = egui::KeyboardShortcut::new(egui::Modifiers::COMMAND, egui::Key::Z);
            let redo = egui::KeyboardShortcut::new(
                egui::Modifiers::COMMAND | egui::Modifiers::SHIFT,
                egui::Key::Z,
            );
            let redo_y = egui::KeyboardShortcut::new(egui::Modifiers::COMMAND, egui::Key::Y);
            // Check the longer shortcut first: Ctrl+Shift+Z also matches Ctrl+Z.
            // On the viewer while a picture is mapped, they undo the mapping.
            let mapping = |this: &mut Self, back: bool| {
                this.page == Page::Viewer && !this.viewer_window && this.viewer_view.history(back)
            };
            if ctx.input_mut(|i| i.consume_shortcut(&redo) || i.consume_shortcut(&redo_y)) {
                if !mapping(self, false) {
                    self.history(false);
                }
            } else if ctx.input_mut(|i| i.consume_shortcut(&undo)) && !mapping(self, true) {
                self.history(true);
            }
        }
        self.autosave_tick(ctx);
        if let Some(t) = self.edited {
            let settle = std::time::Duration::from_millis(600);
            if !self.activation.is_active() {
                self.edited = None;
            } else if t.elapsed() >= settle {
                self.edited = None;
                self.reload_runner();
            } else {
                ctx.request_repaint_after(settle - t.elapsed());
            }
        }
        self.input.set_event_mode(self.settings.input_events);
        self.input.set_osc(self.settings.osc_addr());
        self.input
            .set_poll_interval(std::time::Duration::from_millis(u64::from(
                self.settings.poll_interval_ms,
            )));
        let in_tray = self.main_window.is_some_and(crate::platform::in_tray);
        let shown = !in_tray && self.main_window.is_none_or(crate::platform::window_shown);
        if in_tray && (self.pending.is_some() || self.ask_switch_unsaved) {
            // A question needs the window, e.g. Quit from the tray with unsaved changes.
            if let Some(main_window) = self.main_window {
                crate::platform::show_window(main_window);
            }
            self.restored
                .store(true, std::sync::atomic::Ordering::Relaxed);
            ctx.request_repaint();
        }
        // Detached windows stay on screen while the main window is only minimized.
        let live = !in_tray
            && ((shown
                && matches!(
                    self.page,
                    Page::Devices | Page::Viewer | Page::Calibration | Page::Game
                ))
                || self.viewer_window
                || self.calibration_window
                || self.game_window);
        self.live_input
            .store(live, std::sync::atomic::Ordering::Relaxed);
        // Always drained; events from before the window came back are stale and only dropped.
        // Not while an editor records an input or a text field is edited: either would go away.
        let focus = self.settings.focus_used_input
            && shown
            && self.was_shown
            && self.page == Page::Devices
            && !crate::key_capture::recording(ctx)
            && !ctx.text_edit_focused();
        // Keys are read system-wide: only those typed into this window follow.
        let keys = ctx.input(|i| i.focused);
        let modifiers = match &self.profile {
            Some(p) if self.settings.focus_skips_modifiers => p.profile.modifiers.as_slice(),
            _ => &[],
        };
        self.devices_view.handle_events(
            self.input.events(),
            &self.input.devices(),
            focus,
            keys,
            modifiers,
        );
        self.was_shown = shown;
    }

    fn ui(&mut self, root: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let ctx = &root.ctx().clone();
        // In the tray only the logic runs: nothing is drawn, so no page or window schedules
        // repaints. Detached windows close and come back with the main window.
        if self.main_window.is_some_and(crate::platform::in_tray) {
            return;
        }
        let nav_width = self.nav_width(root);
        egui::Panel::left("nav")
            .resizable(false)
            .exact_size(nav_width)
            .show(root, |ui| self.nav_rail(ui));
        let margin = egui::Margin {
            left: 16,
            right: 16,
            top: 4,
            bottom: 4,
        };
        egui::Panel::top("toolbar")
            .frame(egui::Frame::side_top_panel(&ctx.global_style()).inner_margin(margin))
            .show(root, |ui| self.toolbar(ui));

        let cloak = self.hidhide_view.cloak(self.settings.hidhide_gaming_only);
        let mut switch_cloak = None;
        egui::Panel::bottom("status").show(root, |ui| {
            ui.horizontal(|ui| {
                // Device hiding indicator: green crossed eye while on. A click asks before
                // switching it, a double click switches it at once.
                if let Some(on) = cloak {
                    let (glyph, tip) = if on {
                        (icon::EYE_SLASH, "hidhide-on")
                    } else {
                        (icon::EYE, "hidhide-off")
                    };
                    let text = RichText::new(glyph).size(14.0);
                    let text = if on {
                        text.color(style::accent(ui))
                    } else {
                        text.weak()
                    };
                    let response = ui
                        .add(egui::Button::new(text).frame(false))
                        .on_hover_text(self.i18n.tr(tip));
                    if response.double_clicked() {
                        self.cloak_click = None;
                        switch_cloak = Some(!on);
                    } else if response.clicked() {
                        self.cloak_click = Some(ui.input(|i| i.time));
                    }
                    ui.separator();
                }
                if let Some(status) = self.activation.status() {
                    let mode = status.mode;
                    if status.paused {
                        ui.label(
                            RichText::new(icon::PAUSE)
                                .size(12.0)
                                .color(ui.visuals().warn_fg_color),
                        )
                        .on_hover_text(self.i18n.tr("status-paused"));
                    }
                    ui.label(
                        RichText::new(icon::PLAY)
                            .size(12.0)
                            .color(style::accent(ui)),
                    );
                    ui.label(RichText::new(format!("{}  {mode}", icon::STACK)).size(12.0))
                        .on_hover_text(self.i18n.tr("label-mode"));
                    if let Some(voice) = status.voice.as_ref().filter(|_| self.settings.voice_on) {
                        ui.separator();
                        crate::voice_view::status_icon(ui, &self.i18n, voice);
                    }
                    if let Some(latency) = status.latency {
                        let ms = |d: std::time::Duration| format!("{:.2}", d.as_secs_f64() * 1e3);
                        ui.separator();
                        ui.label(
                            RichText::new(format!("{}  {} ms", icon::TIMER, ms(latency.average)))
                                .size(12.0),
                        )
                        .on_hover_text(self.i18n.trf(
                            "status-latency",
                            &[
                                ("average", ms(latency.average).into()),
                                ("max", ms(latency.max).into()),
                            ],
                        ));
                    }
                    ui.separator();
                }
                // Read only while this window is drawn; its redraw costs more than the reading.
                if let Some(r) = self.usage.read() {
                    let text = format!("{}  {}", icon::MEMORY, r.text());
                    let tip = self.i18n.trf(
                        "status-usage",
                        &[("mb", r.mb.into()), ("cpu", r.cpu_text().into())],
                    );
                    ui.label(RichText::new(text).size(12.0)).on_hover_text(tip);
                    ui.separator();
                    // Woken only when nothing else redrew the window in the meantime.
                    ctx.request_repaint_after(crate::usage::EVERY);
                }
                ui.label(RichText::new(&self.status).size(12.0).weak());
            });
        });
        if let Some(clicked) = self.cloak_click {
            let wait = ctx.options(|o| o.input_options.max_double_click_delay);
            let left = clicked + wait - ctx.input(|i| i.time);
            if left <= 0.0 {
                self.cloak_click = None;
                self.cloak_confirm = cloak.map(|on| !on);
            } else {
                ctx.request_repaint_after(std::time::Duration::from_secs_f64(left));
            }
        }
        if let Some(on) = switch_cloak {
            self.hidhide_view.set_cloak(on);
        }

        if self.page != Page::VJoy {
            self.vjoy_view.release();
        }
        self.poll_system_part();
        // The settings' microphone test listens only while its tab is shown.
        if self.page != Page::Settings {
            self.voice_panel.hide();
        }
        let frame = egui::Frame::central_panel(&ctx.global_style()).inner_margin(16);
        egui::CentralPanel::default()
            .frame(frame)
            .show(root, |ui| match self.page {
                Page::Devices => self.devices_page(ui),
                Page::Apps => {
                    let running = self.switched.as_ref().map(|(path, _, _)| path.as_path());
                    let current = self.profile.as_ref().and_then(|p| p.path.as_deref());
                    self.apps_view
                        .show(ui, &self.i18n, &self.settings, running, current);
                }
                Page::VJoy => {
                    let locked = self.activation.is_active();
                    let name = self.profile.as_ref().map(|p| p.file_name());
                    let mut marks = self.profile.as_ref().map(|p| {
                        crate::output_marks::OutputMarks::new(&p.profile, name.as_deref(), None)
                    });
                    self.vjoy_view.show(ui, &self.i18n, locked, marks.as_mut());
                }
                Page::Viewer if self.viewer_window => {
                    empty_state(
                        ui,
                        icon::ARROW_SQUARE_OUT,
                        &self.i18n.tr("viewer-in-window"),
                    );
                    ui.vertical_centered(|ui| {
                        let text = format!(
                            "{}  {}",
                            icon::ARROW_SQUARE_IN,
                            self.i18n.tr("viewer-attach")
                        );
                        if ui.button(text).clicked() {
                            self.viewer_window = false;
                        }
                    });
                }
                Page::Viewer => {
                    let mut devices = self.input.devices();
                    devices.extend(self.logical_device());
                    if self.viewer_view.show(ui, &self.i18n, &devices, false) {
                        self.viewer_window = true;
                    }
                }
                Page::Calibration if self.calibration_window => {
                    empty_state(
                        ui,
                        icon::ARROW_SQUARE_OUT,
                        &self.i18n.tr("calibration-in-window"),
                    );
                    ui.vertical_centered(|ui| {
                        let text = format!(
                            "{}  {}",
                            icon::ARROW_SQUARE_IN,
                            self.i18n.tr("viewer-attach")
                        );
                        if ui.button(text).clicked() {
                            self.calibration_window = false;
                        }
                    });
                }
                Page::Calibration => {
                    let devices = self.input.devices();
                    let out = self.calibration_view.show(
                        ui,
                        &self.i18n,
                        &devices,
                        &self.calibrations,
                        &self.settings.debounce,
                        false,
                    );
                    if out.toggle_window {
                        self.calibration_window = true;
                    }
                    self.apply_calibration(out);
                }
                Page::Game if self.game_window => {
                    empty_state(ui, icon::ARROW_SQUARE_OUT, &self.i18n.tr("game-in-window"));
                    ui.vertical_centered(|ui| {
                        let text = format!(
                            "{}  {}",
                            icon::ARROW_SQUARE_IN,
                            self.i18n.tr("viewer-attach")
                        );
                        if ui.button(text).clicked() {
                            self.game_window = false;
                        }
                    });
                }
                Page::Game => match &self.profile {
                    None => empty_state(ui, icon::GAME_CONTROLLER, &self.i18n.tr("no-profile")),
                    Some(p) => {
                        let devices = self.input.devices();
                        let vjoy = self.vjoy_view.device_list();
                        let name = p.file_name();
                        let mode = self.devices_view.mode(&p.profile);
                        let game_ctx = crate::game_view::Context {
                            profile: &p.profile,
                            profile_name: name.trim_end_matches(".xml"),
                            devices: &devices,
                            vjoy: &vjoy,
                            sent: self.activation.outputs(),
                            mode: &mode,
                            folders: &self.settings.game_folders,
                        };
                        let mut ops = Vec::new();
                        let out = self
                            .game_view
                            .show(ui, &self.i18n, &game_ctx, &mut ops, false);
                        if out.toggle_window {
                            self.game_window = true;
                        }
                        if let Some(s) = out.status {
                            self.status = s;
                        }
                        if let Some(f) = out.add_folder {
                            self.settings.game_folders.push(f);
                            self.settings.save();
                        }
                        self.apply_ops(ops);
                    }
                },
                Page::Scripts => match &self.profile {
                    None => empty_state(ui, icon::CODE, &self.i18n.tr("no-profile")),
                    Some(p) => {
                        let devices = self.input.devices();
                        let vjoy = self.vjoy_view.device_list();
                        let folder = self.profile_folder();
                        let mut ops = Vec::new();
                        self.scripts_view.show(
                            ui,
                            &self.i18n,
                            &p.profile,
                            folder.as_deref(),
                            &devices,
                            &vjoy,
                            &mut ops,
                        );
                        self.apply_ops(ops);
                    }
                },
                Page::Settings => {
                    let devices = self.input.devices();
                    let led_devices = if self.settings.experimental {
                        self.leds.update(&devices, ctx);
                        self.leds.attached(&devices)
                    } else {
                        Vec::new()
                    };
                    let change = settings_view::show(
                        ui,
                        &self.i18n,
                        &mut self.settings,
                        &mut self.settings_tab,
                        &self.logo,
                        &mut self.updater,
                        settings_view::Attached {
                            led_devices: &led_devices,
                            polls_devices: self.input.polls_devices(),
                            system_part: &mut self.system_part,
                            voice: &mut self.voice_panel,
                            overlay: &mut self.overlay,
                            osc: self.input.osc_status(),
                            tray_missing: self.tray_missing,
                        },
                    );
                    if let Some(change) = change {
                        self.apply_change(ctx, change);
                    }
                }
            });

        if self.wizard.is_some() {
            let devices = self.input.devices();
            let vjoy = self.vjoy_view.device_list();
            let mut open = true;
            let plan = self
                .wizard
                .as_mut()
                .and_then(|w| w.show(ctx, &self.i18n, &devices, &vjoy, &mut open));
            if let Some(plan) = plan {
                self.create_from_wizard(plan);
                open = false;
            }
            if !open {
                self.wizard = None;
            }
        }

        if let Some(dialog) = &mut self.substitute {
            let mut open = true;
            let applied = dialog.show(ctx, &self.i18n, &self.input.devices(), &mut open);
            if let (Some(list), Some(loaded)) = (applied, &mut self.profile) {
                for (old, new, name) in &list {
                    loaded.checkpoint();
                    loaded.profile.substitute_device(old, new, name);
                }
                loaded.refresh();
                self.activation.stop();
                self.status = self.i18n.tr("status-substituted");
            }
            if !open {
                self.substitute = None;
            }
        }

        if let (true, Some(loaded)) = (self.show_modes, &self.profile) {
            let mut open = true;
            let ops = self
                .modes_window
                .show(ctx, &self.i18n, &loaded.profile, &mut open);
            self.show_modes = open;
            if !ops.is_empty()
                && let Some(loaded) = &mut self.profile
            {
                for op in ops {
                    loaded.checkpoint();
                    crate::modes_view::apply(&mut loaded.profile, op);
                }
                loaded.refresh();
                self.edited = Some(std::time::Instant::now());
            }
        }
        if let (true, Some(loaded)) = (self.show_modifiers, &self.profile) {
            let mut open = true;
            let ops = self.modifiers_window.show(
                ctx,
                &self.i18n,
                &loaded.profile,
                &self.input,
                &mut open,
            );
            self.show_modifiers = open;
            if !ops.is_empty()
                && let Some(loaded) = &mut self.profile
            {
                for op in ops {
                    loaded.checkpoint();
                    crate::modifiers_view::apply(&mut loaded.profile, op);
                }
                loaded.refresh();
                self.edited = Some(std::time::Instant::now());
            }
        }
        let texts = gob_ui::StarTexts {
            title: &self.i18n.tr("star-title"),
            text: &self.i18n.tr("star-text"),
            star: &self.i18n.tr("star-open"),
            later: &self.i18n.tr("star-later"),
        };
        // Not while a press is being recorded: a click on the box would become the input (as a
        // modifier it would block the left mouse button everywhere). Above the status bar.
        let capturing = crate::key_capture::recording(ctx)
            || (self.show_modifiers && self.modifiers_window.capturing());
        if !capturing {
            self.star.show(ctx, 24.0, settings_view::REPO_URL, &texts);
        }
        self.unsaved_dialog(ctx);
        self.switch_dialogs(ctx);
        self.gremlin_dialog(ctx);
        self.cloak_dialog(ctx);
        self.alert_dialog(ctx);
        self.detached_windows(ctx);
    }
}

/// Default size of a detached page window.
const BIG_WINDOW: [f32; 2] = [1000.0, 700.0];

/// Shows `content` in its own native window (egui viewport) titled "<app> | <title>".
/// Returns true when it should close or go back into the main window (its button or closing it).
fn detached_window(
    ctx: &egui::Context,
    id: &str,
    title: &str,
    size: [f32; 2],
    mut content: impl FnMut(&mut egui::Ui) -> bool,
) -> bool {
    let viewport = egui::ViewportId::from_hash_of(id);
    // Opens centered over the main window. The position is fixed when it opens, so the
    // window can be moved afterwards (egui re-applies only builder changes).
    let pos_id = egui::Id::unique(("window-pos", id));
    let main = ctx.input(|i| i.viewport().outer_rect);
    let pos = ctx.data(|d| d.get_temp::<egui::Pos2>(pos_id)).or_else(|| {
        let r = main?;
        let corner = (r.center() - egui::vec2(size[0], size[1]) / 2.0).max(r.min);
        ctx.data_mut(|d| d.insert_temp(pos_id, corner));
        Some(corner)
    });
    let mut builder = egui::ViewportBuilder::default()
        .with_title(format!("{} | {title}", crate::APP_NAME))
        .with_inner_size(size)
        .with_min_inner_size([480.0, 320.0]);
    if let Some(pos) = pos {
        builder = builder.with_position(pos);
    }
    if let Ok(icon) = eframe::icon_data::from_png_bytes(LOGO_PNG) {
        builder = builder.with_icon(icon);
    }
    let mut attach = false;
    ctx.show_viewport_immediate(viewport, builder, |ctx, _class| {
        egui::CentralPanel::default().show(ctx, |ui| {
            attach |= content(ui);
        });
        attach |= ctx.input(|i| i.viewport().close_requested());
    });
    if attach {
        // Next time it opens over the main window again.
        ctx.data_mut(|d| d.remove::<egui::Pos2>(pos_id));
    }
    attach
}

/// Big faded icon with a hint, for pages without content.
pub(crate) fn empty_state(ui: &mut egui::Ui, glyph: &str, text: &str) {
    ui.vertical_centered(|ui| {
        ui.add_space(ui.available_height() * 0.25);
        ui.label(RichText::new(glyph).size(64.0).weak());
        ui.add_space(8.0);
        ui.label(RichText::new(text).weak());
        ui.add_space(8.0);
    });
}

/// Ids of the attached controllers, sorted.
fn attached_ids(devices: &[gob_input::DeviceState]) -> Vec<String> {
    let mut ids: Vec<String> = devices
        .iter()
        .map(|d| d.info.guid.to_ascii_lowercase())
        .collect();
    ids.sort_unstable();
    ids
}
