use super::{AppRunner, UserEvent};
use crate::ui::settings::SettingsHostAction as Action;
use lp_core::update_manifest::display;
use lp_services::update::{self, Release};
use std::{
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    time::{Duration, Instant},
};
use winit::event_loop::ActiveEventLoop;

enum Event {
    Checked(anyhow::Result<Vec<Release>>),
    Progress(String),
    Prepared(anyhow::Result<std::path::PathBuf>),
}
pub(super) struct Updates {
    due: Option<Instant>,
    pub command: Option<Action>,
    pending: Option<crossbeam_channel::Receiver<Event>>,
    cancel: Arc<AtomicBool>,
    releases: Vec<Release>,
    manual: bool,
}
impl Default for Updates {
    fn default() -> Self {
        Self {
            due: Some(Instant::now() + Duration::from_secs(5)),
            command: None,
            pending: None,
            cancel: Default::default(),
            releases: vec![],
            manual: false,
        }
    }
}
impl Drop for Updates {
    fn drop(&mut self) {
        self.cancel.store(true, Ordering::Relaxed)
    }
}
impl AppRunner {
    pub(super) fn poll_updates(
        &mut self,
        now: Instant,
        event_loop: &ActiveEventLoop,
    ) -> Option<Instant> {
        let app = self.app.as_mut()?;
        if app.env.is_self_test || std::env::var_os("LAUNCHPAD_NO_REGISTER").is_some() {
            return None;
        }
        let u = &mut app.updates;
        let cmd = u.command.take();
        let mut message = None;
        let mut busy = false;
        let mut open = false;
        let download = matches!(cmd, Some(Action::DownloadUpdate));
        if let Some(Action::IgnoreVersion(_) | Action::Later | Action::CancelUpdate) = cmd {
            if let Some(Action::IgnoreVersion(v)) = cmd {
                app.state.config.ignored_update_version = Some(v);
                app.saver.queue_save(&app.state.config);
            }
            u.cancel.store(true, Ordering::Relaxed);
            u.pending = None;
            u.releases.clear();
            if let Some(s) = self.popups.settings.as_mut() {
                s.state.update = None;
                s.popup.schedule_at(now);
            }
            return u.due;
        }
        if matches!(cmd, Some(Action::CheckUpdates)) {
            u.manual = true;
            u.due = Some(now);
            message = Some("正在检查更新…".into());
            busy = true
        }
        if (download || u.due.is_some_and(|d| d <= now)) && u.pending.is_none() {
            u.due = None;
            let (tx, rx) = crossbeam_channel::unbounded();
            u.cancel = Default::default();
            let cancel = u.cancel.clone();
            let mirrors = u.releases.clone();
            let proxy = self.proxy.clone();
            if download {
                message = Some("正在准备更新…".into());
                busy = true
            }
            let job = std::thread::Builder::new()
                .name("lp-update".into())
                .spawn(move || {
                    let send = |evt| {
                        let _ = tx.send(evt);
                        let _ = proxy.send_event(UserEvent::BackgroundWake);
                    };
                    if download {
                        let r = update::prepare(&mirrors, &cancel, |step| {
                            send(Event::Progress(step.into()))
                        });
                        send(Event::Prepared(r));
                    } else {
                        send(Event::Checked(update::check(&cancel)))
                    }
                });
            if job.is_ok() {
                u.pending = Some(rx)
            } else if u.manual {
                message = Some("无法启动更新检查".to_string());
                busy = false
            }
        }
        if let Some(evt) = u.pending.as_ref().and_then(|rx| rx.try_recv().ok()) {
            match evt {
                Event::Checked(result) => {
                    u.pending = None;
                    u.due = None;
                    busy = false;
                    match result {
                        Ok(items) if !items.is_empty() => {
                            let v = display(items[0].version);
                            if u.manual
                                || app.state.config.ignored_update_version.as_deref() != Some(&v)
                            {
                                u.releases = items;
                                open = true;
                                message = Some("发现新版本".into());
                            }
                        }
                        Ok(_) if u.manual => message = Some("当前已是最新版本".into()),
                        Err(e) if u.manual => message = Some(e.to_string()),
                        _ => {}
                    }
                    u.manual = false;
                }
                Event::Progress(step) => {
                    message = Some(step);
                    busy = true
                }
                Event::Prepared(result) => {
                    u.pending = None;
                    match result.and_then(|stage| update::handoff(&stage)) {
                        Ok(()) => {
                            message = Some("校验完成，正在交接更新…".into());
                            busy = true;
                        }
                        Err(err) => {
                            message = Some(err.to_string());
                            busy = false;
                        }
                    }
                }
            }
        }
        let deadline = u.due;
        if let Some(status) = message {
            let (tag, notes) = u
                .releases
                .first()
                .map(|r| (display(r.version), r.notes.clone()))
                .unwrap_or_default();
            if open && let Some(renderer) = self.renderer.as_mut() {
                let _ = self
                    .popups
                    .open_settings(event_loop, renderer, app, &self.proxy);
            }
            if let Some(s) = self.popups.settings.as_mut() {
                s.state.update = Some((tag, notes, status, busy));
                s.popup.schedule_at(now);
            }
        }
        if app.updates.pending.is_some() {
            Some(now + Duration::from_millis(250))
        } else {
            deadline
        }
    }
}
