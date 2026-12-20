#[cfg(windows)]
mod renderer;
#[cfg(windows)]
mod surface;
#[cfg(windows)]
mod window_host;

#[cfg(windows)]
pub use renderer::{Renderer, WindowTextures, register_native_texture, video_device};
#[cfg(windows)]
pub use surface::{PageLayers, PresentOutcome, SurfaceTarget};
#[cfg(windows)]
pub use window_host::{
    FrameOutput, HostEventOutcome, WindowHost, begin_page_overlay, default_window_attributes,
};
