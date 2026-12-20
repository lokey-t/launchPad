use std::io::{Read, Seek, SeekFrom};
use std::path::Path;

use lp_core::config::{AppCategory, AppEntry, AppItem};
use serde_json::{Value, json};

use super::resource::{metadata, open_file};
use crate::CancelToken;

pub(super) const DENIED: &str = "access_denied";
const INVALID: &str = "invalid_request";
const UNAVAILABLE: &str = "file_unavailable";

type Result<T> = std::result::Result<T, &'static str>;

pub(super) fn reply(id: &str, result: Result<Value>) -> Value {
    let (data, error) = match result {
        Ok(data) => (data, None),
        Err(code) => (Value::Null, Some(code)),
    };
    json!({"type":"files.result","requestId":id,"ok":error.is_none(),"result":data,"error":error})
}

#[derive(Clone, Copy)]
struct Entry<'a> {
    id: &'a str,
    name: &'a str,
    folder: Option<&'a str>,
    path: Option<&'a str>,
    virtual_folder: bool,
}

impl<'a> Entry<'a> {
    fn item(item: &'a AppItem, folder: Option<&'a str>) -> Self {
        Self {
            id: &item.id,
            name: &item.name,
            folder,
            path: item.path.as_deref(),
            virtual_folder: false,
        }
    }

    fn snapshot(self) -> Snapshot {
        Snapshot {
            id: self.id.to_owned(),
            name: self.name.to_owned(),
            folder: self.folder.map(str::to_owned),
            path: self.path.map(str::to_owned),
            virtual_folder: self.virtual_folder,
        }
    }
}

fn entries(category: &AppCategory) -> impl Iterator<Item = Entry<'_>> {
    category
        .entries
        .iter()
        .filter_map(|entry| match entry {
            AppEntry::App(item) => Some((Entry::item(item, None), &[][..])),
            AppEntry::Folder(folder) => Some((
                Entry {
                    id: &folder.id,
                    name: &folder.name,
                    folder: None,
                    path: None,
                    virtual_folder: true,
                },
                folder.items.as_slice(),
            )),
            AppEntry::Unknown(_) => None,
        })
        .flat_map(|(entry, children)| {
            std::iter::once(entry).chain(
                children
                    .iter()
                    .map(move |child| Entry::item(child, Some(entry.id))),
            )
        })
}

pub(super) struct Snapshot {
    id: String,
    name: String,
    folder: Option<String>,
    path: Option<String>,
    virtual_folder: bool,
}

impl Snapshot {
    fn still_present(&self, category: &AppCategory) -> bool {
        entries(category).any(|e| {
            e.id == self.id
                && e.virtual_folder == self.virtual_folder
                && e.path == self.path.as_deref()
        })
    }

    fn describe(&self) -> Value {
        let path = self.path.as_deref().map(Path::new);
        let (kind, size) = if self.virtual_folder {
            ("folder", None)
        } else {
            match path.and_then(metadata) {
                Some(info) if info.is_dir() => ("directory", None),
                Some(info) if info.is_file() => ("file", Some(info.len())),
                _ => ("missing", None),
            }
        };
        let extension = path
            .and_then(Path::extension)
            .and_then(|s| s.to_str())
            .filter(|s| !s.is_empty())
            .map(|s| format!(".{s}"))
            .unwrap_or_default();
        json!({"id":self.id,"name":self.name,"folderId":self.folder,"kind":kind,
               "extension":extension,"size":size,"readable":size.is_some()})
    }

    fn read(&self, offset: u64, count: usize) -> Result<Value> {
        let path = Path::new(self.path.as_deref().ok_or(UNAVAILABLE)?);
        let mut file = open_file(path).ok_or(UNAVAILABLE)?;
        let size = file.metadata().map_err(|_| UNAVAILABLE)?.len();
        let remaining = size.checked_sub(offset).ok_or(INVALID)?;
        let mut bytes = vec![0; remaining.min(count as u64) as usize];
        file.seek(SeekFrom::Start(offset))
            .map_err(|_| UNAVAILABLE)?;
        file.read_exact(&mut bytes).map_err(|_| UNAVAILABLE)?;
        metadata(path).ok_or(UNAVAILABLE)?;
        Ok(
            json!({"id":self.id,"offset":offset,"size":size,"base64":base64(&bytes),
                  "eof":offset+bytes.len() as u64==size}),
        )
    }
}

pub(super) enum Request {
    List(Vec<Snapshot>, Option<usize>),
    Read(Snapshot, u64, usize),
}

fn number(message: &Value, field: &str, default: u64, max: u64) -> Result<u64> {
    match message.get(field) {
        None => Ok(default),
        Some(value) => value.as_u64().filter(|n| *n <= max).ok_or(INVALID),
    }
}

impl Request {
    pub(super) fn parse(category: &AppCategory, message: &Value) -> Result<Self> {
        if message["type"] == "files.list" {
            let offset = number(message, "offset", 0, i32::MAX as u64)? as usize;
            let limit = number(message, "limit", 100, 100)? as usize;
            if limit == 0 {
                return Err(INVALID);
            }
            let mut selected = entries(category).skip(offset);
            let items = selected.by_ref().take(limit).map(Entry::snapshot).collect();
            let next = selected.next().map(|_| offset + limit);
            Ok(Self::List(items, next))
        } else {
            let id = message["id"]
                .as_str()
                .filter(|s| s.encode_utf16().count() <= 128)
                .ok_or(INVALID)?;
            let offset = number(message, "offset", 0, i64::MAX as u64)?;
            let count = number(message, "count", 65536, 65536)? as usize;
            if count == 0 {
                return Err(INVALID);
            }
            let item = entries(category)
                .find(|entry| !entry.virtual_folder && entry.id == id)
                .ok_or(DENIED)?;
            Ok(Self::Read(item.snapshot(), offset, count))
        }
    }

    pub(super) fn execute(self, cancel: &CancelToken) -> Result<Completed> {
        if cancel.is_cancelled() {
            return Err(DENIED);
        }
        match self {
            Self::Read(entry, offset, count) => {
                let chunk = entry.read(offset, count)?;
                Ok(Completed::Read(entry, chunk))
            }
            Self::List(items, next) => {
                let mut rows = Vec::with_capacity(items.len());
                for item in items {
                    if cancel.is_cancelled() {
                        return Err(DENIED);
                    }
                    let value = item.describe();
                    rows.push((item, value));
                }
                Ok(Completed::List(rows, next))
            }
        }
    }
}

pub(super) enum Completed {
    List(Vec<(Snapshot, Value)>, Option<usize>),
    Read(Snapshot, Value),
}

impl Completed {
    pub(super) fn deliver(self, category: &AppCategory) -> Result<Value> {
        match self {
            Self::Read(entry, chunk) => {
                entry.still_present(category).then_some(chunk).ok_or(DENIED)
            }
            Self::List(rows, next) => {
                let items: Vec<_> = rows
                    .into_iter()
                    .filter_map(|(entry, value)| entry.still_present(category).then_some(value))
                    .collect();
                Ok(json!({"items":items,"nextOffset":next}))
            }
        }
    }
}

fn base64(bytes: &[u8]) -> String {
    const ALPHABET: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut result = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for chunk in bytes.chunks(3) {
        let mut group = [0; 4];
        group[1..=chunk.len()].copy_from_slice(chunk);
        let bits = u32::from_be_bytes(group);
        for i in 0..4 {
            result.push(if i > chunk.len() {
                '='
            } else {
                ALPHABET[((bits >> (18 - 6 * i)) & 63) as usize] as char
            });
        }
    }
    result
}
