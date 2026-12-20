use super::{Inbox, Signal};
use crate::pages::{Resource, ResourceError};
use std::rc::{Rc, Weak};
use webview2_com::{Microsoft::Web::WebView2::Win32::*, *};
use windows_webview::{
    Win32::UI::Shell::SHCreateMemStream,
    core::{BOOL, HSTRING, Interface, PWSTR, Result as ComResult, w},
};

fn string(read: impl FnOnce(*mut PWSTR) -> ComResult<()>) -> ComResult<String> {
    let mut value = PWSTR::null();
    read(&mut value)?;
    Ok(take_pwstr(value))
}

/// A 403 is already in place before a request leaves the synchronous callback.
/// Dropping the owner, including on shutdown, always completes the deferral.
pub(super) struct Deferred {
    args: ICoreWebView2WebResourceRequestedEventArgs,
    deferral: ICoreWebView2Deferral,
}

impl Deferred {
    pub fn answer(
        self,
        env: &ICoreWebView2Environment3,
        result: std::result::Result<Resource, ResourceError>,
    ) -> ComResult<()> {
        // SAFETY: request and stream belong to this STA, SHCreateMemStream copies
        // the bounded input, and Complete runs after SetResponse.
        unsafe {
            let response = match result {
                Ok(resource) => {
                    let stream = SHCreateMemStream(Some(&resource.bytes))
                        .ok_or_else(windows_webview::core::Error::empty)?;
                    env.CreateWebResourceResponse(
                        &stream,
                        200,
                        w!("OK"),
                        &HSTRING::from(resource.headers()),
                    )?
                }
                Err(ResourceError::Blocked) => return Ok(()),
                Err(ResourceError::Limit) => env.CreateWebResourceResponse(
                    None,
                    429,
                    w!("Resource limit"),
                    w!("Content-Security-Policy: default-src 'none'"),
                )?,
            };
            self.args.SetResponse(&response)
        }
    }
}

impl Drop for Deferred {
    fn drop(&mut self) {
        // SAFETY: the unique owner runs on the callback thread.
        unsafe {
            let _ = self.deferral.Complete();
        }
    }
}

fn post(queue: &Weak<Inbox>, event: Signal) {
    if let Some(queue) = queue.upgrade() {
        queue.push(event);
    }
}

pub(super) fn register(
    core: &ICoreWebView2_22,
    env: &ICoreWebView2Environment3,
    origin: &str,
    restore: &str,
    inbox: &Rc<Inbox>,
) -> ComResult<()> {
    let prefix = format!("{origin}/");
    let mut token = 0;
    // SAFETY: handlers are registered on the UI STA, owned by the controller,
    // and use weak references back to the page. No navigation until all succeed.
    unsafe {
        let settings = core.Settings()?.cast::<ICoreWebView2Settings6>()?;
        settings.SetAreHostObjectsAllowed(false)?;
        settings.SetAreDevToolsEnabled(false)?;
        settings.SetAreDefaultContextMenusEnabled(false)?;
        settings.SetAreBrowserAcceleratorKeysEnabled(false)?;
        settings.SetIsStatusBarEnabled(false)?;
        settings.SetIsPasswordAutosaveEnabled(false)?;
        settings.SetIsGeneralAutofillEnabled(false)?;
        settings.SetIsBuiltInErrorPageEnabled(false)?;
        settings.SetAreDefaultScriptDialogsEnabled(false)?;
        settings.SetIsSwipeNavigationEnabled(false)?;

        core.add_PermissionRequested(
            &PermissionRequestedEventHandler::create(Box::new(|_, args| {
                if let Some(args) = args {
                    args.SetState(COREWEBVIEW2_PERMISSION_STATE_DENY)?;
                }
                Ok(())
            })),
            &mut token,
        )?;
        core.add_NewWindowRequested(
            &NewWindowRequestedEventHandler::create(Box::new(|_, args| {
                if let Some(args) = args {
                    args.SetHandled(true)?;
                }
                Ok(())
            })),
            &mut token,
        )?;
        core.add_DownloadStarting(
            &DownloadStartingEventHandler::create(Box::new(|_, args| {
                if let Some(args) = args {
                    args.SetCancel(true)?;
                    args.SetHandled(true)?;
                }
                Ok(())
            })),
            &mut token,
        )?;
        core.add_FrameNavigationStarting(
            &NavigationStartingEventHandler::create(Box::new(|_, args| {
                if let Some(args) = args {
                    args.SetCancel(true)?;
                }
                Ok(())
            })),
            &mut token,
        )?;
        core.add_NavigationStarting(
            &NavigationStartingEventHandler::create(Box::new(move |_, args| {
                if let Some(args) = args {
                    let valid = string(|s| args.Uri(s)).is_ok_and(|uri| uri.starts_with(&prefix));
                    if !valid {
                        args.SetCancel(true)?;
                    }
                }
                Ok(())
            })),
            &mut token,
        )?;

        let q = Rc::downgrade(inbox);
        let env = env.clone();
        core.AddWebResourceRequestedFilterWithRequestSourceKinds(
            w!("*"),
            COREWEBVIEW2_WEB_RESOURCE_CONTEXT_ALL,
            COREWEBVIEW2_WEB_RESOURCE_REQUEST_SOURCE_KINDS_ALL,
        )?;
        core.add_WebResourceRequested(
            &WebResourceRequestedEventHandler::create(Box::new(move |_, args| {
                let Some(args) = args else { return Ok(()) };
                let denied = env.CreateWebResourceResponse(
                    None,
                    403,
                    w!("Blocked"),
                    w!("Content-Security-Policy: default-src 'none'"),
                )?;
                args.SetResponse(&denied)?;
                let Some(inbox) = q.upgrade().filter(|q| q.active.get()) else {
                    return Ok(());
                };
                let request = args.Request()?;
                let method = string(|s| request.Method(s))?;
                let url = string(|s| request.Uri(s))?;
                if method != "GET" || url.len() > 8192 {
                    return Ok(());
                }
                let deferral = args.GetDeferral()?;
                inbox.push(Signal::Resource(url, Deferred { args, deferral }));
                Ok(())
            })),
            &mut token,
        )?;
        let q = Rc::downgrade(inbox);
        core.add_WebMessageReceived(
            &WebMessageReceivedEventHandler::create(Box::new(move |_, args| {
                if let Some(args) = args
                    && let Some(inbox) = q.upgrade().filter(|q| q.active.get())
                {
                    let body = string(|s| args.WebMessageAsJson(s))?;
                    if body.encode_utf16().take(2049).count() <= 2048 {
                        inbox.push(Signal::Message(string(|s| args.Source(s))?, body));
                    }
                }
                Ok(())
            })),
            &mut token,
        )?;
        let q = Rc::downgrade(inbox);
        core.add_NavigationCompleted(
            &NavigationCompletedEventHandler::create(Box::new(move |_, args| {
                let success = args.is_some_and(|a| {
                    let mut ok = BOOL::default();
                    let mut status = 0;
                    a.IsSuccess(&mut ok).is_ok()
                        && ok.as_bool()
                        && a.cast::<ICoreWebView2NavigationCompletedEventArgs2>()
                            .and_then(|a| a.HttpStatusCode(&mut status))
                            .is_ok()
                        && (200..400).contains(&status)
                });
                post(
                    &q,
                    if success {
                        Signal::Loaded
                    } else {
                        Signal::Failed
                    },
                );
                Ok(())
            })),
            &mut token,
        )?;
        let q = Rc::downgrade(inbox);
        core.add_ProcessFailed(
            &ProcessFailedEventHandler::create(Box::new(move |_, _| {
                post(&q, Signal::Failed);
                Ok(())
            })),
            &mut token,
        )?;
        let q = Rc::downgrade(inbox);
        core.AddScriptToExecuteOnDocumentCreated(
            &HSTRING::from(format!("{}{}", "for(const name of ['RTCPeerConnection','webkitRTCPeerConnection'])Object.defineProperty(window,name,{value:undefined,writable:false,configurable:false});",restore)),
            &AddScriptToExecuteOnDocumentCreatedCompletedHandler::create(Box::new(move|status,_|{
                post(&q,if status.is_ok(){Signal::Secured}else{Signal::Failed});
                Ok(())
            })),
        )?;
    }
    Ok(())
}
