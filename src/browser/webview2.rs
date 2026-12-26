#[cfg(windows)]
mod imp {
    use crate::browser::{
        self, BrowserErrorInfo, CrashGuard, friendly_init_error, friendly_process_error,
        friendly_web_error,
    };
    use crate::cache;
    use raw_window_handle::{HasWindowHandle, RawWindowHandle, Win32WindowHandle, WindowHandle};
    use serde::Deserialize;
    use std::ffi::c_void;
    use std::num::NonZeroIsize;
    use std::path::PathBuf;
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::sync::{Arc, Mutex};
    use std::time::Instant;
    use webview2_com::Microsoft::Web::WebView2::Win32::*;
    use webview2_com::*;
    use windows::Win32::Foundation::{HWND, RECT};
    use windows::Win32::System::Com::{COINIT_APARTMENTTHREADED, CoInitializeEx, CoTaskMemFree};
    use windows::core::{BOOL, HSTRING, PCWSTR, PWSTR};

    thread_local! {
        static READY_WV: std::cell::RefCell<Option<(ICoreWebView2Controller, ICoreWebView2)>> =
            const { std::cell::RefCell::new(None) };
    }

    /// Reads a COM-allocated `PWSTR` and frees it with `CoTaskMemFree` so heavy browsing
    /// never leaks native heap memory.
    unsafe fn take_pwstr(ptr: PWSTR) -> Option<String> {
        if ptr.is_null() {
            return None;
        }
        let s = ptr.to_string().ok();
        CoTaskMemFree(Some(ptr.0 as *const c_void));
        s
    }

    const BROWSER_INIT_SCRIPT: &str = r#"
(function () {
  if (window.__PPS_DRAG_HOOKED__) return;
  window.__PPS_DRAG_HOOKED__ = true;

  function postHost(msg) {
    try {
      if (window.chrome && window.chrome.webview && typeof window.chrome.webview.postMessage === "function") {
        window.chrome.webview.postMessage(JSON.stringify(msg));
      }
    } catch {}
  }

  function findImg(target) {
    if (!target || !(target instanceof Element)) return null;
    if (target.tagName === "IMG") return target;
    try {
      const closest = target.closest("img");
      if (closest) return closest;
      const picture = target.closest("picture");
      if (picture) return picture.querySelector("img");
    } catch {}
    return null;
  }

  function imgToBase64(img) {
    try {
      const w = img.naturalWidth || img.width;
      const h = img.naturalHeight || img.height;
      if (!w || !h || w < 8 || h < 8) return null;
      const maxDim = 2048;
      const scale = Math.min(1, maxDim / Math.max(w, h));
      const c = document.createElement("canvas");
      c.width = Math.max(1, Math.round(w * scale));
      c.height = Math.max(1, Math.round(h * scale));
      const ctx = c.getContext("2d");
      if (!ctx) return null;
      ctx.drawImage(img, 0, 0, c.width, c.height);
      return c.toDataURL("image/png");
    } catch {
      return null;
    }
  }

  function safeCopy(text) {
    try {
      if (navigator.clipboard && typeof navigator.clipboard.writeText === "function") {
        navigator.clipboard.writeText(text).catch(function () {});
      }
    } catch {}
  }

  // Determinate loading progress reporter (monotonically advances to 1.0, then stops cleanly).
  try {
    let lastProg = 0;
    let progTimer = null;
    const progStart = Date.now();
    function emitProg(val) {
      if (!Number.isFinite(val)) return;
      const v = Math.max(0, Math.min(1, val));
      if (v > lastProg + 0.008 || (v >= 1 && lastProg < 1)) {
        lastProg = v;
        postHost({ kind: "load-progress", value: v });
      }
    }
    function sampleProg() {
      const state = document.readyState;
      if (state === "complete") {
        emitProg(0.98);
        if (progTimer) { clearInterval(progTimer); progTimer = null; }
        return;
      }
      let p = state === "interactive" ? 0.72 : 0.36;
      try {
        const res = performance.getEntriesByType("resource");
        const rCount = res ? res.length : 0;
        const rFrac = Math.min(0.16, Math.log1p(rCount) / Math.log1p(40) * 0.16);
        p += rFrac;
        const imgs = document.images;
        if (imgs && imgs.length > 0) {
          let done = 0;
          const cap = Math.min(imgs.length, 40);
          for (let i = 0; i < cap; i++) {
            if (imgs[i].complete) done++;
          }
          p += (done / cap) * 0.10;
        }
      } catch {}
      emitProg(Math.min(0.95, p));
      if (Date.now() - progStart > 18000 && progTimer) {
        clearInterval(progTimer);
        progTimer = null;
      }
    }
    document.addEventListener("readystatechange", sampleProg, true);
    document.addEventListener("DOMContentLoaded", function () { emitProg(0.74); sampleProg(); }, true);
    window.addEventListener("load", function () {
      emitProg(1.0);
      if (progTimer) { clearInterval(progTimer); progTimer = null; }
    }, true);
    progTimer = setInterval(sampleProg, 120);
    setTimeout(sampleProg, 20);
  } catch {}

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
        postHost({ kind: "drag-image", url: src, dataBase64: null, title: title });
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
    el.addEventListener("mouseenter", function () { el.style.background = "rgba(255,255,255,0.08)"; });
    el.addEventListener("mouseleave", function () { el.style.background = "transparent"; });
    el.addEventListener("click", function (ev) { ev.stopPropagation(); closePpsMenu(); onClick(); });
    return el;
  }
  function makeSep() {
    const s = document.createElement("div");
    s.style.cssText = "height:1px;margin:4px 6px;background:rgba(255,255,255,0.08);";
    return s;
  }
  document.addEventListener("contextmenu", function (e) {
    try {
      e.preventDefault();
      closePpsMenu();
      const img = findImg(e.target);
      const link = e.target && e.target.closest ? e.target.closest("a[href]") : null;
      const menu = document.createElement("div");
      menu.style.cssText = "position:fixed;z-index:2147483647;min-width:190px;padding:4px;border-radius:8px;background:#18181b;border:1px solid rgba(255,255,255,0.12);box-shadow:0 10px 28px rgba(0,0,0,0.45);";
      if (img) {
        const src = img.currentSrc || img.src || "";
        const title = (img.alt || document.title || "web-image").trim().slice(0, 80);
        menu.appendChild(makeItem("Save image to editor bin", function () {
          if (src.startsWith("data:image/") || src.startsWith("blob:")) {
            const b64 = src.startsWith("data:image/") ? src : imgToBase64(img);
            if (b64) postHost({ kind: "save-to-bin", url: null, dataBase64: b64, title: title });
          } else {
            postHost({ kind: "save-to-bin", url: src, dataBase64: imgToBase64(img), title: title });
          }
        }));
        if (src) menu.appendChild(makeItem("Copy image URL", function () { safeCopy(src); }));
        menu.appendChild(makeSep());
      }
      if (link && link.href) {
        menu.appendChild(makeItem("Open link", function () { window.location.href = link.href; }));
        menu.appendChild(makeItem("Copy link URL", function () { safeCopy(link.href); }));
        menu.appendChild(makeSep());
      }
      menu.appendChild(makeItem("Back", function () { history.back(); }));
      menu.appendChild(makeItem("Forward", function () { history.forward(); }));
      menu.appendChild(makeItem("Reload", function () { location.reload(); }));
      menu.appendChild(makeSep());
      menu.appendChild(makeItem("Copy page URL", function () { safeCopy(location.href); }));
      document.documentElement.appendChild(menu);
      const mw = menu.offsetWidth || 200;
      const mh = menu.offsetHeight || 160;
      const x = Math.min(e.clientX, Math.max(8, window.innerWidth - mw - 8));
      const y = Math.min(e.clientY, Math.max(8, window.innerHeight - mh - 8));
      menu.style.left = x + "px";
      menu.style.top = y + "px";
      ppsMenu = menu;
    } catch {}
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
        OpenInTab(String),
        LoadingChanged(bool),
        LoadProgress(f32),
        NavigationSucceeded,
        NavigationError(BrowserErrorInfo),
        ProcessCrashed(BrowserErrorInfo),
        DownloadStarted(String),
        DownloadFinished(cache::ImportQueueItem),
        DragReady(PathBuf),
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
        value: Option<f32>,
    }

    struct RawHwnd(isize);
    impl HasWindowHandle for RawHwnd {
        fn window_handle(
            &self,
        ) -> std::result::Result<WindowHandle<'_>, raw_window_handle::HandleError> {
            let nz =
                NonZeroIsize::new(self.0).ok_or(raw_window_handle::HandleError::Unavailable)?;
            let handle = Win32WindowHandle::new(nz);
            Ok(unsafe { WindowHandle::borrow_raw(RawWindowHandle::Win32(handle)) })
        }
    }

    pub struct WebView2Host {
        controller: Option<ICoreWebView2Controller>,
        webview: Option<ICoreWebView2>,
        initializing: bool,
        init_failed: Arc<AtomicBool>,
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
        crash_guard: CrashGuard,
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
                init_failed: Arc::new(AtomicBool::new(false)),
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
                crash_guard: CrashGuard::default(),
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

        pub fn allow_auto_recover(&mut self) -> bool {
            self.crash_guard.allow_auto_recover(Instant::now())
        }

        pub fn reset_crash_guard(&mut self) {
            self.crash_guard.reset();
        }

        /// Cleanly tears down the current WebView2 instance so `ensure_init` can rebuild it.
        pub fn destroy(&mut self) {
            if let Some(ctrl) = self.controller.take() {
                unsafe {
                    let _ = ctrl.SetIsVisible(false);
                    let _ = ctrl.Close();
                }
            }
            self.webview = None;
            self.initializing = false;
            self.init_failed.store(false, Ordering::Relaxed);
            self.visible = false;
            READY_WV.with(|cell| {
                let _ = cell.borrow_mut().take();
            });
        }

        pub fn restart(&mut self, parent_hwnd: *mut c_void, url: &str) {
            self.destroy();
            self.reset_crash_guard();
            self.ensure_init(parent_hwnd, url);
        }

        pub fn ensure_init(&mut self, parent_hwnd: *mut c_void, initial_url: &str) {
            if self.init_failed.swap(false, Ordering::Relaxed) {
                self.initializing = false;
            }
            if self.controller.is_some() || self.initializing || parent_hwnd.is_null() {
                return;
            }
            self.initializing = true;
            self.parent_hwnd = parent_hwnd as isize;
            self.pending_url = Some(browser::normalize_url(initial_url));

            let hwnd = HWND(parent_hwnd);
            let root_opt = self.override_root.lock().ok().and_then(|g| g.clone());
            let user_data = cache::app_data_root(root_opt.as_deref()).join("WebView2");
            let _ = std::fs::create_dir_all(&user_data);
            let user_data_h = HSTRING::from(user_data.as_os_str());

            unsafe {
                let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
            }

            let events_for_env = self.events.clone();
            let waker_for_env = self.waker.clone();
            let init_failed_env = self.init_failed.clone();
            let auto_import = self.auto_import.clone();
            let adblock = self.adblock.clone();
            let override_root = self.override_root.clone();
            let http = self.http.clone();
            let rt_handle = self.rt_handle.clone();

            let res = unsafe {
                CreateCoreWebView2EnvironmentWithOptions(
                    PCWSTR::null(),
                    PCWSTR(user_data_h.as_ptr()),
                    None,
                    &CreateCoreWebView2EnvironmentCompletedHandler::create(Box::new(
                        move |err, env| {
                            if let Err(e) = err {
                                init_failed_env.store(true, Ordering::Relaxed);
                                push_event(
                                    &events_for_env,
                                    &waker_for_env,
                                    BrowserEvent::ProcessCrashed(friendly_init_error(&e.to_string())),
                                );
                                return Ok(());
                            }
                            let Some(env) = env else {
                                init_failed_env.store(true, Ordering::Relaxed);
                                push_event(
                                    &events_for_env,
                                    &waker_for_env,
                                    BrowserEvent::ProcessCrashed(friendly_init_error(
                                        "WebView2 environment unavailable",
                                    )),
                                );
                                return Ok(());
                            };
                            let events2 = events_for_env.clone();
                            let waker2 = waker_for_env.clone();
                            let init_failed2 = init_failed_env.clone();
                            let auto_import2 = auto_import.clone();
                            let adblock2 = adblock.clone();
                            let override_root2 = override_root.clone();
                            let http2 = http.clone();
                            let rt_handle2 = rt_handle.clone();

                            let create_res = env.CreateCoreWebView2Controller(
                                hwnd,
                                &CreateCoreWebView2ControllerCompletedHandler::create(Box::new(
                                    move |err, ctrl| {
                                        if let Err(e) = err {
                                            init_failed2.store(true, Ordering::Relaxed);
                                            push_event(
                                                &events2,
                                                &waker2,
                                                BrowserEvent::ProcessCrashed(friendly_init_error(
                                                    &e.to_string(),
                                                )),
                                            );
                                            return Ok(());
                                        }
                                        let Some(ctrl) = ctrl else {
                                            init_failed2.store(true, Ordering::Relaxed);
                                            push_event(
                                                &events2,
                                                &waker2,
                                                BrowserEvent::ProcessCrashed(friendly_init_error(
                                                    "WebView2 controller unavailable",
                                                )),
                                            );
                                            return Ok(());
                                        };
                                        let Ok(wv) = ctrl.CoreWebView2() else {
                                            init_failed2.store(true, Ordering::Relaxed);
                                            push_event(
                                                &events2,
                                                &waker2,
                                                BrowserEvent::ProcessCrashed(friendly_init_error(
                                                    "WebView2 core unavailable",
                                                )),
                                            );
                                            return Ok(());
                                        };
                                        configure_webview(
                                            &wv,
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
                            if let Err(e) = create_res {
                                init_failed_env.store(true, Ordering::Relaxed);
                                push_event(
                                    &events_for_env,
                                    &waker_for_env,
                                    BrowserEvent::ProcessCrashed(friendly_init_error(&e.to_string())),
                                );
                            }
                            Ok(())
                        },
                    )),
                )
            };

            if let Err(e) = res {
                self.initializing = false;
                push_event(
                    &self.events,
                    &self.waker,
                    BrowserEvent::ProcessCrashed(friendly_init_error(&e.to_string())),
                );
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
            let safe = browser::normalize_url(url);
            if let Some(wv) = &self.webview {
                let h = HSTRING::from(safe.as_str());
                if unsafe { wv.Navigate(PCWSTR(h.as_ptr())) }.is_err() {
                    push_event(
                        &self.events,
                        &self.waker,
                        BrowserEvent::NavigationError(
                            BrowserErrorInfo::new(
                                "Couldn't open link",
                                "The browser couldn't navigate to that address.",
                                false,
                            )
                            .with_url(Some(safe)),
                        ),
                    );
                }
            } else {
                self.pending_url = Some(safe);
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

        pub fn stop(&self) {
            if let Some(wv) = &self.webview {
                let _ = unsafe { wv.Stop() };
            }
        }

        pub fn set_zoom(&self, zoom: f32) {
            if let Some(ctrl) = &self.controller {
                let _ = unsafe { ctrl.SetZoomFactor(zoom.clamp(0.5, 2.5) as f64) };
            }
        }

        pub fn set_muted(&self, muted: bool) {
            use windows::core::Interface;
            if let Some(wv) = &self.webview {
                if let Ok(wv8) = wv.cast::<ICoreWebView2_8>() {
                    let _ = unsafe { wv8.SetIsMuted(muted) };
                }
            }
        }

        pub fn clear_browsing_data(&self) {
            use windows::core::Interface;
            if let Some(wv) = &self.webview {
                if let Ok(wv13) = wv.cast::<ICoreWebView2_13>() {
                    if let Ok(profile) = unsafe { wv13.Profile() } {
                        if let Ok(profile2) = profile.cast::<ICoreWebView2Profile2>() {
                            let _ = unsafe { profile2.ClearBrowsingDataAll(None) };
                        }
                    }
                }
            }
        }

        /// Initiates a native OS file drag from the UI thread (never blocks inside COM callback).
        pub fn start_file_drag(&self, path: PathBuf) {
            if !path.exists() || self.parent_hwnd == 0 {
                return;
            }
            let hwnd_wrap = RawHwnd(self.parent_hwnd);
            let item = drag::DragItem::Files(vec![path]);
            let preview = drag::Image::Raw(include_bytes!("../../assets/icon.png").to_vec());
            let ev_end = self.events.clone();
            let wk_end = self.waker.clone();
            if drag::start_drag(
                &hwnd_wrap,
                item,
                preview,
                move |_, _| {
                    push_event(&ev_end, &wk_end, BrowserEvent::DragEnded);
                },
                drag::Options::default(),
            )
            .is_err()
            {
                push_event(&self.events, &self.waker, BrowserEvent::DragEnded);
                push_event(
                    &self.events,
                    &self.waker,
                    BrowserEvent::Error("Couldn't start drag for this image".into()),
                );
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

        pub fn is_visible(&self) -> bool {
            self.visible
        }

        pub fn is_ready(&self) -> bool {
            self.webview.is_some()
        }

        pub fn inject_cookies(
            &self,
            cookies: &[crate::browser::cookies::ImportedCookie],
        ) -> std::result::Result<usize, String> {
            let Some(wv) = &self.webview else {
                return Err(
                    "Browser is not initialized yet — open Browser tab once first".to_string(),
                );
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
            // Bound queue under extreme event floods so memory stays flat.
            if g.len() > 256 {
                g.drain(0..64);
            }
            g.push(ev);
        }
        if let Some(w) = waker {
            w();
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn configure_webview(
        wv: &ICoreWebView2,
        auto_import: Arc<AtomicBool>,
        adblock: Arc<AtomicBool>,
        override_root: Arc<Mutex<Option<String>>>,
        http: reqwest::Client,
        rt_handle: tokio::runtime::Handle,
        events: Arc<Mutex<Vec<BrowserEvent>>>,
        waker: Option<rune::Waker>,
    ) {
        // Tune browser settings safely: disable status bar/dev-tool popups from breaking layout.
        if let Ok(settings) = unsafe { wv.Settings() } {
            unsafe {
                let _ = settings.SetIsStatusBarEnabled(false);
                let _ = settings.SetAreDefaultScriptDialogsEnabled(true);
                let _ = settings.SetIsZoomControlEnabled(true);
                let _ = settings.SetIsBuiltInErrorPageEnabled(false);
            }
        }

        let script_h = HSTRING::from(BROWSER_INIT_SCRIPT);
        let _ = unsafe { wv.AddScriptToExecuteOnDocumentCreated(PCWSTR(script_h.as_ptr()), None) };

        // Block known ad/tracker domains with zero-allocation host matching.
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
                    // Never block top-level document navigations with 204 (turns page blank!).
                    let mut ctx = COREWEBVIEW2_WEB_RESOURCE_CONTEXT_ALL;
                    if args.ResourceContext(&mut ctx).is_ok()
                        && ctx == COREWEBVIEW2_WEB_RESOURCE_CONTEXT_DOCUMENT
                    {
                        return Ok(());
                    }
                    let Ok(req) = args.Request() else {
                        return Ok(());
                    };
                    let mut uri = PWSTR::null();
                    if req.Uri(&mut uri).is_ok() {
                        if let Some(u) = take_pwstr(uri) {
                            if browser::is_blocked_tracker_url(&u) {
                                if let Ok(wv2) =
                                    windows::core::Interface::cast::<ICoreWebView2_2>(&wv)
                                {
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

        // Handle popups safely:
        // - Block ad/tracker popups & unrequested popup spam silently
        // - Let legitimate OAuth / blank script popups open as native WebView2 popups
        //   (preserves window.opener, cookies, and avoids breaking the active page)
        // - Defer normal _blank links to the UI thread (zero COM re-entrancy!)
        let adblock_popup = adblock;
        let ev_popup = events.clone();
        let wk_popup = waker.clone();
        let mut nw_token = 0i64;
        let _ = unsafe {
            wv.add_NewWindowRequested(
                &NewWindowRequestedEventHandler::create(Box::new(move |_, args| {
                    let Some(args) = args else { return Ok(()); };
                    let mut uri = PWSTR::null();
                    let url = if args.Uri(&mut uri).is_ok() {
                        take_pwstr(uri).unwrap_or_default()
                    } else {
                        String::new()
                    };
                    let mut user_init = BOOL(0);
                    let is_user = args.IsUserInitiated(&mut user_init).is_ok() && user_init.as_bool();

                    // Block known ad/tracker popups and non-user popup spam.
                    if adblock_popup.load(Ordering::Relaxed)
                        && (!is_user || browser::is_blocked_tracker_url(&url))
                    {
                        let _ = args.SetHandled(true);
                        return Ok(());
                    }

                    // Preserve native WebView2 popup window for OAuth/login & script-driven blank popups.
                    if is_user && browser::should_allow_native_popup(&url) {
                        let _ = args.SetHandled(false);
                        return Ok(());
                    }

                    // Normal user-clicked target="_blank" link -> open safely in this tab outside COM callback.
                    let _ = args.SetHandled(true);
                    if url.starts_with("http://") || url.starts_with("https://") {
                        push_event(&ev_popup, &wk_popup, BrowserEvent::OpenInTab(url));
                    }
                    Ok(())
                })),
                &mut nw_token,
            )
        };

        // Track loading start
        let ev_ns = events.clone();
        let wk_ns = waker.clone();
        let mut ns_token = 0i64;
        let _ = unsafe {
            wv.add_NavigationStarting(
                &NavigationStartingEventHandler::create(Box::new(move |_, args| {
                    if let Some(args) = args {
                        let mut uri = PWSTR::null();
                        if args.Uri(&mut uri).is_ok() {
                            if let Some(u) = take_pwstr(uri) {
                                let low = u.to_ascii_lowercase();
                                if low.starts_with("javascript:")
                                    || low.starts_with("vbscript:")
                                {
                                    let _ = args.SetCancel(true);
                                    return Ok(());
                                }
                            }
                        }
                    }
                    push_event(&ev_ns, &wk_ns, BrowserEvent::LoadingChanged(true));
                    push_event(&ev_ns, &wk_ns, BrowserEvent::LoadProgress(0.12));
                    Ok(())
                })),
                &mut ns_token,
            )
        };

        // Track content loading start (~32%)
        let ev_cl = events.clone();
        let wk_cl = waker.clone();
        let mut cl_token = 0i64;
        let _ = unsafe {
            wv.add_ContentLoading(
                &ContentLoadingEventHandler::create(Box::new(move |_, _| {
                    push_event(&ev_cl, &wk_cl, BrowserEvent::LoadProgress(0.32));
                    Ok(())
                })),
                &mut cl_token,
            )
        };

        // Track DOMContentLoaded (~72%)
        if let Ok(wv2_dom) = windows::core::Interface::cast::<ICoreWebView2_2>(wv) {
            let ev_dom = events.clone();
            let wk_dom = waker.clone();
            let mut dom_token = 0i64;
            let _ = unsafe {
                wv2_dom.add_DOMContentLoaded(
                    &DOMContentLoadedEventHandler::create(Box::new(move |_, _| {
                        push_event(&ev_dom, &wk_dom, BrowserEvent::LoadProgress(0.72));
                        Ok(())
                    })),
                    &mut dom_token,
                )
            };
        }

        // Track navigation completion & friendly network/TLS errors
        let ev_nc = events.clone();
        let wk_nc = waker.clone();
        let mut nc_token = 0i64;
        let _ = unsafe {
            wv.add_NavigationCompleted(
                &NavigationCompletedEventHandler::create(Box::new(move |sender, args| {
                    push_event(&ev_nc, &wk_nc, BrowserEvent::LoadProgress(1.0));
                    push_event(&ev_nc, &wk_nc, BrowserEvent::LoadingChanged(false));
                    let Some(args) = args else { return Ok(()); };
                    let mut ok = BOOL(1);
                    if args.IsSuccess(&mut ok).is_ok() && ok.as_bool() {
                        push_event(&ev_nc, &wk_nc, BrowserEvent::NavigationSucceeded);
                    } else {
                        let mut status = COREWEBVIEW2_WEB_ERROR_STATUS_UNKNOWN;
                        let _ = args.WebErrorStatus(&mut status);
                        let cur_url = sender.and_then(|wv| {
                            let mut uri = PWSTR::null();
                            if wv.Source(&mut uri).is_ok() {
                                take_pwstr(uri)
                            } else {
                                None
                            }
                        });
                        if let Some(info) = friendly_web_error(status.0, cur_url.as_deref()) {
                            push_event(&ev_nc, &wk_nc, BrowserEvent::NavigationError(info));
                        }
                    }
                    Ok(())
                })),
                &mut nc_token,
            )
        };

        // Catch browser / renderer / GPU process crashes cleanly!
        let ev_pf = events.clone();
        let wk_pf = waker.clone();
        let mut pf_token = 0i64;
        let _ = unsafe {
            wv.add_ProcessFailed(
                &ProcessFailedEventHandler::create(Box::new(move |_, args| {
                    let kind = args
                        .and_then(|a| {
                            let mut k = COREWEBVIEW2_PROCESS_FAILED_KIND_UNKNOWN_PROCESS_EXITED;
                            a.ProcessFailedKind(&mut k).ok()?;
                            Some(k.0)
                        })
                        .unwrap_or(COREWEBVIEW2_PROCESS_FAILED_KIND_UNKNOWN_PROCESS_EXITED.0);
                    let info = friendly_process_error(kind);
                    push_event(&ev_pf, &wk_pf, BrowserEvent::LoadingChanged(false));
                    push_event(&ev_pf, &wk_pf, BrowserEvent::ProcessCrashed(info));
                    Ok(())
                })),
                &mut pf_token,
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
                        if wv.Source(&mut uri).is_ok() {
                            if let Some(s) = take_pwstr(uri) {
                                push_event(&ev_nav, &wk_nav, BrowserEvent::UrlChanged(s));
                            }
                        }
                    }
                    Ok(())
                })),
                &mut token,
            )
        };

        // Intercept drag-image / save-to-bin messages asynchronously (never block UI thread!)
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
                    if args.TryGetWebMessageAsString(&mut raw).is_ok() {
                        if let Some(json_str) = take_pwstr(raw) {
                            // Guard against absurdly large messages.
                            if json_str.len() > 24 * 1024 * 1024 {
                                push_event(
                                    &ev_msg,
                                    &wk_msg,
                                    BrowserEvent::Error("Image is too large to capture".into()),
                                );
                                return Ok(());
                            }
                            if let Ok(msg) = serde_json::from_str::<HostMsg>(&json_str) {
                                if msg.kind == "load-progress" {
                                    if let Some(v) = msg.value.filter(|v| v.is_finite()) {
                                        push_event(
                                            &ev_msg,
                                            &wk_msg,
                                            BrowserEvent::LoadProgress(v.clamp(0.0, 1.0)),
                                        );
                                    }
                                } else if msg.kind == "drag-image" {
                                    spawn_drag_message(
                                        msg,
                                        root_msg.clone(),
                                        http_msg.clone(),
                                        &rt_msg,
                                        ev_msg.clone(),
                                        wk_msg.clone(),
                                    );
                                } else if msg.kind == "save-to-bin" {
                                    spawn_save_to_bin_message(
                                        msg,
                                        root_msg.clone(),
                                        http_msg.clone(),
                                        &rt_msg,
                                        ev_msg.clone(),
                                        wk_msg.clone(),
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
                        let Ok(op) = args.DownloadOperation() else {
                            return Ok(());
                        };

                        let root_opt = override_root.lock().ok().and_then(|g| g.clone());
                        let dl_dir = cache::resolve_downloads_dir(root_opt.as_deref());
                        let _ = std::fs::create_dir_all(&dl_dir);

                        let mut path_ptr = PWSTR::null();
                        let suggested = if args.ResultFilePath(&mut path_ptr).is_ok() {
                            take_pwstr(path_ptr)
                                .and_then(|full| {
                                    PathBuf::from(&full)
                                        .file_name()
                                        .and_then(|s| s.to_str())
                                        .map(String::from)
                                })
                                .unwrap_or_else(|| "download.bin".to_string())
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
                                if op.State(&mut state).is_ok() {
                                    if state == COREWEBVIEW2_DOWNLOAD_STATE_COMPLETED {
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
                                    } else if state == COREWEBVIEW2_DOWNLOAD_STATE_INTERRUPTED {
                                        push_event(
                                            &ev_done,
                                            &wk_done,
                                            BrowserEvent::Error("Download was interrupted".into()),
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

    fn spawn_save_to_bin_message(
        msg: HostMsg,
        override_root: Arc<Mutex<Option<String>>>,
        http: reqwest::Client,
        rt: &tokio::runtime::Handle,
        events: Arc<Mutex<Vec<BrowserEvent>>>,
        waker: Option<rune::Waker>,
    ) {
        rt.spawn(async move {
            let title = msg
                .title
                .as_deref()
                .map(|s| s.trim().to_string())
                .filter(|s| !s.is_empty())
                .unwrap_or_else(|| "web-image".into());
            let root_opt = override_root.lock().ok().and_then(|g| g.clone());
            let dl_dir = cache::resolve_downloads_dir(root_opt.as_deref());
            let _ = tokio::fs::create_dir_all(&dl_dir).await;

            let saved = fetch_or_decode_browser_image(&http, &msg, &title, root_opt.as_deref()).await;
            match saved {
                Ok(local_path) => {
                    let src = PathBuf::from(&local_path);
                    let suggested = src
                        .file_name()
                        .and_then(|s| s.to_str())
                        .unwrap_or("image.png")
                        .to_string();
                    let target = cache::unique_download_path(&dl_dir, &suggested);
                    let final_path = if tokio::fs::copy(&src, &target).await.is_ok() {
                        target
                    } else {
                        src
                    };
                    if let Some(item) = cache::enqueue_premiere_import(&dl_dir, &final_path, true) {
                        push_event(&events, &waker, BrowserEvent::DownloadFinished(item));
                    }
                }
                Err(e) => push_event(&events, &waker, BrowserEvent::Error(e)),
            }
        });
    }

    fn spawn_drag_message(
        msg: HostMsg,
        override_root: Arc<Mutex<Option<String>>>,
        http: reqwest::Client,
        rt: &tokio::runtime::Handle,
        events: Arc<Mutex<Vec<BrowserEvent>>>,
        waker: Option<rune::Waker>,
    ) {
        rt.spawn(async move {
            let title = msg
                .title
                .as_deref()
                .map(|s| s.trim().to_string())
                .filter(|s| !s.is_empty())
                .unwrap_or_else(|| "web-image".into());
            let root_opt = override_root.lock().ok().and_then(|g| g.clone());

            match fetch_or_decode_browser_image(&http, &msg, &title, root_opt.as_deref()).await {
                Ok(local_path) => {
                    let path = PathBuf::from(local_path);
                    if path.exists() {
                        push_event(&events, &waker, BrowserEvent::DragReady(path));
                    }
                }
                Err(e) => push_event(&events, &waker, BrowserEvent::Error(e)),
            }
        });
    }

    async fn fetch_or_decode_browser_image(
        http: &reqwest::Client,
        msg: &HostMsg,
        title: &str,
        root_opt: Option<&str>,
    ) -> std::result::Result<String, String> {
        if let Some(url) = msg.url.as_deref().filter(|s| !s.trim().is_empty()) {
            if let Ok(res) = cache::ensure_cached(
                http,
                cache::CacheRequest {
                    sub_module: "BrowserDrops".into(),
                    url: url.to_string(),
                    thumb_url: None,
                    title: title.to_string(),
                    width: 0,
                    height: 0,
                    source: "browser".into(),
                    query: "browser".into(),
                    override_root: root_opt.map(String::from),
                    max_cache_bytes: 500 * 1024 * 1024,
                },
            )
            .await
            {
                return Ok(res.local_path);
            }
        }
        if let Some(b64) = msg.data_base64.as_deref().filter(|s| !s.trim().is_empty()) {
            return cache::cache_base64_image(b64, title, root_opt)
                .await
                .map(|r| r.local_path);
        }
        Err("Couldn't capture this image".into())
    }
}

#[cfg(not(windows))]
mod imp {
    use crate::browser::BrowserErrorInfo;
    use crate::cache;
    use std::ffi::c_void;
    use std::path::PathBuf;
    use std::sync::atomic::AtomicBool;
    use std::sync::{Arc, Mutex};

    #[derive(Debug, Clone)]
    pub enum BrowserEvent {
        UrlChanged(String),
        OpenInTab(String),
        LoadingChanged(bool),
        LoadProgress(f32),
        NavigationSucceeded,
        NavigationError(BrowserErrorInfo),
        ProcessCrashed(BrowserErrorInfo),
        DownloadStarted(String),
        DownloadFinished(cache::ImportQueueItem),
        DragReady(PathBuf),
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
        pub fn allow_auto_recover(&mut self) -> bool { false }
        pub fn reset_crash_guard(&mut self) {}
        pub fn destroy(&mut self) {}
        pub fn restart(&mut self, _: *mut c_void, _: &str) {}
        pub fn ensure_init(&mut self, _: *mut c_void, _: &str) {}
        pub fn poll_attach(&mut self) -> bool { false }
        pub fn navigate(&mut self, _: &str) {}
        pub fn go_back(&self) {}
        pub fn go_forward(&self) {}
        pub fn reload(&self) {}
        pub fn stop(&self) {}
        pub fn set_zoom(&self, _: f32) {}
        pub fn set_muted(&self, _: bool) {}
        pub fn clear_browsing_data(&self) {}
        pub fn start_file_drag(&self, _: PathBuf) {}
        pub fn set_bounds_and_visible(&mut self, _: (i32, i32, i32, i32), _: bool) {}
        pub fn current_bounds(&self) -> (i32, i32, i32, i32) { (0, 0, 0, 0) }
        pub fn is_visible(&self) -> bool { false }
        pub fn is_ready(&self) -> bool { false }
        pub fn inject_cookies(
            &self,
            _: &[crate::browser::cookies::ImportedCookie],
        ) -> Result<usize, String> {
            Err("Cookie import is only supported on Windows".into())
        }
    }
}

pub use imp::*;
