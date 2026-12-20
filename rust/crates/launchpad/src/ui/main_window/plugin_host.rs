use std::collections::HashMap;
use std::sync::Arc;
use std::time::Instant;

use lp_plugins::PluginHost;

use super::{HostUiEnv, MainWindowState};
use crate::plugins::{PluginPanelUi, PluginStyleInfo, PluginUi};

impl MainWindowState {
    pub fn ensure_plugins(&mut self, env: &HostUiEnv) {
        if self.plugins.is_none() {
            let host = env
                .plugins
                .clone()
                .unwrap_or_else(|| PluginHost::new(&env.data_dir));
            self.plugins = Some(PluginUi::new(host));
        }
    }

    pub fn attach_plugin_host(&mut self, host: Arc<PluginHost>) {
        self.plugins = Some(PluginUi::new(host));
    }

    pub fn reset_plugin_search(&mut self) {
        if let Some(plugins) = self.plugins.as_mut() {
            plugins.search.reset();
        }
    }

    pub fn sync_plugin_search(&mut self, query: &str, now: Instant) {
        if let Some(plugins) = self.plugins.as_mut() {
            plugins.sync_search_query(query, now);
        }
    }

    pub fn plugin_style_snapshot(&self) -> Vec<PluginStyleInfo> {
        self.plugins
            .as_ref()
            .map(|p| p.styles.clone())
            .unwrap_or_default()
    }

    pub fn plugin_menu_commands(&self, context: bool) -> Vec<(String, String, String, String)> {
        self.plugins
            .as_ref()
            .map(|p| p.menu_commands(context))
            .unwrap_or_default()
    }

    pub fn execute_plugin_command(
        &mut self,
        ctx: &egui::Context,
        plugin_id: &str,
        command: &str,
        value: Option<String>,
        context_path: Option<String>,
    ) {
        if let Some(plugins) = self.plugins.as_mut() {
            plugins.spawn_execute(
                ctx,
                plugin_id.to_string(),
                command.to_string(),
                value,
                context_path,
            );
        }
    }

    pub fn open_plugin_from_dock(&mut self, plugin_id: &str, ctx: &egui::Context, env: &HostUiEnv) {
        let theme =
            if lp_core::theme::resolve(&self.config, self.active_category(), env.system_dark)
                .base_theme
                == "Dark"
            {
                "Dark"
            } else {
                "Light"
            };
        let Some(plugins) = self.plugins.as_mut() else {
            return;
        };
        plugins.sync_now();
        let Some(plugin) = plugins
            .list
            .iter()
            .find(|p| p.id() == plugin_id && p.state.enabled)
            .cloned()
        else {
            return;
        };
        let Some(manifest) = plugin.v2() else {
            return;
        };
        if manifest.has_window {
            plugins.spawn_window(ctx, plugin_id.to_string(), theme);
            return;
        }
        let mut settings_buf = HashMap::new();
        for setting in &manifest.settings {
            let value = plugin
                .state
                .settings
                .get(&setting.key)
                .cloned()
                .unwrap_or_else(|| setting.default.clone().unwrap_or_default());
            settings_buf.insert(setting.key.clone(), value);
        }
        plugins.panel = Some(PluginPanelUi {
            plugin_id: plugin_id.to_string(),
            search_query: manifest.search_prefix.clone().unwrap_or_default(),
            settings_buf,
        });
    }

    pub fn plugin_host_snapshot(&self) -> Option<Arc<PluginHost>> {
        self.plugins.as_ref().map(|p| Arc::clone(&p.host))
    }
}
