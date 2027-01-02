//! Recordings kept in the browser (M27): a recording linked in the browser build is copied
//! into the site's private file storage (the Origin Private File System), so the song plays
//! along with it again after a reload without picking the file again. A desktop has the
//! files themselves.
//!
//! A recording is known by its size and file name (`<size>/<name>`, the path the song
//! links): the same file picked again finds its copy, and two different takes of one name
//! do not overwrite each other. The copies have a budget: at most [`MAX_KEPT`] of them and
//! [`BUDGET_BYTES`] together, the ones linked longest ago go first. The index of them lives
//! in `localStorage`; everything read back is treated as untrusted, and a browser without
//! the storage (or a full one) still plays the recording until the page closes.

// The budget is used by the browser build only; the desktop keeps no copies.
#![cfg_attr(not(target_arch = "wasm32"), allow(dead_code))]

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

/// How many recordings are kept.
pub(crate) const MAX_KEPT: usize = 6;
/// How many bytes of recordings are kept together.
pub(crate) const BUDGET_BYTES: u64 = 1_500_000_000;

/// One kept recording: its key and size, newest first in the index.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct Entry {
    /// The stored file's name ([`file_key`]).
    pub key: String,
    /// Its size in bytes.
    pub size: u64,
}

/// The path a song links a recording of `size` bytes named `name` by in the browser.
pub(crate) fn link_path(size: u64, name: &str) -> PathBuf {
    PathBuf::from(format!("{size}/{name}"))
}

/// The size of the recording a linked `path` names, or `None` for a path of another shape
/// (one linked on a desktop).
pub(crate) fn linked_size(path: &Path) -> Option<usize> {
    file_key(path)?;
    path.to_str()?.split_once('/')?.0.parse().ok()
}

/// The stored file's name for a linked `path` (`<size>/<name>`), or `None` for a path of
/// another shape (one linked on a desktop).
pub(crate) fn file_key(path: &Path) -> Option<String> {
    let text = path.to_str()?;
    let (size, name) = text.split_once('/')?;
    let size: u64 = size.parse().ok()?;
    let name: String = name
        .chars()
        .map(|c| {
            if c.is_control() || "/\\:".contains(c) {
                '_'
            } else {
                c
            }
        })
        .collect();
    (!name.trim().is_empty() && name.len() <= 200).then(|| format!("rec-{size}-{name}"))
}

/// The index after `key` (of `size` bytes) is kept: it first, then the others newest
/// first while they fit. Returns the new index and the keys that no longer fit (their
/// copies are to be removed). `None` when the recording itself is over the budget.
pub(crate) fn plan(index: &[Entry], key: &str, size: u64) -> Option<(Vec<Entry>, Vec<String>)> {
    if size > BUDGET_BYTES || key.is_empty() {
        return None;
    }
    let mut kept = vec![Entry {
        key: key.to_owned(),
        size,
    }];
    let mut total = size;
    let mut dropped = Vec::new();
    for entry in index.iter().filter(|entry| entry.key != key) {
        if kept.len() < MAX_KEPT && total.saturating_add(entry.size) <= BUDGET_BYTES {
            total = total.saturating_add(entry.size);
            kept.push(entry.clone());
        } else {
            dropped.push(entry.key.clone());
        }
    }
    Some((kept, dropped))
}

#[cfg(target_arch = "wasm32")]
pub(crate) use browser::{keep, load};

#[cfg(target_arch = "wasm32")]
mod browser {
    use std::cell::RefCell;
    use std::collections::HashMap;

    use js_sys::{Object, Reflect};
    use wasm_bindgen::{JsCast, JsValue};

    use super::{Entry, plan};
    use crate::browser_save::{await_call, describe};

    /// The `localStorage` key of the index.
    const INDEX: &str = "gscore.recordings";

    thread_local! {
        /// Recordings picked in this page that the storage did not take (no storage, or
        /// full): they play until the page closes.
        static IN_PAGE: RefCell<HashMap<String, Vec<u8>>> = RefCell::new(HashMap::new());
    }

    /// Keeps `bytes` under `key`, for this page at least. `Err` says why it will not be
    /// there after a reload (it still plays now).
    pub(crate) async fn keep(key: &str, bytes: Vec<u8>) -> Result<(), String> {
        let size = u64::try_from(bytes.len()).unwrap_or(u64::MAX);
        let Some((index, dropped)) = plan(&read_index(), key, size) else {
            IN_PAGE.with(|page| page.borrow_mut().insert(key.to_owned(), bytes));
            return Err("it is too large to keep in the browser".to_owned());
        };
        let stored = write(key, &bytes).await;
        if let Err(error) = stored {
            IN_PAGE.with(|page| page.borrow_mut().insert(key.to_owned(), bytes));
            return Err(error);
        }
        if let Ok(folder) = folder().await {
            for old in &dropped {
                let _ = await_call(&folder, "removeEntry", Some(&JsValue::from_str(old))).await;
            }
        }
        write_index(&index);
        Ok(())
    }

    /// The recording kept under `key`, from this page or the storage.
    pub(crate) async fn load(key: &str) -> Result<Vec<u8>, String> {
        if let Some(bytes) = IN_PAGE.with(|page| page.borrow().get(key).cloned()) {
            return Ok(bytes);
        }
        let folder = folder().await?;
        let handle = await_call(&folder, "getFileHandle", Some(&JsValue::from_str(key)))
            .await
            .map_err(|_| "it is no longer kept in this browser: link it again".to_owned())?;
        let file = await_call(&handle, "getFile", None).await?;
        let buffer = await_call(&file, "arrayBuffer", None).await?;
        let array = js_sys::Uint8Array::new(&buffer);
        let mut bytes = vec![0_u8; array.length() as usize];
        array.copy_to(&mut bytes);
        // Used now: it goes to the front, so it is kept longest.
        let size = u64::try_from(bytes.len()).unwrap_or(u64::MAX);
        if let Some((index, _)) = plan(&read_index(), key, size) {
            write_index(&index);
        }
        Ok(bytes)
    }

    /// The site's private folder.
    async fn folder() -> Result<JsValue, String> {
        let window = web_sys::window().ok_or("no browser window")?;
        let storage =
            Reflect::get(&window.navigator(), &JsValue::from_str("storage")).map_err(describe)?;
        if storage.is_undefined() {
            return Err("this browser keeps no files for a site".to_owned());
        }
        await_call(&storage, "getDirectory", None).await
    }

    async fn write(key: &str, bytes: &[u8]) -> Result<(), String> {
        let folder = folder().await?;
        let options = Object::new();
        Reflect::set(&options, &JsValue::from_str("create"), &JsValue::TRUE).map_err(describe)?;
        let name = JsValue::from_str(key);
        let get = Reflect::get(&folder, &JsValue::from_str("getFileHandle"))
            .map_err(describe)?
            .dyn_into::<js_sys::Function>()
            .map_err(|_| "this browser keeps no files for a site".to_owned())?;
        let promise = get
            .call2(&folder, &name, &options)
            .map_err(describe)?
            .dyn_into::<js_sys::Promise>()
            .map_err(|_| "the browser's storage answered no promise".to_owned())?;
        let handle = wasm_bindgen_futures::JsFuture::from(promise)
            .await
            .map_err(describe)?;
        crate::browser_save::write(&handle, bytes).await
    }

    fn storage() -> Option<web_sys::Storage> {
        web_sys::window()?.local_storage().ok()?
    }

    fn read_index() -> Vec<Entry> {
        storage()
            .and_then(|storage| storage.get_item(INDEX).ok()?)
            .and_then(|text| serde_json::from_str(&text).ok())
            .unwrap_or_default()
    }

    fn write_index(index: &[Entry]) {
        if let (Some(storage), Ok(text)) = (storage(), serde_json::to_string(index)) {
            let _ = storage.set_item(INDEX, &text);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entry(key: &str, size: u64) -> Entry {
        Entry {
            key: key.to_owned(),
            size,
        }
    }

    #[test]
    fn a_link_path_gives_a_safe_key_and_a_desktop_path_none() {
        let path = link_path(5_242_880, "take 1.wav");
        assert_eq!(path.file_name().unwrap(), "take 1.wav");
        assert_eq!(file_key(&path).as_deref(), Some("rec-5242880-take 1.wav"));
        assert_eq!(file_key(Path::new("/home/someone/take.wav")), None);
        assert_eq!(file_key(Path::new("12/")), None);
        assert_eq!(
            file_key(Path::new("12/a:b\\c")).as_deref(),
            Some("rec-12-a_b_c")
        );
    }

    #[test]
    fn the_newest_goes_first_and_the_oldest_beyond_the_budget_go() {
        let index: Vec<Entry> = (0..MAX_KEPT)
            .map(|n| entry(&format!("k{n}"), 1_000))
            .collect();
        let (kept, dropped) = plan(&index, "new", 10).unwrap();
        assert_eq!(kept.first().unwrap().key, "new");
        assert_eq!(kept.len(), MAX_KEPT);
        assert_eq!(dropped, vec![format!("k{}", MAX_KEPT - 1)]);

        // Linked again: moved to the front, not kept twice.
        let (kept, dropped) = plan(&index, "k3", 1_000).unwrap();
        assert_eq!(kept.first().unwrap().key, "k3");
        assert_eq!(kept.len(), MAX_KEPT);
        assert!(dropped.is_empty());

        // Over the budget together: the older ones go.
        let big = vec![entry("a", BUDGET_BYTES / 2), entry("b", BUDGET_BYTES / 2)];
        let (kept, dropped) = plan(&big, "c", BUDGET_BYTES / 2).unwrap();
        assert_eq!(kept.len(), 2);
        assert_eq!(dropped, vec!["b".to_owned()]);
        assert!(plan(&big, "huge", BUDGET_BYTES + 1).is_none());
    }
}
