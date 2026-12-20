use super::{AppRunner, UserEvent, category_pages::CategoryPages};
use crate::ui::settings::SettingsPage;
use anyhow::{Result, ensure};
use crossbeam_channel::{Receiver, bounded};
use lp_core::i18n::{set_language, t};
use lp_services::backup::{Action, Point, Store};
use parking_lot::Mutex;
use std::{
    collections::VecDeque,
    path::PathBuf,
    sync::Arc,
    time::{Duration, Instant},
};

struct Capture {
    action: Action,
    pending: Vec<Receiver<Result<()>>>,
    deadline: Instant,
}
type Job = std::thread::JoinHandle<Result<Vec<Point>>>;
pub(super) struct Backups {
    store: Arc<Mutex<Store>>,
    queue: VecDeque<Action>,
    capture: Option<Capture>,
    work: Option<(Job, bool)>,
    due: Option<Instant>,
    revision: (u64, u64),
}
impl Backups {
    pub fn new(data: PathBuf) -> Self {
        Self {
            store: Arc::new(Mutex::new(Store::new(data))),
            queue: VecDeque::new(),
            capture: None,
            work: None,
            due: None,
            revision: (0, 0),
        }
    }
    pub fn enqueue(&mut self, action: Action) {
        self.queue.push_back(action)
    }
}
impl Drop for Backups {
    fn drop(&mut self) {
        if let Some((job, _)) = self.work.take() {
            let _ = job.join();
        }
    }
}
impl AppRunner {
    fn backup_result(&mut self, result: Result<Vec<Point>>, automatic: bool) {
        if let Some(s) = self.popups.settings.as_mut() {
            s.state.backup_busy = false;
            match result {
                Ok(points) => s.state.backup_points = Some(points),
                Err(err) => s.state.notice = Some((t("备份与恢复").into(), err.to_string())),
            }
            s.popup.schedule_at(Instant::now());
        } else if !automatic
            && let Err(err) = result
            && let Some(app) = self.app.as_mut()
        {
            app.state.show_toast(err.to_string(), false);
            app.main_ctx.request_repaint();
        }
    }

    pub(super) fn poll_backups(&mut self, now: Instant) -> Option<Instant> {
        let app = self.app.as_mut()?;
        if app.env.is_self_test {
            return None;
        }
        let revision = (app.saver.version(), app.plugin_host.generation());
        let b = &mut app.backups;
        if !app.state.config.auto_backup {
            b.due = None;
        } else if b.due.is_none() || b.revision != revision {
            b.due = Some(now + Duration::from_secs(3));
        }
        b.revision = revision;
        if let Some((job, _)) = &b.work {
            if !job.is_finished() {
                return Some(now + Duration::from_millis(200));
            }
            let (job, auto) = b.work.take()?;
            let result = job
                .join()
                .unwrap_or_else(|_| Err(anyhow::anyhow!("备份线程中断")));
            self.backup_result(result, auto);
            return self.poll_backups(now);
        }
        if b.capture.is_none() {
            let action = if let Some(action) = b.queue.pop_front() {
                action
            } else if b.due.is_some_and(|d| d <= now) {
                b.due = Some(now + Duration::from_secs(30));
                Action::Automatic
            } else {
                return b.due;
            };
            if let Some(s) = self.popups.settings.as_mut() {
                if matches!(action, Action::Import(_)) {
                    s.state.active_page = SettingsPage::Backup
                }
                s.state.backup_busy = !matches!(action, Action::Automatic);
                s.popup.schedule_at(now);
            }
            let mut pending = vec![];
            if matches!(
                action,
                Action::Automatic | Action::Create(_) | Action::Restore(_)
            ) && let Some(pages) = &self.pages
            {
                for (plugin, cat, path) in pages.pages.storage_targets() {
                    let (tx, rx) = bounded(1);
                    let wake = self.proxy.clone();
                    let result =
                        pages
                            .pages
                            .extract_live_local_storage(&plugin, &cat, move |entries| {
                                let result = (|| -> Result<()> {
                                    let entries = entries
                                        .map_err(|e| anyhow::anyhow!("{e}"))?
                                        .into_iter()
                                        .collect::<Vec<_>>();
                                    let raw = serde_json::to_vec(
                                        &serde_json::json!({"entries":entries}),
                                    )?;
                                    ensure!(raw.len() <= 16 * 1024 * 1024, "网页存储超过 16 MiB");
                                    if let Some(parent) = path.parent() {
                                        std::fs::create_dir_all(parent)?
                                    }
                                    if std::fs::read(&path).ok().as_ref() != Some(&raw) {
                                        let tmp = path.with_extension("json.tmp");
                                        std::fs::write(&tmp, &raw)?;
                                        std::fs::rename(tmp, path)?;
                                    }
                                    Ok(())
                                })();
                                let _ = tx.send(result);
                                let _ = wake.send_event(UserEvent::BackgroundWake);
                            });
                    if result.is_err() {
                        self.backup_result(
                            Err(anyhow::anyhow!("无法捕获网页存储")),
                            matches!(action, Action::Automatic),
                        );
                        return Some(now + Duration::from_millis(30));
                    }
                    pending.push(rx)
                }
            }
            b.capture = Some(Capture {
                action,
                pending,
                deadline: now + Duration::from_secs(10),
            });
        }
        let cap = b.capture.as_mut()?;
        while let Some(rx) = cap.pending.last() {
            match rx.try_recv() {
                Ok(Ok(())) => {
                    cap.pending.pop();
                }
                Err(crossbeam_channel::TryRecvError::Empty) if now < cap.deadline => {
                    return Some(cap.deadline);
                }
                other => {
                    let err = other
                        .ok()
                        .and_then(Result::err)
                        .unwrap_or_else(|| anyhow::anyhow!("网页快照失败或超时"));
                    let automatic = matches!(cap.action, Action::Automatic);
                    b.capture = None;
                    self.backup_result(Err(err), automatic);
                    return Some(now + Duration::from_millis(50));
                }
            }
        }
        let action = b.capture.take()?.action;
        let store = b.store.clone();
        let cfg = app.state.config.clone();
        if let Action::Restore(point) = action {
            app.plugin_host.stop();
            self.pages = None;
            if let Some(host) = &mut self.host {
                host.release_page_layers()
            }
            let result = store.lock().restore(point.as_ref(), &cfg, |next| {
                app.saver.save_now_checked(next).map_err(anyhow::Error::msg)
            });
            app.plugin_host.resume_after_restore();
            self.pages = Some(CategoryPages::new(app, self.proxy.clone()));
            let result = result.and_then(|restored| {
                app.state.config = restored;
                app.state.active_category_id = None;
                app.state.folder.close_now();
                app.state.search.reset();
                app.state.attach_plugin_host(app.plugin_host.clone());
                set_language(&app.state.config.language);
                if std::env::var_os("LAUNCHPAD_NO_REGISTER").is_none() {
                    lp_platform::startup::set_enabled_async(
                        app.state.config.auto_start,
                        app.state.config.auto_start_as_administrator,
                    );
                    let _ = app.reregister_hotkeys();
                }
                let ctx = app.main_ctx.clone();
                app.refresh_main_after_settings(&ctx);
                app.apply_position_from_config();
                self.popups.theme_center = None;
                if let Some(s) = self.popups.settings.as_mut() {
                    s.state.selected_hotkey_cat_id = None;
                    s.state.selected_manage_cat_id = None;
                    s.state.plugin_setting_bufs.clear();
                    s.state.refresh_text_for_language();
                    s.state.notice = Some((
                        t("恢复完成").into(),
                        t("配置与插件已恢复。恢复前的状态已保存为备份点。").into(),
                    ));
                    s.popup
                        .sync_backdrop(&app.state.config, app.env.system_dark);
                }
                store.lock().list()
            });
            self.backup_result(result, false);
            return Some(now + Duration::from_millis(50));
        }
        let auto = matches!(action, Action::Automatic);
        let wake = self.proxy.clone();
        let job = std::thread::Builder::new()
            .name("lp-backup".into())
            .spawn(move || {
                let mut store = store.lock();
                let result = (|| {
                    match action {
                        Action::List => {}
                        Action::Automatic => {
                            store.automatic(&cfg)?;
                        }
                        Action::Create(name) => {
                            store.create(&cfg, &name)?;
                        }
                        Action::Import(path) => {
                            store.import(&path)?;
                        }
                        Action::Export(p, path) => store.export(&p, &path)?,
                        Action::Update(p) => store.update(&p)?,
                        Action::Delete(p) => store.delete(&p)?,
                        Action::Restore(_) => unreachable!(),
                    }
                    store.list()
                })();
                let _ = wake.send_event(UserEvent::BackgroundWake);
                result
            });
        match job {
            Ok(job) => b.work = Some((job, auto)),
            Err(e) => self.backup_result(Err(e.into()), auto),
        }
        Some(now + Duration::from_millis(150))
    }
}
