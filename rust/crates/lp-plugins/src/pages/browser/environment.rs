use std::cell::RefCell;
use std::path::Path;
use std::rc::Rc;

use webview2_com::{
    CreateCoreWebView2EnvironmentCompletedHandler, Microsoft::Web::WebView2::Win32::*,
};
use windows_webview::core::{Error, HSTRING, Interface, Result};

use super::Wake;

type EnvResult = Result<ICoreWebView2Environment3>;

/// A warm environment owns no controllers and never runs a page script.
#[derive(Clone)]
pub(super) struct Environment(Rc<RefCell<Option<EnvResult>>>);

impl Environment {
    pub fn start(profile: &Path, wake: Wake) -> Result<Self> {
        let state = Rc::new(RefCell::new(None));
        let pending = Rc::downgrade(&state);
        let handler =
            CreateCoreWebView2EnvironmentCompletedHandler::create(Box::new(move |status, env| {
                if let Some(pending) = pending.upgrade() {
                    *pending.borrow_mut() =
                        Some(status.and_then(|_| env.ok_or_else(Error::empty)?.cast()));
                    wake();
                }
                Ok(())
            }));
        create(&HSTRING::from(profile.as_os_str()), &handler)?;
        Ok(Self(state))
    }

    pub fn result(&self) -> Option<EnvResult> {
        self.0.borrow().clone()
    }
}

#[cfg(target_env = "msvc")]
fn create(
    path: &HSTRING,
    handler: &ICoreWebView2CreateCoreWebView2EnvironmentCompletedHandler,
) -> Result<()> {
    // SAFETY: MSVC uses the SDK's static loader. The callback owns its state.
    unsafe {
        CreateCoreWebView2EnvironmentWithOptions(
            windows_webview::core::PCWSTR::null(),
            path,
            None,
            handler,
        )
    }
}

#[cfg(not(target_env = "msvc"))]
fn create(
    path: &HSTRING,
    handler: &ICoreWebView2CreateCoreWebView2EnvironmentCompletedHandler,
) -> Result<()> {
    use std::{ffi::c_void, sync::OnceLock};
    use windows::{
        Win32::System::LibraryLoader::{
            GetProcAddress, LOAD_LIBRARY_SEARCH_APPLICATION_DIR, LOAD_LIBRARY_SEARCH_SYSTEM32,
            LoadLibraryExW,
        },
        core::{s, w},
    };
    use windows_webview::core::HRESULT;
    type Create =
        unsafe extern "system" fn(*const u16, *const u16, *mut c_void, *mut c_void) -> HRESULT;
    static LOADER: OnceLock<Option<Create>> = OnceLock::new();
    // SAFETY: use the SDK export's ABI. Keep the module loaded for the process
    // lifetime. Never search a plugin directory, PATH or the working directory.
    let create = LOADER
        .get_or_init(|| unsafe {
            let dll = LoadLibraryExW(
                w!("WebView2Loader.dll"),
                None,
                LOAD_LIBRARY_SEARCH_APPLICATION_DIR | LOAD_LIBRARY_SEARCH_SYSTEM32,
            )
            .ok()?;
            let proc = GetProcAddress(dll, s!("CreateCoreWebView2EnvironmentWithOptions"))?;
            Some(std::mem::transmute::<
                unsafe extern "system" fn() -> isize,
                Create,
            >(proc))
        })
        .ok_or_else(Error::empty)?;
    // SAFETY: path and callback live through this call, the loader retains the callback.
    unsafe {
        create(
            std::ptr::null(),
            path.as_ptr(),
            std::ptr::null_mut(),
            handler.as_raw(),
        )
        .ok()
    }
}
