//! File dialogs in the browser, with the parts of `crate::dialog::AsyncFileDialog` the app uses.
//!
//! Opening shows the browser's file picker; the picked file is placed in the user folder
//! of the in-browser files ([`vfs::USER_DIR`]) and its path handed back, so the code that
//! reads it doesn't change. Saving needs no picker: the path handed back is in that same
//! folder, and writing the file there downloads it (see `vfs.rs`).

use std::cell::RefCell;
use std::path::{Path, PathBuf};
use std::rc::Rc;

use wasm_bindgen::prelude::*;
use wasm_bindgen_futures::JsFuture;

use crate::vfs;

#[derive(Default)]
pub struct AsyncFileDialog {
    extensions: Vec<String>,
    file_name: Option<String>,
}

#[derive(Clone, Debug)]
pub struct FileHandle(PathBuf);

impl FileHandle {
    pub fn path(&self) -> &Path {
        &self.0
    }

    pub fn file_name(&self) -> String {
        self.0
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default()
    }

    pub async fn read(&self) -> Vec<u8> {
        vfs::read(&self.0).unwrap_or_default()
    }
}

/// Only the name of a picked or saved file: no folders, nothing odd.
fn clean_name(name: &str) -> String {
    let name: String = name
        .rsplit(['/', '\\'])
        .next()
        .unwrap_or_default()
        .chars()
        .filter(|c| !c.is_control())
        .collect();
    let name = name.trim().trim_start_matches('.').to_string();
    if name.is_empty() {
        "file".into()
    } else {
        name
    }
}

impl AsyncFileDialog {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn set_title(self, _title: impl Into<String>) -> Self {
        self
    }

    pub fn set_directory(self, _dir: impl AsRef<Path>) -> Self {
        self
    }

    pub fn set_file_name(mut self, name: impl Into<String>) -> Self {
        self.file_name = Some(name.into());
        self
    }

    pub fn add_filter(mut self, _name: impl Into<String>, extensions: &[impl ToString]) -> Self {
        for e in extensions {
            let e = format!(".{}", e.to_string().to_ascii_lowercase());
            if !self.extensions.contains(&e) {
                self.extensions.push(e);
            }
        }
        self
    }

    pub async fn pick_file(self) -> Option<FileHandle> {
        self.pick(false).await?.into_iter().next()
    }

    pub async fn pick_files(self) -> Option<Vec<FileHandle>> {
        self.pick(true).await
    }

    /// Browsers can't hand out folders.
    pub async fn pick_folder(self) -> Option<FileHandle> {
        None
    }

    /// The file is downloaded when it's written.
    pub async fn save_file(self) -> Option<FileHandle> {
        let name = clean_name(self.file_name.as_deref().unwrap_or("file"));
        Some(FileHandle(Path::new(vfs::USER_DIR).join(name)))
    }

    async fn pick(self, multiple: bool) -> Option<Vec<FileHandle>> {
        let document = web_sys::window()?.document()?;
        let input: web_sys::HtmlInputElement =
            document.create_element("input").ok()?.unchecked_into();
        input.set_type("file");
        input.set_multiple(multiple);
        if !self.extensions.is_empty() {
            input.set_accept(&self.extensions.join(","));
        }
        input.style().set_property("display", "none").ok();
        let body = document.body()?;
        body.append_child(&input).ok()?;

        // Resolves on `change` (files picked) or `cancel`.
        let picked = js_sys::Promise::new(&mut |resolve, _| {
            let resolve = Rc::new(resolve);
            let done: Rc<RefCell<Vec<Closure<dyn FnMut()>>>> = Rc::default();
            for event in ["change", "cancel"] {
                let resolve = resolve.clone();
                let target = input.clone();
                let ok = event == "change";
                let cb = Closure::<dyn FnMut()>::new(move || {
                    let files = if ok { target.files() } else { None };
                    let _ = resolve.call1(
                        &JsValue::NULL,
                        &files.map(JsValue::from).unwrap_or(JsValue::NULL),
                    );
                });
                let _ = input.add_event_listener_with_callback(event, cb.as_ref().unchecked_ref());
                done.borrow_mut().push(cb);
            }
            // The closures live as long as the input.
            std::mem::forget(done);
        });
        input.click();
        let files = JsFuture::from(picked).await.ok();
        let _ = body.remove_child(&input);
        let files: web_sys::FileList = files.filter(|f| !f.is_null())?.unchecked_into();

        let mut handles = Vec::new();
        for i in 0..files.length() {
            let Some(file) = files.get(i) else {
                continue;
            };
            let Ok(buffer) = JsFuture::from(file.array_buffer()).await else {
                continue;
            };
            let bytes = js_sys::Uint8Array::new(&buffer).to_vec();
            let path = Path::new(vfs::USER_DIR).join(clean_name(&file.name()));
            vfs::insert_upload(&path, bytes);
            handles.push(FileHandle(path));
        }
        (!handles.is_empty()).then_some(handles)
    }
}
