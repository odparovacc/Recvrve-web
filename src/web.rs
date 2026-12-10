//! What the browser offers in place of the desktop's threads, timers, files and network:
//! background work, sleeping, downloads, object URLs and HTTP requests. The WebSocket for
//! versus mode is in `versus/net.rs`.

use std::time::Duration;

use wasm_bindgen::prelude::*;
use wasm_bindgen_futures::JsFuture;

/// Runs `f` soon, on the page's only thread, after the UI had a chance to update. Stands in
/// for `std::thread::spawn`: the work still happens, but the page waits while it runs.
pub fn spawn_thread(f: impl FnOnce() + 'static) {
    wasm_bindgen_futures::spawn_local(async move {
        sleep(Duration::from_millis(30)).await;
        f();
    });
}

/// Runs a future on the page, outside any component (like a thread's runtime).
pub fn spawn_local(f: impl std::future::Future<Output = ()> + 'static) {
    wasm_bindgen_futures::spawn_local(f);
}

/// Waits `d` (in place of `tokio::time::sleep`).
pub async fn sleep(d: Duration) {
    gloo_timers::future::TimeoutFuture::new(d.as_millis().min(u32::MAX as u128) as u32).await;
}

/// An object URL for `bytes` (revoke it with `Url::revoke_object_url` when done).
pub fn blob_url(bytes: &[u8], mime: &str) -> Option<String> {
    let array = js_sys::Uint8Array::from(bytes);
    let parts = js_sys::Array::of1(&array);
    let options = web_sys::BlobPropertyBag::new();
    options.set_type(mime);
    let blob = web_sys::Blob::new_with_u8_array_sequence_and_options(&parts, &options).ok()?;
    web_sys::Url::create_object_url_with_blob(&blob).ok()
}

/// Hands `bytes` to the browser as a download called `name`.
pub fn download(name: &str, bytes: &[u8]) {
    let Some(url) = blob_url(bytes, "application/octet-stream") else {
        return;
    };
    let Some(document) = web_sys::window().and_then(|w| w.document()) else {
        return;
    };
    if let Ok(a) = document.create_element("a") {
        let a: web_sys::HtmlAnchorElement = a.unchecked_into();
        a.set_href(&url);
        a.set_download(name);
        a.style().set_property("display", "none").ok();
        if let Some(body) = document.body() {
            let _ = body.append_child(&a);
            a.click();
            let _ = body.remove_child(&a);
        }
    }
    // Revoked later: the download reads the blob after the click returns.
    spawn_local(async move {
        sleep(Duration::from_secs(60)).await;
        let _ = web_sys::Url::revoke_object_url(&url);
    });
}

/// Puts the page into or out of full screen.
pub fn set_fullscreen(on: bool) {
    let Some(document) = web_sys::window().and_then(|w| w.document()) else {
        return;
    };
    if on {
        if let Some(root) = document.document_element() {
            let _ = root.request_fullscreen();
        }
    } else if document.fullscreen_element().is_some() {
        document.exit_fullscreen();
    }
}

/// Tells when the page leaves full screen, however it does: browsers keep Esc (and F11)
/// for themselves while a page is in full screen, so the page never sees that key.
pub fn fullscreen_exits() -> tokio::sync::mpsc::UnboundedReceiver<()> {
    let (tx, rx) = tokio::sync::mpsc::unbounded_channel();
    if let Some(document) = web_sys::window().and_then(|w| w.document()) {
        let doc = document.clone();
        let on_change = Closure::<dyn FnMut()>::new(move || {
            if doc.fullscreen_element().is_none() {
                let _ = tx.send(());
            }
        });
        let _ = document
            .add_event_listener_with_callback("fullscreenchange", on_change.as_ref().unchecked_ref());
        // Lives as long as the page.
        on_change.forget();
    }
    rx
}

/// The answer to an HTTP request.
pub struct HttpResponse {
    pub status: u16,
    pub headers: web_sys::Headers,
    pub body: String,
}

impl HttpResponse {
    pub fn header(&self, name: &str) -> Option<String> {
        self.headers.get(name).ok().flatten()
    }
}

/// Sends a request with `fetch`; fails if the server can't be reached, takes longer than
/// `timeout` or sends more than `limit` bytes.
pub async fn fetch(
    method: &str,
    url: &str,
    headers: &[(&str, &str)],
    body: Option<String>,
    timeout: Duration,
    limit: usize,
) -> Result<HttpResponse, String> {
    let init = web_sys::RequestInit::new();
    init.set_method(method);
    let h = web_sys::Headers::new().map_err(js_error)?;
    for (k, v) in headers {
        h.set(k, v).map_err(js_error)?;
    }
    init.set_headers(&h);
    if let Some(b) = body {
        init.set_body(&JsValue::from_str(&b));
    }
    init.set_redirect(web_sys::RequestRedirect::Error);
    let request = web_sys::Request::new_with_str_and_init(url, &init).map_err(js_error)?;
    let window = web_sys::window().ok_or("no window")?;
    let sent = async {
        let response: web_sys::Response = JsFuture::from(window.fetch_with_request(&request))
            .await
            .map_err(js_error)?
            .unchecked_into();
        let text = JsFuture::from(response.text().map_err(js_error)?)
            .await
            .map_err(js_error)?
            .as_string()
            .unwrap_or_default();
        if text.len() > limit {
            return Err("the answer is too large".to_string());
        }
        Ok(HttpResponse {
            status: response.status(),
            headers: response.headers(),
            body: text,
        })
    };
    let timer = sleep(timeout);
    futures_util::pin_mut!(sent);
    futures_util::pin_mut!(timer);
    match futures_util::future::select(sent, timer).await {
        futures_util::future::Either::Left((result, _)) => result,
        futures_util::future::Either::Right(_) => Err("timed out".into()),
    }
}

/// The bytes of a file served next to the page (e.g. an icon).
pub async fn fetch_bytes(url: &str) -> Result<Vec<u8>, String> {
    let window = web_sys::window().ok_or("no window")?;
    let response: web_sys::Response = JsFuture::from(window.fetch_with_str(url))
        .await
        .map_err(js_error)?
        .unchecked_into();
    if !response.ok() {
        return Err(format!("HTTP {}", response.status()));
    }
    let buffer = JsFuture::from(response.array_buffer().map_err(js_error)?)
        .await
        .map_err(js_error)?;
    Ok(js_sys::Uint8Array::new(&buffer).to_vec())
}

pub fn js_error(e: JsValue) -> String {
    e.as_string()
        .or_else(|| {
            e.dyn_ref::<js_sys::Error>()
                .map(|e| String::from(e.message()))
        })
        .unwrap_or_else(|| "network error".into())
}

/// Whether the page shows the touch layout: opened at the mobile address (`m.` in front of
/// the host), or with `?mobile=1` (for trying it on a computer).
pub fn is_mobile() -> bool {
    static MOBILE: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *MOBILE.get_or_init(|| {
        let Some(location) = web_sys::window().map(|w| w.location()) else {
            return false;
        };
        let host = location.hostname().unwrap_or_default();
        let search = location.search().unwrap_or_default();
        host.starts_with("m.") || search.split(['?', '&']).any(|p| p == "mobile=1")
    })
}

/// The page's address, e.g. `https://example.com/app/`.
pub fn location_href() -> Option<String> {
    web_sys::window()?.location().href().ok()
}

/// Copies text to the clipboard (falling back to a hidden text box where the Clipboard API
/// is missing).
pub fn copy_text(text: &str) {
    let text = serde_json::to_string(text).unwrap_or_default();
    dioxus::prelude::document::eval(&format!(
        "const t = {text};
         const old = () => {{ const a = document.createElement('textarea'); a.value = t;
           a.setAttribute('readonly', ''); a.style.position = 'fixed'; a.style.opacity = '0';
           document.body.appendChild(a); a.select(); document.execCommand('copy'); a.remove(); }};
         if (navigator.clipboard) navigator.clipboard.writeText(t).catch(old); else old();"
    ));
}
