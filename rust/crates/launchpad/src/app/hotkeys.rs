use std::collections::HashMap;
use std::time::Instant;

use lp_core::config::{LauncherConfig, format_hotkey};
use lp_core::i18n::t;
use lp_platform::hotkey::{CATEGORY_HOTKEY_BASE_ID, HotkeyService, MAIN_HOTKEY_ID};
use winit::event_loop::EventLoopProxy;

use super::{LaunchPadApp, UserEvent};

pub(super) fn setup_hotkeys(proxy: &EventLoopProxy<UserEvent>) -> Option<HotkeyService> {
    let hotkey = HotkeyService::start().ok()?;
    let proxy_hk = proxy.clone();
    hotkey.set_wake_callback(move |_| {
        let _ = proxy_hk.send_event(UserEvent::BackgroundWake);
    });
    Some(hotkey)
}

fn register_into_service(
    hk: &HotkeyService,
    config: &LauncherConfig,
    category_hotkey_map: &mut HashMap<i32, String>,
) -> bool {
    category_hotkey_map.clear();
    let main_ok = hk.register(MAIN_HOTKEY_ID, config.hotkey_modifiers, config.hotkey_key);
    for (idx, cat) in config.categories.iter().enumerate() {
        if cat.hotkey_modifiers != 0 && cat.hotkey_key != 0 {
            let id = CATEGORY_HOTKEY_BASE_ID + idx as i32;
            if hk.register(id, cat.hotkey_modifiers, cat.hotkey_key) {
                category_hotkey_map.insert(id, cat.id.clone());
            }
        }
    }
    main_ok
}

impl LaunchPadApp {
    pub(crate) fn suspend_hotkeys(&mut self) {
        self.hotkeys_suspended = true;
        self.plugin_hotkey_ids.clear();
        self.plugin_hotkey_map.clear();
        if let Some(hk) = &self.hotkey {
            hk.unregister_all();
        }
    }

    pub(crate) fn reregister_hotkeys(&mut self) -> bool {
        self.hotkeys_suspended = false;
        let Some(hk) = &self.hotkey else {
            return false;
        };
        hk.unregister_all();
        self.plugin_hotkey_ids.clear();
        self.plugin_hotkey_map.clear();
        self.main_hotkey_registered =
            register_into_service(hk, &self.state.config, &mut self.category_hotkey_map);
        self.register_plugin_hotkeys();
        self.main_hotkey_registered
    }

    pub(super) fn check_main_hotkey(&mut self, retry: bool) {
        if self.hotkeys_suspended || self.main_hotkey_registered {
            return;
        }
        let cfg = &self.state.config;
        if retry && let Some(hk) = &self.hotkey {
            self.main_hotkey_registered =
                hk.register(MAIN_HOTKEY_ID, cfg.hotkey_modifiers, cfg.hotkey_key);
        }
        if !self.main_hotkey_registered {
            let shortcut = format_hotkey(cfg.hotkey_modifiers, cfg.hotkey_key);
            self.state.show_toast(
                format!(
                    "{} ({shortcut})  {}",
                    t("快捷键注册失败"),
                    t("请在设置中更改快捷键。")
                ),
                self.env.system_animations,
            );
        }
    }

    pub(crate) fn register_plugin_hotkeys(&mut self) {
        let Some(hk) = &self.hotkey else {
            return;
        };
        for id in self.plugin_hotkey_ids.drain(..) {
            hk.unregister(id);
        }
        self.plugin_hotkey_map.clear();
        if self.hotkeys_suspended {
            return;
        }
        let plugins = self.plugin_host.list();
        let mut index = 0i32;
        for plugin in plugins {
            let Some(manifest) = plugin.v2() else {
                continue;
            };
            if !plugin.state.enabled || !manifest.supports_hotkey || plugin.state.hotkey_key == 0 {
                continue;
            }
            if index >= 16000 {
                break;
            }
            let id = 0x5000 + index;
            index += 1;
            if hk.register(id, plugin.state.hotkey_modifiers, plugin.state.hotkey_key) {
                self.plugin_hotkey_ids.push(id);
                self.plugin_hotkey_map.insert(id, manifest.id.clone());
            }
        }
    }

    pub(crate) fn open_plugin_by_hotkey(&mut self, plugin_id: &str, ctx: &egui::Context) {
        let Some(plugin) = self.plugin_host.find(plugin_id) else {
            return;
        };
        let Some(manifest) = plugin.v2() else {
            return;
        };
        if !plugin.state.enabled || !manifest.supports_hotkey {
            return;
        }
        if manifest.has_window {
            let theme = if lp_core::theme::resolve(
                &self.state.config,
                self.state.active_category(),
                self.env.system_dark,
            )
            .base_theme
                == "Dark"
            {
                "Dark"
            } else {
                "Light"
            };
            if let Some(plugins) = self.state.plugins.as_mut() {
                plugins.spawn_window(ctx, plugin_id.to_string(), theme);
            }
            return;
        }
        if !self.visible_logical {
            self.show_main(ctx);
        }
        self.state.ensure_plugins(&self.env);
        self.state.open_plugin_from_dock(plugin_id, ctx, &self.env);
    }

    pub(crate) fn is_category_hotkey_registered(&self, category_id: &str) -> bool {
        self.category_hotkey_map
            .values()
            .any(|cid| cid == category_id)
    }

    pub(super) fn poll_hotkeys(&mut self, ctx: &egui::Context) {
        let hotkey_ids: Vec<i32> = self
            .hotkey
            .as_ref()
            .map(|h| h.receiver().try_iter().collect())
            .unwrap_or_default();
        if self.hotkeys_suspended {
            return;
        }
        for id in hotkey_ids {
            if id == MAIN_HOTKEY_ID {
                self.toggle_main(ctx);
            } else if let Some(plugin_id) = self.plugin_hotkey_map.get(&id).cloned() {
                self.open_plugin_by_hotkey(&plugin_id, ctx);
            } else if let Some(cat_id) = self.category_hotkey_map.get(&id).cloned() {
                if self.state.config.allow_category_hotkey_to_close
                    && self.visible_logical
                    && !self.anim.is_closing()
                    && self.state.active_category_id.as_deref() == Some(cat_id.as_str())
                {
                    self.hide_animated(ctx);
                } else {
                    self.state.select_category(
                        Some(cat_id),
                        self.env.system_dark,
                        self.env.system_animations,
                        Instant::now(),
                    );
                    self.show_main(ctx);
                }
            }
        }
    }
}
