//! Web pages the app opens. In the browser they open in a new tab.

/// The user guide (the README), opened from the Help popup. Change this one line when the
/// guide moves, for example to the public releases repository.
pub const README_URL: &str = "https://github.com/odparovacc/Recvrve-web#readme";

/// Opens `url` in a new browser tab.
pub fn open(url: &str) -> std::io::Result<()> {
    let window =
        web_sys::window().ok_or_else(|| std::io::Error::other("no browser window"))?;
    match window.open_with_url_and_target_and_features(url, "_blank", "noopener") {
        Ok(_) => Ok(()),
        Err(e) => Err(std::io::Error::other(crate::web::js_error(e))),
    }
}
