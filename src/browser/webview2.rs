#[cfg(windows)]
mod imp {
    use crate::cache;
    use raw_window_handle::{HasWindowHandle, RawWindowHandle, Win32WindowHandle, WindowHandle};
    use serde::Deserialize;
    use std::ffi::c_void;
    use std::num::NonZeroIsize;
    use std::path::PathBuf;
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::sync::{Arc, Mutex};
    use webview2_com::Microsoft::Web::WebView2::Win32::*;
    use webview2_com::*;
    use windows::Win32::Foundation::{HWND, RECT};
    use windows::Win32::System::Com::{COINIT_APARTMENTTHREADED, CoInitializeEx};
    use windows::core::{HSTRING, PCWSTR, PWSTR};

    thread_local! {
        static READY_WV: std::cell::RefCell<Option<(ICoreWebView2Controller, ICoreWebView2)>> =
            const { std::cell::RefCell::new(None) };
    }

    const BROWSER_INIT_SCRIPT: &str = r#"
(function () {
  if (window.__PPS_DRAG_HOOKED__) return;
  window.__PPS_DRAG_HOOKED__ = true;

  function postHost(msg) {
    if (window.chrome && window.chrome.webview && typeof window.chrome.webview.postMessage === "function") {
      window.chrome.webview.postMessage(JSON.stringify(msg));
    }
  }

  function findImg(target) {
    if (!target || !(target instanceof Element)) return null;
    if (target.tagName === "IMG") return target;
    const closest = target.closest("img");
    if (closest) return closest;
    const picture = target.closest("picture");
    if (picture) return picture.querySelector("img");
    return null;
  }

  function imgToBase64(img) {
    try {
      const w = img.naturalWidth || img.width;
      const h = img.naturalHeight || img.height;
      if (!w || !h) return null;
      const c = document.createElement("canvas");
      c.width = Math.min(w, 4096);
      c.height = Math.min(h, 4096);
      const ctx = c.getContext("2d");
      if (!ctx) return null;
      ctx.drawImage(img, 0, 0, c.width, c.height);
      return c.toDataURL("image/png");
    } catch {
      return null;
    }
  }

  let activeDrag = false;

  document.addEventListener("dragstart", function (e) {
    if (activeDrag) {
      e.preventDefault();
      e.stopPropagation();
    }
  }, true);

  document.addEventListener("pointerdown", function (e) {
    if (e.button !== 0) return;
    const img = findImg(e.target);
    if (!img) return;
    const src = img.currentSrc || img.src || "";
    if (!src) return;

    const startX = e.clientX;
    const startY = e.clientY;
    let triggered = false;

    function onMove(me) {
      if (triggered) return;
      if (Math.hypot(me.clientX - startX, me.clientY - startY) < 7) return;
      triggered = true;
      cleanup();

      activeDrag = true;
      const title = (img.alt || document.title || "web-image").trim().slice(0, 80);
      if (src.startsWith("data:image/") || src.startsWith("blob:")) {
        const b64 = src.startsWith("data:image/") ? src : imgToBase64(img);
        if (b64) {
          postHost({ kind: "drag-image", url: null, dataBase64: b64, title: title });
        }
      } else {
        const fallbackB64 = imgToBase64(img);
        postHost({ kind: "drag-image", url: src, dataBase64: fallbackB64, title: title });
      }
      setTimeout(function () { activeDrag = false; }, 350);
    }

    function cleanup() {
      window.removeEventListener("pointermove", onMove, true);
      window.removeEventListener("pointerup", cleanup, true);
      window.removeEventListener("pointercancel", cleanup, true);
    }

    window.addEventListener("pointermove", onMove, true);
    window.addEventListener("pointerup", cleanup, true);
    window.addEventListener("pointercancel", cleanup, true);
  }, true);

  // Custom OpenCode-styled right-click menu + Save to editor bin.
  let ppsMenu = null;
  function closePpsMenu() {
    if (ppsMenu && ppsMenu.parentNode) ppsMenu.parentNode.removeChild(ppsMenu);
    ppsMenu = null;
  }
  function makeItem(label, onClick) {
    const el = document.createElement("button");
    el.type = "button";
    el.textContent = label;
    el.style.cssText = "display:flex;align-items:center;width:100%;height:28px;padding:0 10px;border:0;border-radius:5px;background:transparent;color:#f3f3f3;font:500 12px/1 'Inter',system-ui,sans-serif;text-align:left;cursor:pointer;white-space:nowrap;";
    el.addEventListener("mouseenter", () => el.style.background = "rgba(255,255,255,0.08)");
    el.addEventListener("mouseleave", () => el.style.background = "transparent");
    el.addEventListener("click", (ev) => { ev.stopPropagation(); closePpsMenu(); onClick(); });
    return el;
  }
  function makeSep() {
    const s = document.createElement("div");
    s.style.cssText = "height:1px;margin:4px 6px;background:rgba(255,255,255,0.08);";
    return s;
  }
  document.addEventListener("contextmenu", function (e) {
    e.preventDefault();
    closePpsMenu();
    const img = findImg(e.target);
    const link = e.target && e.target.closest ? e.target.closest("a[href]") : null;
    const menu = document.createElement("div");
    menu.style.cssText = "position:fixed;z-index:2147483647;min-width:190px;padding:4px;border-radius:8px;background:#18181b;border:1px solid rgba(255,255,255,0.12);box-shadow:0 10px 28px rgba(0,0,0,0.45);";
    if (img) {
      const src = img.currentSrc || img.src || "";
      const title = (img.alt || document.title || "web-image").trim().slice(0, 80);
      menu.appendChild(makeItem("Save image to editor bin", () => {
        if (src.startsWith("data:image/") || src.startsWith("blob:")) {
          const b64 = src.startsWith("data:image/") ? src : imgToBase64(img);
          if (b64) postHost({ kind: "save-to-bin", url: null, dataBase64: b64, title });
        } else {
          postHost({ kind: "save-to-bin", url: src, dataBase64: imgToBase64(img), title });
        }
      }));
      if (src) menu.appendChild(makeItem("Copy image URL", () => navigator.clipboard && navigator.clipboard.writeText(src)));
      menu.appendChild(makeSep());
    }
    if (link && link.href) {
      menu.appendChild(makeItem("Open link", () => { window.location.href = link.href; }));
      menu.appendChild(makeItem("Copy link URL", () => navigator.clipboard && navigator.clipboard.writeText(link.href)));
      menu.appendChild(makeSep());
    }
    menu.appendChild(makeItem("Back", () => history.back()));
    menu.appendChild(makeItem("Forward", () => history.forward()));
    menu.appendChild(makeItem("Reload", () => location.reload()));
    menu.appendChild(makeSep());
    menu.appendChild(makeItem("Copy page URL", () => navigator.clipboard && navigator.clipboard.writeText(location.href)));
    document.documentElement.appendChild(menu);
    const mw = menu.offsetWidth || 200;
    const mh = menu.offsetHeight || 160;
    const x = Math.min(e.clientX, Math.max(8, window.innerWidth - mw - 8));
    const y = Math.min(e.clientY, Math.max(8, window.innerHeight - mh - 8));
    menu.style.left = x + "px";
    menu.style.top = y + "px";
    ppsMenu = menu;
  }, true);
  document.addEventListener("pointerdown", function (e) {
    if (ppsMenu && !ppsMenu.contains(e.target)) closePpsMenu();
  }, true);
  document.addEventListener("keydown", function (e) {
    if (e.key === "Escape") closePpsMenu();
  }, true);
})();
"#;

    #[derive(Debug, Clone)]
    pub enum BrowserEvent {
        UrlChanged(String),
        DownloadStarted(String),
        DownloadFinished(cache::ImportQueueItem),
        DragStarted,
        DragEnded,
        Error(String),
    }

    #[derive(Deserialize)]
    #[serde(rename_all = "camelCase")]
    struct HostMsg {
        kind: String,
        url: Option<String>,
        data_base64: Option<String>,
        title: Option<String>,
    }

    struct RawHwnd(isize);
    impl HasWindowHandle for RawHwnd {
        fn window_handle(&self) -> std::result::Result<WindowHandle<'_>, raw_window_handle::HandleError> {
            let nz = NonZeroIsize::new(self.0)
                .ok_or(raw_window_handle::HandleError::Unavailable)?;
            let handle = Win32WindowHandle::new(nz);
            Ok(unsafe { WindowHandle::borrow_raw(RawWindowHandle::Win32(handle)) })
        }
    }

    pub struct WebView2Host {
        controller: Option<ICoreWebView2Controller>,
        webview: Option<ICoreWebView2>,
        initializing: bool,
        pending_url: Option<String>,
        bounds: (i32, i32, i32, i32),
        visible: bool,
        parent_hwnd: isize,
        auto_import: Arc<AtomicBool>,
        adblock: Arc<AtomicBool>,
        override_root: Arc<Mutex<Option<String>>>,
        http: reqwest::Client,
        rt_handle: tokio::runtime::Handle,
        events: Arc<Mutex<Vec<BrowserEvent>>>,
        waker: Option<rune::Waker>,
    }

    impl WebView2Host {
        pub fn new(
            auto_import: Arc<AtomicBool>,
            adblock: Arc<AtomicBool>,
            override_root: Arc<Mutex<Option<String>>>,
            http: reqwest::Client,
            rt_handle: tokio::runtime::Handle,
        ) -> Self {
            Self {
                controller: None,
                webview: None,
                initializing: false,
                pending_url: None,
                bounds: (0, 0, 400, 400),
                visible: false,
                parent_hwnd: 0,
                auto_import,
                adblock,
                override_root,
                http,
                rt_handle,
                events: Arc::new(Mutex::new(Vec::new())),
                waker: None,
            }
        }

        pub fn set_waker(&mut self, waker: rune::Waker) {
            self.waker = Some(waker);
        }

        pub fn drain_events(&self) -> Vec<BrowserEvent> {
            if let Ok(mut g) = self.events.lock() {
                std::mem::take(&mut *g)
            } else {
                Vec::new()
            }
        }

        pub fn ensure_init(&mut self, parent_hwnd: *mut c_void, initial_url: &str) {
            if self.controller.is_some() || self.initializing || parent_hwnd.is_null() {
                return;
            }
            self.initializing = true;
            self.parent_hwnd = parent_hwnd as isize;
            self.pending_url = Some(initial_url.to_string());

            let hwnd = HWND(parent_hwnd);
            let user_data = cache::app_data_root(None).join("WebView2");
            let _ = std::fs::create_dir_all(&user_data);
            let user_data_h = HSTRING::from(user_data.as_os_str());

            unsafe {
                let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
            }

            let events_for_env = self.events.clone();
            let waker_for_env = self.waker.clone();

            // Store initialized controller/webview back via thread-local slot on the STA UI thread.
            let auto_import = self.auto_import.clone();
            let adblock = self.adblock.clone();
            let override_root = self.override_root.clone();
            let http = self.http.clone();
            let rt_handle = self.rt_handle.clone();
            let parent_isize = self.parent_hwnd;

            let res = unsafe {
                CreateCoreWebView2EnvironmentWithOptions(
                    PCWSTR::null(),
                    PCWSTR(user_data_h.as_ptr()),
                    None,
                    &CreateCoreWebView2EnvironmentCompletedHandler::create(Box::new(
                        move |err, env| {
                            if let Err(e) = err {
                                push_event(&events_for_env, &waker_for_env, BrowserEvent::Error(format!("WebView2 init: {e}")));
                                return Ok(());
                            }
                            let Some(env) = env else { return Ok(()); };
                            let events2 = events_for_env.clone();
                            let waker2 = waker_for_env.clone();
                            let auto_import2 = auto_import.clone();
                            let adblock2 = adblock.clone();
                            let override_root2 = override_root.clone();
                            let http2 = http.clone();
                            let rt_handle2 = rt_handle.clone();

                            let _ = env.CreateCoreWebView2Controller(
                                hwnd,
                                &CreateCoreWebView2ControllerCompletedHandler::create(Box::new(
                                    move |err, ctrl| {
                                        if let Err(e) = err {
                                            push_event(&events2, &waker2, BrowserEvent::Error(format!("WebView2 controller: {e}")));
                                            return Ok(());
                                        }
                                        let Some(ctrl) = ctrl else { return Ok(()); };
                                        let Ok(wv) = ctrl.CoreWebView2() else {
                                            return Ok(());
                                        };
                                        configure_webview(
                                            &wv,
                                            parent_isize,
                                            auto_import2.clone(),
                                            adblock2.clone(),
                                            override_root2.clone(),
                                            http2.clone(),
                                            rt_handle2.clone(),
                                            events2.clone(),
                                            waker2.clone(),
                                        );
                                        READY_WV.with(|cell| {
                                            *cell.borrow_mut() = Some((ctrl, wv));
                                        });
                                        if let Some(w) = &waker2 {
                                            w();
                                        }
                                        Ok(())
                                    },
                                )),
                            );
                            Ok(())
                        },
                    )),
                )
            };

            if let Err(e) = res {
                self.initializing = false;
                push_event(&self.events, &self.waker, BrowserEvent::Error(format!("WebView2 unavailable: {e}")));
            }
        }

        pub fn poll_attach(&mut self) -> bool {
            if self.controller.is_some() {
                return false;
            }
            let taken = READY_WV.with(|cell| cell.borrow_mut().take());
            let Some((ctrl, wv)) = taken else {
                return false;
            };
            self.initializing = false;
            self.controller = Some(ctrl);
            self.webview = Some(wv);
            self.apply_bounds_and_visibility();
            if let Some(url) = self.pending_url.take() {
                self.navigate(&url);
            }
            true
        }

        pub fn navigate(&mut self, url: &str) {
            if let Some(wv) = &self.webview {
                let h = HSTRING::from(url);
                let _ = unsafe { wv.Navigate(PCWSTR(h.as_ptr())) };
            } else {
                self.pending_url = Some(url.to_string());
            }
        }

        pub fn go_back(&self) {
            if let Some(wv) = &self.webview {
                let _ = unsafe { wv.GoBack() };
            }
        }

        pub fn go_forward(&self) {
            if let Some(wv) = &self.webview {
                let _ = unsafe { wv.GoForward() };
            }
        }

        pub fn reload(&self) {
            if let Some(wv) = &self.webview {
                let _ = unsafe { wv.Reload() };
            }
        }

        pub fn set_bounds_and_visible(&mut self, bounds: (i32, i32, i32, i32), visible: bool) {
            if self.bounds == bounds && self.visible == visible {
                return;
            }
            self.bounds = bounds;
            self.visible = visible;
            self.apply_bounds_and_visibility();
        }

        pub fn current_bounds(&self) -> (i32, i32, i32, i32) {
            self.bounds
        }

        pub fn is_ready(&self) -> bool {
            self.webview.is_some()
        }

        pub fn inject_cookies(
            &self,
            cookies: &[crate::browser::cookies::ImportedCookie],
        ) -> std::result::Result<usize, String> {
            let Some(wv) = &self.webview else {
                return Err("Browser is not initialized yet — open Browser tab once first".to_string());
            };
            let wv2: ICoreWebView2_2 = windows::core::Interface::cast(wv)
                .map_err(|e| format!("WebView2_2 unavailable: {e}"))?;
            let manager = unsafe { wv2.CookieManager() }
                .map_err(|e| format!("CookieManager unavailable: {e}"))?;

            let mut added = 0usize;
            for c in cookies {
                let name_h = HSTRING::from(&c.name);
                let val_h = HSTRING::from(&c.value);
                let dom_h = HSTRING::from(&c.domain);
                let path_h = HSTRING::from(&c.path);
                let Ok(cookie) = (unsafe {
                    manager.CreateCookie(
                        PCWSTR(name_h.as_ptr()),
                        PCWSTR(val_h.as_ptr()),
                        PCWSTR(dom_h.as_ptr()),
                        PCWSTR(path_h.as_ptr()),
                    )
                }) else {
                    continue;
                };
                unsafe {
                    let _ = cookie.SetIsSecure(c.is_secure);
                    let _ = cookie.SetIsHttpOnly(c.is_http_only);
                    let ss = match c.same_site {
                        2 => COREWEBVIEW2_COOKIE_SAME_SITE_KIND_STRICT,
                        1 => COREWEBVIEW2_COOKIE_SAME_SITE_KIND_LAX,
                        _ => COREWEBVIEW2_COOKIE_SAME_SITE_KIND_NONE,
                    };
                    let _ = cookie.SetSameSite(ss);
                    if let Some(exp) = c.expires_unix {
                        let _ = cookie.SetExpires(exp);
                    }
                    if manager.AddOrUpdateCookie(&cookie).is_ok() {
                        added += 1;
                    }
                }
            }
            Ok(added)
        }

        fn apply_bounds_and_visibility(&self) {
            let Some(ctrl) = &self.controller else { return };
            let (l, t, r, b) = self.bounds;
            unsafe {
                let _ = ctrl.SetBounds(RECT {
                    left: l,
                    top: t,
                    right: r.max(l + 1),
                    bottom: b.max(t + 1),
                });
                let _ = ctrl.SetIsVisible(self.visible);
            }
        }
    }

    // ICoreWebView2Controller & ICoreWebView2 are only ever mutated on the UI thread via WebView2Host
    unsafe impl Send for WebView2Host {}

    fn push_event(
        events: &Arc<Mutex<Vec<BrowserEvent>>>,
        waker: &Option<rune::Waker>,
        ev: BrowserEvent,
    ) {
        if let Ok(mut g) = events.lock() {
            g.push(ev);
        }
        if let Some(w) = waker {
            w();
        }
    }

    const AD_TRACKER_HOSTS: &[&str] = &[
        "doubleclick.net",
        "googlesyndication.com",
        "googleadservices.com",
        "googletagmanager.com",
        "google-analytics.com",
        "adservice.google.com",
        "pagead2.googlesyndication.com",
        "taboola.com",
        "outbrain.com",
        "criteo.com",
        "criteo.net",
        "adnxs.com",
        "pubmatic.com",
        "rubiconproject.com",
        "openx.net",
        "scorecardresearch.com",
        "hotjar.com",
        "clarity.ms",
        "mixpanel.com",
        "amplitude.com",
        "quantserve.com",
        "popads.net",
        "popcash.net",
        "propellerads.com",
        "mgid.com",
        "revcontent.com",
        "amazon-adsystem.com",
        "media.net",
        "adsrvr.org",
    ];

    fn is_blocked_tracker_url(url: &str) -> bool {
        let lower = url.to_lowercase();
        let Ok(parsed) = reqwest::Url::parse(&lower) else {
            return false;
        };
        let Some(host) = parsed.host_str() else {
            return false;
        };
        AD_TRACKER_HOSTS
            .iter()
            .any(|bad| host == *bad || host.ends_with(&format!(".{bad}")))
    }

    #[allow(clippy::too_many_arguments)]
    fn configure_webview(
        wv: &ICoreWebView2,
        parent_hwnd: isize,
        auto_import: Arc<AtomicBool>,
        adblock: Arc<AtomicBool>,
        override_root: Arc<Mutex<Option<String>>>,
        http: reqwest::Client,
        rt_handle: tokio::runtime::Handle,
        events: Arc<Mutex<Vec<BrowserEvent>>>,
        waker: Option<rune::Waker>,
    ) {
        let script_h = HSTRING::from(BROWSER_INIT_SCRIPT);
        let _ = unsafe {
            wv.AddScriptToExecuteOnDocumentCreated(PCWSTR(script_h.as_ptr()), None)
        };

        // Block known ad/tracker domains when enabled.
        let filter_all = HSTRING::from("*");
        let _ = unsafe {
            wv.AddWebResourceRequestedFilter(
                PCWSTR(filter_all.as_ptr()),
                COREWEBVIEW2_WEB_RESOURCE_CONTEXT_ALL,
            )
        };
        let adblock_req = adblock.clone();
        let mut req_token = 0i64;
        let _ = unsafe {
            wv.add_WebResourceRequested(
                &WebResourceRequestedEventHandler::create(Box::new(move |sender, args| {
                    if !adblock_req.load(Ordering::Relaxed) {
                        return Ok(());
                    }
                    let (Some(wv), Some(args)) = (sender, args) else {
                        return Ok(());
                    };
                    let Ok(req) = args.Request() else { return Ok(()); };
                    let mut uri = PWSTR::null();
                    if req.Uri(&mut uri).is_ok() && !uri.is_null() {
                        if let Ok(u) = uri.to_string() {
                            if is_blocked_tracker_url(&u) {
                                if let Ok(wv2) = windows::core::Interface::cast::<ICoreWebView2_2>(&wv) {
                                    if let Ok(env) = wv2.Environment() {
                                        let headers = HSTRING::from("Content-Type: text/plain");
                                        let reason = HSTRING::from("Blocked");
                                        if let Ok(resp) = env.CreateWebResourceResponse(
                                            None,
                                            204,
                                            PCWSTR(reason.as_ptr()),
                                            PCWSTR(headers.as_ptr()),
                                        ) {
                                            let _ = args.SetResponse(&resp);
                                        }
                                    }
                                }
                            }
                        }
                    }
                    Ok(())
                })),
                &mut req_token,
            )
        };

        // Suppress ad popups & open legitimate _blank links inside the same panel.
        let adblock_popup = adblock;
        let mut nw_token = 0i64;
        let _ = unsafe {
            wv.add_NewWindowRequested(
                &NewWindowRequestedEventHandler::create(Box::new(move |sender, args| {
                    let Some(args) = args else { return Ok(()); };
                    let mut uri = PWSTR::null();
                    let url = if args.Uri(&mut uri).is_ok() && !uri.is_null() {
                        uri.to_string().unwrap_or_default()
                    } else {
                        String::new()
                    };
                    let _ = args.SetHandled(true);
                    if adblock_popup.load(Ordering::Relaxed) && is_blocked_tracker_url(&url) {
                        return Ok(());
                    }
                    if let Some(wv) = sender {
                        if url.starts_with("http://") || url.starts_with("https://") {
                            let h = HSTRING::from(url);
                            let _ = wv.Navigate(PCWSTR(h.as_ptr()));
                        }
                    }
                    Ok(())
                })),
                &mut nw_token,
            )
        };

        // Track URL changes
        let ev_nav = events.clone();
        let wk_nav = waker.clone();
        let mut token = 0i64;
        let _ = unsafe {
            wv.add_SourceChanged(
                &SourceChangedEventHandler::create(Box::new(move |sender, _| {
                    if let Some(wv) = sender {
                        let mut uri = PWSTR::null();
                        if wv.Source(&mut uri).is_ok() && !uri.is_null() {
                            if let Ok(s) = uri.to_string() {
                                push_event(&ev_nav, &wk_nav, BrowserEvent::UrlChanged(s));
                            }
                        }
                    }
                    Ok(())
                })),
                &mut token,
            )
        };

        // Intercept drag-image messages from injected page script
        let ev_msg = events.clone();
        let wk_msg = waker.clone();
        let root_msg = override_root.clone();
        let http_msg = http.clone();
        let rt_msg = rt_handle.clone();
        let mut msg_token = 0i64;
        let _ = unsafe {
            wv.add_WebMessageReceived(
                &WebMessageReceivedEventHandler::create(Box::new(move |_, args| {
                    let Some(args) = args else { return Ok(()); };
                    let mut raw = PWSTR::null();
                    if args.TryGetWebMessageAsString(&mut raw).is_ok() && !raw.is_null() {
                        if let Ok(json_str) = raw.to_string() {
                            if let Ok(msg) = serde_json::from_str::<HostMsg>(&json_str) {
                                if msg.kind == "drag-image" {
                                    handle_drag_message(
                                        msg,
                                        parent_hwnd,
                                        &root_msg,
                                        &http_msg,
                                        &rt_msg,
                                        &ev_msg,
                                        &wk_msg,
                                    );
                                } else if msg.kind == "save-to-bin" {
                                    handle_save_to_bin_message(
                                        msg,
                                        &root_msg,
                                        &http_msg,
                                        &rt_msg,
                                        &ev_msg,
                                        &wk_msg,
                                    );
                                }
                            }
                        }
                    }
                    Ok(())
                })),
                &mut msg_token,
            )
        };

        // Intercept downloads for Premiere Pro auto-import
        if let Ok(wv4) = windows::core::Interface::cast::<ICoreWebView2_4>(wv) {
            let ev_dl = events;
            let wk_dl = waker;
            let mut dl_token = 0i64;
            let _ = unsafe {
                wv4.add_DownloadStarting(
                    &DownloadStartingEventHandler::create(Box::new(move |_, args| {
                        let Some(args) = args else { return Ok(()); };
                        let Ok(op) = args.DownloadOperation() else { return Ok(()); };

                        let root_opt = override_root.lock().ok().and_then(|g| g.clone());
                        let dl_dir = cache::resolve_downloads_dir(root_opt.as_deref());
                        let _ = std::fs::create_dir_all(&dl_dir);

                        let mut path_ptr = PWSTR::null();
                        let suggested = if args.ResultFilePath(&mut path_ptr).is_ok() && !path_ptr.is_null() {
                            let full = path_ptr.to_string().unwrap_or_default();
                            PathBuf::from(&full)
                                .file_name()
                                .and_then(|s| s.to_str())
                                .unwrap_or("download.bin")
                                .to_string()
                        } else {
                            "download.bin".to_string()
                        };

                        let target = cache::unique_download_path(&dl_dir, &suggested);
                        let file_name = target
                            .file_name()
                            .and_then(|s| s.to_str())
                            .unwrap_or(&suggested)
                            .to_string();
                        let target_h = HSTRING::from(target.as_os_str());
                        let _ = args.SetResultFilePath(PCWSTR(target_h.as_ptr()));
                        push_event(&ev_dl, &wk_dl, BrowserEvent::DownloadStarted(file_name));

                        let ev_done = ev_dl.clone();
                        let wk_done = wk_dl.clone();
                        let auto = auto_import.clone();
                        let dl_dir_done = dl_dir.clone();
                        let target_done = target.clone();
                        let mut st_token = 0i64;
                        let _ = op.add_StateChanged(
                            &StateChangedEventHandler::create(Box::new(move |sender, _| {
                                let Some(op) = sender else { return Ok(()); };
                                let mut state = COREWEBVIEW2_DOWNLOAD_STATE_IN_PROGRESS;
                                if op.State(&mut state).is_ok()
                                    && state == COREWEBVIEW2_DOWNLOAD_STATE_COMPLETED
                                {
                                    if let Some(item) = cache::enqueue_premiere_import(
                                        &dl_dir_done,
                                        &target_done,
                                        auto.load(Ordering::Relaxed),
                                    ) {
                                        push_event(
                                            &ev_done,
                                            &wk_done,
                                            BrowserEvent::DownloadFinished(item),
                                        );
                                    }
                                }
                                Ok(())
                            })),
                            &mut st_token,
                        );
                        Ok(())
                    })),
                    &mut dl_token,
                )
            };
        }
    }

    fn handle_save_to_bin_message(
        msg: HostMsg,
        override_root: &Arc<Mutex<Option<String>>>,
        http: &reqwest::Client,
        rt: &tokio::runtime::Handle,
        events: &Arc<Mutex<Vec<BrowserEvent>>>,
        waker: &Option<rune::Waker>,
    ) {
        let title = msg
            .title
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| "web-image".into());
        let root_opt = override_root.lock().ok().and_then(|g| g.clone());
        let dl_dir = cache::resolve_downloads_dir(root_opt.as_deref());
        let _ = std::fs::create_dir_all(&dl_dir);
        let http = http.clone();

        let saved = rt.block_on(async move {
            if let Some(url) = msg.url.as_deref().filter(|s| !s.trim().is_empty()) {
                if let Ok(res) = cache::ensure_cached(
                    &http,
                    cache::CacheRequest {
                        sub_module: "BrowserDrops".into(),
                        url: url.to_string(),
                        thumb_url: None,
                        title: title.clone(),
                        width: 0,
                        height: 0,
                        source: "browser".into(),
                        query: "browser".into(),
                        override_root: root_opt.clone(),
                        max_cache_bytes: 500 * 1024 * 1024,
                    },
                )
                .await
                {
                    return Ok(res.local_path);
                }
            }
            if let Some(b64) = msg.data_base64.as_deref().filter(|s| !s.trim().is_empty()) {
                return cache::cache_base64_image(b64, &title, root_opt.as_deref())
                    .await
                    .map(|r| r.local_path);
            }
            Err("Could not save image".into())
        });

        match saved {
            Ok(local_path) => {
                let src = PathBuf::from(&local_path);
                let suggested = src
                    .file_name()
                    .and_then(|s| s.to_str())
                    .unwrap_or("image.png")
                    .to_string();
                let target = cache::unique_download_path(&dl_dir, &suggested);
                let final_path = if std::fs::copy(&src, &target).is_ok() {
                    target
                } else {
                    src
                };
                if let Some(item) = cache::enqueue_premiere_import(&dl_dir, &final_path, true) {
                    push_event(events, waker, BrowserEvent::DownloadFinished(item));
                }
            }
            Err(e) => push_event(events, waker, BrowserEvent::Error(e)),
        }
    }

    fn handle_drag_message(
        msg: HostMsg,
        parent_hwnd: isize,
        override_root: &Arc<Mutex<Option<String>>>,
        http: &reqwest::Client,
        rt: &tokio::runtime::Handle,
        events: &Arc<Mutex<Vec<BrowserEvent>>>,
        waker: &Option<rune::Waker>,
    ) {
        let title = msg
            .title
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| "web-image".into());
        let root_opt = override_root.lock().ok().and_then(|g| g.clone());
        let http = http.clone();

        let cached = rt.block_on(async move {
            if let Some(url) = msg.url.as_deref().filter(|s| !s.trim().is_empty()) {
                if let Ok(res) = cache::ensure_cached(
                    &http,
                    cache::CacheRequest {
                        sub_module: "BrowserDrops".into(),
                        url: url.to_string(),
                        thumb_url: None,
                        title: title.clone(),
                        width: 0,
                        height: 0,
                        source: "browser".into(),
                        query: "browser".into(),
                        override_root: root_opt.clone(),
                        max_cache_bytes: 500 * 1024 * 1024,
                    },
                )
                .await
                {
                    return Ok(res);
                }
            }
            if let Some(b64) = msg.data_base64.as_deref().filter(|s| !s.trim().is_empty()) {
                return cache::cache_base64_image(b64, &title, root_opt.as_deref()).await;
            }
            Err("Could not capture dragged browser image".into())
        });

        let Ok(res) = cached else {
            if let Err(e) = cached {
                push_event(events, waker, BrowserEvent::Error(e));
            }
            return;
        };

        let path = PathBuf::from(&res.local_path);
        if !path.exists() {
            return;
        }
        push_event(events, waker, BrowserEvent::DragStarted);
        let hwnd_wrap = RawHwnd(parent_hwnd);
        let item = drag::DragItem::Files(vec![path]);
        let preview = drag::Image::Raw(include_bytes!("../../assets/icon.png").to_vec());
        let ev_end = events.clone();
        let wk_end = waker.clone();
        if let Err(e) = drag::start_drag(
            &hwnd_wrap,
            item,
            preview,
            move |_, _| {
                push_event(&ev_end, &wk_end, BrowserEvent::DragEnded);
            },
            drag::Options::default(),
        ) {
            push_event(events, waker, BrowserEvent::DragEnded);
            push_event(events, waker, BrowserEvent::Error(format!("Drag failed: {e:?}")));
        }
    }
}

#[cfg(not(windows))]
mod imp {
    use crate::cache;
    use std::ffi::c_void;
    use std::sync::atomic::AtomicBool;
    use std::sync::{Arc, Mutex};

    #[derive(Debug, Clone)]
    pub enum BrowserEvent {
        UrlChanged(String),
        DownloadStarted(String),
        DownloadFinished(cache::ImportQueueItem),
        DragStarted,
        DragEnded,
        Error(String),
    }

    pub struct WebView2Host;
    impl WebView2Host {
        pub fn new(
            _: Arc<AtomicBool>,
            _: Arc<AtomicBool>,
            _: Arc<Mutex<Option<String>>>,
            _: reqwest::Client,
            _: tokio::runtime::Handle,
        ) -> Self {
            Self
        }
        pub fn set_waker(&mut self, _: rune::Waker) {}
        pub fn drain_events(&self) -> Vec<BrowserEvent> { Vec::new() }
        pub fn ensure_init(&mut self, _: *mut c_void, _: &str) {}
        pub fn poll_attach(&mut self) -> bool { false }
        pub fn navigate(&mut self, _: &str) {}
        pub fn go_back(&self) {}
        pub fn go_forward(&self) {}
        pub fn reload(&self) {}
        pub fn set_bounds_and_visible(&mut self, _: (i32, i32, i32, i32), _: bool) {}
        pub fn current_bounds(&self) -> (i32, i32, i32, i32) { (0, 0, 0, 0) }
        pub fn is_ready(&self) -> bool { false }
        pub fn inject_cookies(&self, _: &[crate::browser::cookies::ImportedCookie]) -> Result<usize, String> {
            Err("Cookie import is only supported on Windows".into())
        }
    }
}

pub use imp::*;
