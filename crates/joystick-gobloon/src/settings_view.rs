//! Settings page: horizontal tabs, one group of options per tab.

use eframe::egui::{self, RichText, Vec2};
use gob_i18n::I18n;

use crate::leds::{LedDevice, LedValue};
use crate::settings::{LedDefault, LogLevel, Settings, Theme};
use crate::style::{self, icon};

pub const REPO_URL: &str = "https://github.com/h0useRus/JoystickGobloon";
const DONATE_URL: &str = "https://www.paypal.com/paypalme/h0userus";
/// The author's name is not translated.
const AUTHOR: &str = "Denis Ibragimov";

#[derive(Clone, Copy, PartialEq, Eq, Default)]
pub enum SettingsTab {
    #[default]
    Appearance,
    General,
    Voice,
    Overlay,
    Panels,
    Lighting,
    About,
}

/// Changes that need more than a field update (re-styling, reloading strings).
pub enum Change {
    Theme(Theme),
    /// The accent color was picked (`None` = back to the green).
    Accent(Option<[u8; 3]>),
    Language(String),
    /// The tray icon was switched on or off.
    Tray,
    /// Start with Windows was switched: update the registry.
    Autostart(bool),
    /// Light these LEDs of an attached device now (a test).
    PreviewLeds {
        device: String,
        leds: Vec<LedValue>,
    },
    /// Default LED colors were edited.
    LedDefaults,
    /// Voice settings changed, or a speech model was installed or removed.
    Voice,
    /// Overlay settings changed.
    Overlay,
    /// Panels (OSC) were switched on or off.
    Panels,
}

/// What the attached controllers tell the settings pages.
pub struct Attached<'a> {
    /// Joysticks with LED control.
    pub led_devices: &'a [LedDevice],
    /// Some controller is read at the poll interval (else its slider is off).
    pub polls_devices: bool,
    /// The system part's section of the General tab.
    pub system_part: &'a mut crate::system_part_view::SystemPartView,
    /// The Voice tab's download and microphone test.
    pub voice: &'a mut crate::voice::VoicePanel,
    /// The overlay, placed from its tab.
    pub overlay: &'a mut crate::overlay::Overlay,
    /// Whether OSC messages are received now.
    pub osc: gob_input::OscStatus,
    /// The system cannot show a tray icon: the tray options say why and wait.
    pub tray_missing: bool,
}

pub fn show(
    ui: &mut egui::Ui,
    i18n: &I18n,
    settings: &mut Settings,
    tab: &mut SettingsTab,
    logo: &egui::TextureHandle,
    updater: &mut crate::update::Updater,
    attached: Attached,
) -> Option<Change> {
    // The language lists name each language in its own script.
    style::want_cjk();
    if !settings.experimental && *tab == SettingsTab::Lighting {
        *tab = SettingsTab::General;
    }
    ui.horizontal(|ui| {
        for (t, glyph, key) in [
            (
                SettingsTab::Appearance,
                icon::PALETTE,
                "settings-appearance",
            ),
            (
                SettingsTab::General,
                icon::SLIDERS_HORIZONTAL,
                "settings-general",
            ),
            (SettingsTab::Voice, icon::MICROPHONE, "settings-voice"),
            (
                SettingsTab::Overlay,
                icon::PICTURE_IN_PICTURE,
                "settings-overlay",
            ),
            (SettingsTab::Panels, icon::GRID_NINE, "settings-panels"),
            (SettingsTab::Lighting, icon::LIGHTBULB, "settings-lighting"),
            (SettingsTab::About, icon::INFO, "settings-about"),
        ] {
            if t == SettingsTab::Lighting && !settings.experimental {
                continue;
            }
            if style::tab(ui, *tab == t, glyph, &i18n.tr(key)).clicked() {
                *tab = t;
            }
        }
    });
    ui.separator();
    ui.add_space(8.0);

    if *tab != SettingsTab::Voice {
        attached.voice.hide();
    }
    if *tab != SettingsTab::Overlay {
        attached.overlay.calibrating = false;
    }
    match tab {
        SettingsTab::Appearance => {
            let change = appearance(ui, i18n, settings);
            ui.add_space(18.0);
            tray_section(ui, i18n, settings, attached.tray_missing).or(change)
        }
        SettingsTab::General => {
            let change = general(ui, i18n, settings, attached.polls_devices);
            attached.system_part.section(ui, i18n);
            change
        }
        SettingsTab::Voice => attached
            .voice
            .show(ui, i18n, settings)
            .then_some(Change::Voice),
        SettingsTab::Overlay => crate::overlay::settings_tab(ui, i18n, settings, attached.overlay)
            .then_some(Change::Overlay),
        SettingsTab::Panels => panels(ui, i18n, settings, &attached.osc),
        SettingsTab::Lighting => lighting(ui, i18n, settings, attached.led_devices),
        SettingsTab::About => {
            if about(ui, i18n, logo, updater, &mut settings.update_channel) {
                settings.save();
            }
            None
        }
    }
}

/// Panels tab: receiving OSC (touch panels, Bitfocus Companion for Stream Deck and the like).
/// The app applies the settings every frame.
/// The Panels tab; [`Change::Panels`] when panels were switched on or off.
fn panels(
    ui: &mut egui::Ui,
    i18n: &I18n,
    settings: &mut Settings,
    status: &gob_input::OscStatus,
) -> Option<Change> {
    section_title(ui, icon::BROADCAST, &i18n.tr("settings-group-osc"));
    ui.label(RichText::new(i18n.tr("settings-osc-hint")).weak());
    ui.add_space(4.0);
    let on = ui
        .add(style::switch(
            &mut settings.osc_on,
            i18n.tr("settings-osc-on"),
        ))
        .on_hover_text(i18n.tr("settings-osc-on-tip"));
    let port = ui
        .add_enabled_ui(settings.osc_on, |ui| {
            ui.horizontal(|ui| {
                let r = ui.add(style::Spin::new(&mut settings.osc_port).range(1024..=65535));
                ui.label(i18n.tr("settings-osc-port"));
                r
            })
            .inner
        })
        .inner
        .on_hover_text(i18n.tr("settings-osc-port-tip"));
    let network = ui
        .add_enabled(
            settings.osc_on,
            style::switch(&mut settings.osc_network, i18n.tr("settings-osc-network")),
        )
        .on_hover_text(i18n.tr("settings-osc-network-tip"));
    if settings.osc_on && settings.osc_network {
        ui.label(
            RichText::new(format!(
                "{}  {}",
                icon::WARNING,
                i18n.tr("settings-osc-network-warn")
            ))
            .color(ui.visuals().warn_fg_color),
        );
    }
    ui.add_space(4.0);
    match status {
        gob_input::OscStatus::Off => {}
        gob_input::OscStatus::Listening(port) => {
            ui.label(
                RichText::new(format!(
                    "{}  {}",
                    icon::CHECK_CIRCLE,
                    i18n.trf(
                        "settings-osc-listening",
                        &[("port", port.to_string().into())]
                    )
                ))
                .weak(),
            );
        }
        gob_input::OscStatus::Failed(error) => {
            ui.label(
                RichText::new(format!(
                    "{}  {}",
                    icon::WARNING,
                    i18n.trf(
                        "settings-osc-failed",
                        &[("port", settings.osc_port.to_string().into())]
                    )
                ))
                .color(ui.visuals().warn_fg_color),
            )
            .on_hover_text(error);
        }
    }
    if on.changed() || port.changed() || network.changed() {
        settings.save();
    }
    on.changed().then_some(Change::Panels)
}

/// Default LED colors per attached joystick with LED control.
fn lighting(
    ui: &mut egui::Ui,
    i18n: &I18n,
    settings: &mut Settings,
    led_devices: &[LedDevice],
) -> Option<Change> {
    ui.label(RichText::new(i18n.tr("settings-leds-hint")).weak());
    if led_devices.is_empty() {
        ui.add_space(8.0);
        ui.label(i18n.tr("settings-leds-none"));
        return None;
    }
    let mut change = None;
    let mut edited = false;
    for d in led_devices {
        let (guid, vkb) = (d.guid.clone(), d.vkb);
        let leds: Vec<LedValue> = settings
            .leds
            .get(&guid)
            .map(|e| e.led.iter().map(LedDefault::value).collect())
            .unwrap_or_default();
        ui.add_space(12.0);
        ui.horizontal(|ui| {
            ui.label(RichText::new(format!("{}  {}", icon::JOYSTICK, d.name)).strong());
            if style::icon_button(ui, !leds.is_empty(), icon::PLAY, &i18n.tr("edit-led-test"))
                .clicked()
            {
                change = Some(Change::PreviewLeds {
                    device: guid.clone(),
                    leds: leds.clone(),
                });
            }
            if style::icon_button(ui, true, icon::PLUS_CIRCLE, &i18n.tr("settings-leds-add"))
                .clicked()
            {
                // The next known LED not listed yet, else the next number.
                let used =
                    |id: u8, element: u8| leds.iter().any(|l| (l.id, l.element) == (id, element));
                let (id, element) = gob_lighting::vkb::KNOWN_LEDS
                    .iter()
                    .filter(|_| vkb)
                    .map(|k| (k.id, k.element))
                    .find(|&(id, element)| !used(id, element))
                    .unwrap_or_else(|| (leds.iter().map(|l| l.id).max().map_or(0, |m| m + 1), 0));
                let entry = settings.leds.entry(guid.clone()).or_default();
                entry.name = d.name.clone();
                let mut value = LedValue {
                    id,
                    element,
                    color: [0, 0xFF, 0xFF],
                    ..Default::default()
                };
                crate::leds::adapt(&mut value, vkb);
                entry.led.push(LedDefault::from_value(value));
                edited = true;
            }
        });
        let mut remove = None;
        for (i, mut v) in leds.iter().copied().enumerate() {
            ui.horizontal(|ui| {
                ui.add_space(24.0);
                if crate::leds::led_widgets(ui, i18n, ("default", guid.as_str(), i), vkb, &mut v)
                    && let Some(e) = settings.leds.get_mut(&guid)
                {
                    e.led[i] = LedDefault::from_value(v);
                    edited = true;
                }
                if style::icon_button(ui, true, icon::PLAY, &i18n.tr("edit-led-test")).clicked() {
                    change = Some(Change::PreviewLeds {
                        device: guid.clone(),
                        leds: vec![v],
                    });
                }
                if style::icon_button(ui, true, icon::TRASH, &i18n.tr("edit-remove")).clicked() {
                    remove = Some(i);
                }
            });
        }
        if let Some(i) = remove
            && let Some(e) = settings.leds.get_mut(&guid)
        {
            e.led.remove(i);
            if e.led.is_empty() {
                settings.leds.remove(&guid);
            }
            edited = true;
        }
    }
    if edited {
        settings.save();
        change = change.or(Some(Change::LedDefaults));
    }
    change
}

/// Short title above a group of options.
pub(crate) fn section_title(ui: &mut egui::Ui, glyph: &str, title: &str) {
    ui.label(RichText::new(format!("{glyph}  {title}")).strong());
    ui.add_space(4.0);
}

/// General tab: startup, devices, editor.
/// `polls_devices`: some controller is read at the poll interval (else its slider is off).
fn general(
    ui: &mut egui::Ui,
    i18n: &I18n,
    settings: &mut Settings,
    polls_devices: bool,
) -> Option<Change> {
    section_title(ui, icon::POWER, &i18n.tr("settings-group-startup"));
    let autostart = ui.add(style::switch(
        &mut settings.start_with_windows,
        i18n.tr("settings-autostart"),
    ));
    let reopen = ui.add(style::switch(
        &mut settings.reopen_last,
        i18n.tr("settings-reopen-last"),
    ));
    // Only a reopened profile can be activated on startup.
    let activate = ui.add_enabled(
        settings.reopen_last,
        style::switch(
            &mut settings.activate_on_start,
            i18n.tr("settings-activate-on-start"),
        ),
    );
    let program_starts = ui.add(style::switch(
        &mut settings.program_starts_profile,
        i18n.tr("settings-program-starts-profile"),
    ));
    let updates = ui.add(style::switch(
        &mut settings.check_updates,
        i18n.tr("settings-check-updates"),
    ));

    ui.add_space(18.0);
    section_title(ui, icon::JOYSTICK, &i18n.tr("settings-group-devices"));
    let input_events = ui
        .add(style::switch(
            &mut settings.input_events,
            i18n.tr("settings-input-events"),
        ))
        .on_hover_text(i18n.tr("settings-input-events-tip"));
    let (min, max) = (
        gob_input::MIN_POLL_INTERVAL.as_millis() as u8,
        gob_input::MAX_POLL_INTERVAL.as_millis() as u8,
    );
    let poll = ui
        .add_enabled_ui(polls_devices, |ui| {
            ui.horizontal(|ui| {
                let r = style::slider(ui, &mut settings.poll_interval_ms, min..=max, 1.0, " ms");
                ui.label(i18n.tr("settings-poll-interval"));
                r
            })
            .inner
        })
        .inner
        .on_hover_text(i18n.tr("settings-poll-interval-tip"))
        .on_disabled_hover_text(i18n.tr("settings-poll-interval-unused"));
    // Only where hiding has a program list to put Joystick Gobloon on.
    let see_hidden = gob_hide::capabilities().app_list.then(|| {
        ui.add(style::switch(
            &mut settings.hidhide_whitelist_self,
            i18n.tr("settings-see-hidden"),
        ))
        .on_hover_text(i18n.tr("settings-see-hidden-tip"))
    });

    ui.add_space(18.0);
    section_title(ui, icon::PENCIL_SIMPLE, &i18n.tr("settings-group-editor"));
    let focus = ui
        .add(style::switch(
            &mut settings.focus_used_input,
            i18n.tr("settings-focus-input"),
        ))
        .on_hover_text(i18n.tr("settings-focus-input-tip"));
    let focus_modifiers = ui
        .add_enabled(
            settings.focus_used_input,
            style::switch(
                &mut settings.focus_skips_modifiers,
                i18n.tr("settings-focus-skip-modifiers"),
            ),
        )
        .on_hover_text(i18n.tr("settings-focus-skip-modifiers-tip"));
    let curves = ui
        .add(style::switch(
            &mut settings.monotonic_curves,
            i18n.tr("settings-monotonic-curves"),
        ))
        .on_hover_text(i18n.tr("settings-monotonic-curves-tip"));
    let curve_invert = ui
        .add(style::switch(
            &mut settings.curve_right_click_invert,
            i18n.tr("settings-curve-right-click-invert"),
        ))
        .on_hover_text(i18n.tr("settings-curve-right-click-invert-tip"));
    let gremlin = ui
        .add(style::switch(
            &mut settings.warn_gremlin_format,
            i18n.tr("settings-warn-gremlin"),
        ))
        .on_hover_text(i18n.tr("settings-warn-gremlin-tip"));

    ui.add_space(18.0);
    section_title(
        ui,
        icon::KEYBOARD,
        &i18n.tr("settings-group-profile-shortcut"),
    );
    let profile_shortcut = ui
        .add(style::switch(
            &mut settings.profile_shortcut,
            i18n.tr("settings-profile-shortcut"),
        ))
        .on_hover_text(i18n.tr("settings-profile-shortcut-tip"));
    let mut profile_shortcut_keys = false;
    ui.add_enabled_ui(settings.profile_shortcut, |ui| {
        ui.horizontal(|ui| {
            let keys: Vec<gob_core::Key> = settings
                .profile_shortcut_keys
                .iter()
                .map(|&c| crate::overlay::key_from_code(c))
                .collect();
            let id = ui.scope_id().with("profile-shortcut-keys");
            if let Some(new) = crate::key_capture::keys_field(ui, id, &keys, i18n) {
                settings.profile_shortcut_keys =
                    new.into_iter().map(crate::overlay::key_code).collect();
                profile_shortcut_keys = true;
            }
            ui.label(i18n.tr("settings-profile-shortcut-keys"));
        });
    });

    ui.add_space(18.0);
    section_title(ui, icon::COFFEE, &i18n.tr("settings-group-keep-alive"));
    let keep_alive = ui
        .add(style::switch(
            &mut settings.keep_alive,
            i18n.tr("settings-keep-alive"),
        ))
        .on_hover_text(i18n.tr("settings-keep-alive-tip"));
    let mut keep_alive_keys = false;
    ui.add_enabled_ui(settings.keep_alive, |ui| {
        ui.horizontal(|ui| {
            let keys: Vec<gob_core::Key> = settings
                .keep_alive_keys
                .iter()
                .map(|&c| crate::overlay::key_from_code(c))
                .collect();
            let id = ui.scope_id().with("keep-alive-keys");
            if let Some(new) = crate::key_capture::keys_field(ui, id, &keys, i18n) {
                settings.keep_alive_keys = new.into_iter().map(crate::overlay::key_code).collect();
                keep_alive_keys = true;
            }
            ui.label(i18n.tr("settings-keep-alive-keys"));
        });
    });
    let keep_alive_every = ui
        .add_enabled_ui(settings.keep_alive, |ui| {
            ui.horizontal(|ui| {
                let r = ui.add(
                    style::Spin::new(&mut settings.keep_alive_secs)
                        .range(crate::keep_alive::MIN_SECS..=crate::keep_alive::MAX_SECS),
                );
                ui.label(i18n.tr("settings-keep-alive-every"));
                r
            })
            .inner
        })
        .inner
        .on_hover_text(i18n.tr("settings-keep-alive-every-tip"));
    let keep_alive_front = crate::platform::window_switching().then(|| {
        ui.add_enabled_ui(settings.keep_alive, |ui| {
            ui.add(style::switch(
                &mut settings.keep_alive_front,
                i18n.tr("settings-keep-alive-front"),
            ))
        })
        .inner
        .on_hover_text(i18n.tr("settings-keep-alive-front-tip"))
    });

    ui.add_space(18.0);
    section_title(ui, icon::FILE_TEXT, &i18n.tr("settings-group-log"));
    let log_level = ui
        .horizontal(|ui| {
            let levels = [
                (LogLevel::All, "settings-log-all"),
                (LogLevel::Important, "settings-log-important"),
                (LogLevel::Critical, "settings-log-critical"),
            ];
            let current = levels
                .iter()
                .find(|(l, _)| *l == settings.log_level)
                .map_or_else(String::new, |(_, key)| i18n.tr(key));
            let mut changed = false;
            let combo = egui::ComboBox::from_id_salt("log-level")
                .selected_text(current)
                .show_ui(ui, |ui| {
                    for (level, key) in levels {
                        let selected = settings.log_level == level;
                        let item = ui
                            .selectable_label(selected, i18n.tr(key))
                            .on_hover_text(i18n.tr(&format!("{key}-tip")));
                        if item.clicked() && !selected {
                            settings.log_level = level;
                            changed = true;
                        }
                    }
                });
            ui.label(i18n.tr("settings-log-level"));
            combo
                .response
                .on_hover_text(i18n.tr("settings-log-level-tip"));
            changed
        })
        .inner;
    if log_level {
        crate::logfile::set_level(settings.log_level);
    }

    let changed = [
        &autostart,
        &reopen,
        &activate,
        &program_starts,
        &updates,
        &input_events,
        &poll,
        &focus,
        &focus_modifiers,
        &curves,
        &curve_invert,
        &gremlin,
        &keep_alive,
        &keep_alive_every,
        &profile_shortcut,
    ]
    .iter()
    .any(|r| r.changed())
        || see_hidden.is_some_and(|r| r.changed())
        || keep_alive_front.is_some_and(|r| r.changed())
        || log_level
        || keep_alive_keys
        || profile_shortcut_keys;
    if changed {
        settings.save();
    }
    autostart
        .changed()
        .then_some(Change::Autostart(settings.start_with_windows))
}

/// Tray icon options (Appearance tab).
/// `missing`: the system cannot show one; the options below the switch wait for it.
fn tray_section(
    ui: &mut egui::Ui,
    i18n: &I18n,
    settings: &mut Settings,
    missing: bool,
) -> Option<Change> {
    section_title(ui, icon::TRAY, &i18n.tr("settings-tray-title"));
    let tray = ui.add(style::switch(
        &mut settings.show_tray,
        i18n.tr("settings-tray"),
    ));
    if missing {
        ui.label(
            RichText::new(format!(
                "{}  {}",
                icon::WARNING,
                i18n.tr("settings-tray-missing")
            ))
            .weak(),
        );
    }
    let usable = settings.show_tray && !missing;
    let close = ui.add_enabled(
        usable,
        style::switch(
            &mut settings.close_to_tray,
            i18n.tr("settings-close-to-tray"),
        ),
    );
    let minimize = ui.add_enabled(
        usable,
        style::switch(
            &mut settings.minimize_to_tray,
            i18n.tr("settings-minimize-to-tray"),
        ),
    );
    let double_click = ui.add_enabled(
        usable,
        style::switch(
            &mut settings.tray_double_click_activates,
            i18n.tr("settings-tray-double-click"),
        ),
    );
    if tray.changed() || close.changed() || minimize.changed() || double_click.changed() {
        settings.save();
    }
    tray.changed().then_some(Change::Tray)
}

fn appearance(ui: &mut egui::Ui, i18n: &I18n, settings: &mut Settings) -> Option<Change> {
    let mut change = None;
    ui.horizontal(|ui| {
        for (theme, glyph, key) in [
            (Theme::Light, icon::SUN, "theme-light"),
            (Theme::Dark, icon::MOON, "theme-dark"),
            (Theme::System, icon::MONITOR, "theme-system"),
        ] {
            let selected = settings.theme == theme;
            let text = RichText::new(format!("{glyph}  {}", i18n.tr(key)));
            let button = egui::Button::new(text)
                .selected(selected)
                .corner_radius(style::RADIUS)
                .min_size(Vec2::new(96.0, 30.0));
            let tip = if theme == Theme::System {
                i18n.tr("theme-system-tip")
            } else {
                i18n.tr(key)
            };
            if ui.add(button).on_hover_text(tip).clicked() && !selected {
                change = Some(Change::Theme(theme));
            }
        }
    });
    ui.add_space(12.0);
    ui.horizontal(|ui| {
        ui.label(RichText::new(icon::PAINT_BRUSH).size(style::ICON_SIZE))
            .on_hover_text(i18n.tr("settings-accent"));
        let mut rgb = settings.accent.unwrap_or(style::DEFAULT_ACCENT);
        if style::color_button(ui, &mut rgb, &i18n.tr("settings-accent")).changed() {
            change = Some(Change::Accent(
                (rgb != style::DEFAULT_ACCENT).then_some(rgb),
            ));
        }
        if style::icon_button(
            ui,
            settings.accent.is_some(),
            icon::ARROW_COUNTER_CLOCKWISE,
            &i18n.tr("settings-accent-reset"),
        )
        .clicked()
        {
            change = Some(Change::Accent(None));
        }
    });
    ui.add_space(12.0);
    ui.horizontal(|ui| {
        ui.label(RichText::new(icon::GLOBE).size(style::ICON_SIZE))
            .on_hover_text(i18n.tr("settings-language"));
        let languages = i18n.languages();
        let current = languages
            .iter()
            .find(|(code, _)| code == i18n.language())
            .map_or_else(String::new, |(_, name)| name.clone());
        egui::ComboBox::from_id_salt("language")
            .selected_text(current)
            .show_ui(ui, |ui| {
                for (code, name) in &languages {
                    if ui.selectable_label(code == i18n.language(), name).clicked() {
                        change = Some(Change::Language(code.clone()));
                    }
                }
            });
    });
    ui.add_space(12.0);
    let labels = ui
        .add(style::switch(
            &mut settings.toolbar_labels,
            i18n.tr("settings-toolbar-labels"),
        ))
        .on_hover_text(i18n.tr("settings-toolbar-labels-tip"));
    if labels.changed() {
        settings.save();
    }
    ui.add_space(12.0);
    let lanes = ui
        .add(style::switch(
            &mut settings.lane_editor,
            i18n.tr("settings-lane-editor"),
        ))
        .on_hover_text(i18n.tr("settings-lane-editor-tip"));
    if lanes.changed() {
        settings.save();
    }
    change
}

/// A backend as the About page names it.
struct BackendInfo {
    name: &'static str,
    /// `None`: not installed or not usable.
    version: Option<String>,
}

/// Device hiding and virtual joysticks with their i18n keys, found once per run; platforms
/// without one are left out.
fn backends() -> &'static [(&'static str, BackendInfo)] {
    static BACKENDS: std::sync::OnceLock<Vec<(&'static str, BackendInfo)>> =
        std::sync::OnceLock::new();
    BACKENDS.get_or_init(|| {
        let hiding = BackendInfo {
            name: gob_hide::capabilities().name,
            version: gob_hide::load().ok().map(|b| b.version()),
        };
        let virtual_devices = BackendInfo {
            name: gob_virtual::capabilities().name,
            version: gob_virtual::load().ok().map(|b| b.version()),
        };
        [("about-hiding", hiding), ("about-virtual", virtual_devices)]
            .into_iter()
            .filter(|(_, b)| !b.name.is_empty())
            .collect()
    })
}

/// The About tab; true when the update channel changed.
fn about(
    ui: &mut egui::Ui,
    i18n: &I18n,
    logo: &egui::TextureHandle,
    updater: &mut crate::update::Updater,
    channel: &mut crate::settings::UpdateChannel,
) -> bool {
    let mut channel_changed = false;
    let accent = style::accent(ui);
    ui.add_space(12.0);
    ui.vertical_centered(|ui| {
        ui.set_max_width(480.0);
        ui.add(egui::Image::new(logo).fit_to_exact_size(Vec2::splat(112.0)));
        ui.add_space(8.0);
        ui.label(RichText::new(crate::APP_NAME).size(26.0).strong());
        // Version chip; alpha builds (x.y.z-alpha.n) are marked.
        let alpha = crate::VERSION.contains('-');
        // A non-interactive button: frames stretch to the column width here.
        let text = if alpha {
            format!("v{}  ·  {}", crate::VERSION, i18n.tr("about-alpha"))
        } else {
            format!("v{}", crate::VERSION)
        };
        let fill = if alpha {
            ui.visuals().warn_fg_color.gamma_multiply(0.18)
        } else {
            accent.gamma_multiply(0.18)
        };
        ui.add(
            egui::Button::new(RichText::new(text).small().strong())
                .fill(fill)
                .stroke(egui::Stroke::NONE)
                .corner_radius(10)
                .sense(egui::Sense::hover()),
        );
        // Update check, centered under the version, with the channel it follows.
        ui.add_space(6.0);
        ui.scope_builder(
            egui::UiBuilder::new().layout(egui::Layout::top_down(egui::Align::Center)),
            |ui| {
                use crate::settings::UpdateChannel;
                let choices = [
                    (UpdateChannel::Release, "update-channel-release"),
                    (UpdateChannel::Alpha, "update-channel-alpha"),
                ];
                let current = choices
                    .iter()
                    .find(|(c, _)| c == channel)
                    .map_or_else(String::new, |(_, key)| i18n.tr(key));
                egui::ComboBox::from_id_salt("update-channel")
                    .selected_text(current)
                    .show_ui(ui, |ui| {
                        for (choice, key) in choices {
                            let item = ui
                                .selectable_label(*channel == choice, i18n.tr(key))
                                .on_hover_text(i18n.tr(&format!("{key}-tip")));
                            if item.clicked() && *channel != choice {
                                *channel = choice;
                                channel_changed = true;
                            }
                        }
                    })
                    .response
                    .on_hover_text(i18n.tr("update-channel-tip"));
                if channel_changed {
                    updater.forget();
                }
                updater.ui(ui, i18n, *channel);
            },
        );
        ui.add_space(10.0);
        ui.label(RichText::new(i18n.tr("about-text")).size(15.0));
        ui.add_space(6.0);
        for (key, backend) in backends() {
            let text = match &backend.version {
                Some(v) => format!("{} {v}", backend.name).trim().to_string(),
                None => format!("{} ({})", backend.name, i18n.tr("about-not-installed")),
            };
            ui.label(RichText::new(i18n.trf(key, &[("backend", text.into())])).weak());
        }
        ui.add_space(6.0);
        ui.label(RichText::new(i18n.trf("about-created", &[("name", AUTHOR.into())])).weak());

        ui.add_space(16.0);
        // Support: the one accented call to action.
        let support = egui::Button::new(
            RichText::new(format!("{}  {}", icon::HEART, i18n.tr("about-support")))
                .size(15.0)
                .color(ui.visuals().strong_text_color()),
        )
        .fill(accent.gamma_multiply(0.45))
        .stroke(egui::Stroke::new(1.0_f32, accent))
        .corner_radius(style::RADIUS)
        .min_size(Vec2::new(220.0, 36.0));
        if ui
            .add(support)
            .on_hover_text(i18n.tr("about-support-tip"))
            .clicked()
        {
            ui.ctx().open_url(egui::OpenUrl::new_tab(DONATE_URL));
        }
        ui.add_space(12.0);
        ui.horizontal(|ui| {
            // Center the row of links under the button.
            let links = [
                (icon::GITHUB_LOGO, "about-source", REPO_URL.to_string()),
                (icon::BUG, "about-issues", format!("{REPO_URL}/issues")),
                (
                    icon::DOWNLOAD_SIMPLE,
                    "about-releases",
                    format!("{REPO_URL}/releases"),
                ),
            ];
            let width: f32 = links
                .iter()
                .map(|(g, k, _)| {
                    let text = format!("{g}  {}", i18n.tr(k));
                    ui.fonts_mut(|f| {
                        f.layout_no_wrap(text, egui::TextStyle::Body.resolve(ui.style()), accent)
                            .size()
                            .x
                    }) + 24.0
                })
                .sum();
            ui.add_space(((ui.available_width() - width) / 2.0).max(0.0));
            for (glyph, key, url) in links {
                ui.hyperlink_to(format!("{glyph}  {}", i18n.tr(key)), url);
                ui.add_space(12.0);
            }
        });

        ui.add_space(20.0);
        ui.separator();
        ui.add_space(6.0);
        ui.label(RichText::new(i18n.tr("about-gremlin")).weak());
        ui.label(RichText::new(i18n.tr("about-license")).weak());
    });
    channel_changed
}

#[cfg(test)]
mod tests {
    use egui_kittest::Harness;
    use egui_kittest::kittest::{NodeT, Queryable};

    use super::*;

    /// Whether the tray options say why they wait, and whether "Close to tray" may be switched.
    fn tray_options(missing: bool) -> (bool, bool) {
        let i18n = I18n::new(crate::LANGUAGES, None);
        let (note, close) = (
            i18n.tr("settings-tray-missing"),
            i18n.tr("settings-close-to-tray"),
        );
        let mut settings = Settings {
            show_tray: true,
            ..Settings::default()
        };
        let mut h = Harness::builder()
            .with_context_setup(|ctx| crate::style::install_fonts(ctx, false))
            .build_ui(move |ui| {
                tray_section(ui, &i18n, &mut settings, missing);
            });
        h.run();
        let told = h.query_by_label_contains(&note).is_some();
        let usable = !h.get_by_label(&close).accesskit_node().is_disabled();
        (told, usable)
    }

    #[test]
    fn without_a_tray_the_tray_options_say_why_and_wait() {
        assert_eq!(tray_options(true), (true, false));
        assert_eq!(tray_options(false), (false, true));
    }
}
