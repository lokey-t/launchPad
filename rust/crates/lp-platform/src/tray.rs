use std::sync::Arc;

use anyhow::{Result, anyhow};
use crossbeam_channel::{Receiver, unbounded};
use tray_icon::{Icon, MouseButton, MouseButtonState, TrayIcon, TrayIconBuilder, TrayIconEvent};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TrayCommand {
    ToggleMain,
    RightClick { x_px: i32, y_px: i32 },
}

/// System tray icon wrapper (`tray-icon` without native OS popup menu;
/// right-click notifies the UI thread to open the custom themed popup window).
/// Must be created and dropped on the UI thread running the Win32 message loop.
pub struct TrayService {
    tray: TrayIcon,
    rx: Receiver<TrayCommand>,
}

impl TrayService {
    pub fn new(
        ico_bytes: &[u8],
        wake_cb: impl Fn(TrayCommand) + Send + Sync + 'static,
    ) -> Result<Self> {
        let icon = load_tray_icon(ico_bytes)?;
        let (tx, rx) = unbounded::<TrayCommand>();
        let wake = Arc::new(wake_cb);

        TrayIconEvent::set_event_handler(Some(move |event| match event {
            // Windows sends a button-up for each click, including the second of a double click.
            TrayIconEvent::Click {
                button: MouseButton::Left,
                button_state: MouseButtonState::Up,
                ..
            } => {
                let cmd = TrayCommand::ToggleMain;
                let _ = tx.send(cmd);
                wake(cmd);
            }
            TrayIconEvent::Click {
                button: MouseButton::Right,
                button_state: MouseButtonState::Up,
                position,
                ..
            } => {
                let cmd = TrayCommand::RightClick {
                    x_px: position.x.round() as i32,
                    y_px: position.y.round() as i32,
                };
                let _ = tx.send(cmd);
                wake(cmd);
            }
            _ => {}
        }));

        let tray = TrayIconBuilder::new()
            .with_tooltip("LaunchPad 应用启动器")
            .with_icon(icon)
            .with_menu_on_left_click(false)
            .build()
            .map_err(|e| anyhow!("TrayIconBuilder::build failed: {e}"))?;

        Ok(Self { tray, rx })
    }

    pub fn receiver(&self) -> &Receiver<TrayCommand> {
        &self.rx
    }

    pub fn cursor_over_icon(&self) -> bool {
        let Some((x, y)) = crate::window::cursor_position_px() else {
            return false;
        };
        self.tray.rect().is_some_and(|r| {
            (r.position.x..r.position.x + f64::from(r.size.width)).contains(&f64::from(x))
                && (r.position.y..r.position.y + f64::from(r.size.height)).contains(&f64::from(y))
        })
    }
}

impl Drop for TrayService {
    fn drop(&mut self) {
        TrayIconEvent::set_event_handler(None::<fn(TrayIconEvent)>);
    }
}

fn load_tray_icon(ico_bytes: &[u8]) -> Result<Icon> {
    let img = image::load_from_memory_with_format(ico_bytes, image::ImageFormat::Ico)
        .map_err(|e| anyhow!("decode tray icon failed: {e}"))?;
    let rgba = img.to_rgba8();
    let (w, h) = rgba.dimensions();
    Icon::from_rgba(rgba.into_raw(), w, h).map_err(|e| anyhow!("Icon::from_rgba failed: {e}"))
}
