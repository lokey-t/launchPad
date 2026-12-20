use std::collections::{HashMap, HashSet};

use pinyin::ToPinyin;

use crate::config::{AppCategory, AppEntry, AppFolder, AppItem, LauncherConfig};
use time::OffsetDateTime;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Collapsed {
    pub folder_id: String,
    pub remaining_item_id: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MergeOutcome {
    pub folder_id: String,
    pub collapsed: Vec<Collapsed>,
}

fn same_non_empty_path(a: Option<&str>, b: Option<&str>) -> bool {
    match (a, b) {
        (Some(x), Some(y)) if !x.is_empty() && !y.is_empty() => {
            if x.is_ascii() && y.is_ascii() {
                x.eq_ignore_ascii_case(y)
            } else {
                x.to_uppercase() == y.to_uppercase()
            }
        }
        _ => false,
    }
}

pub fn owner_index(config: &LauncherConfig, entry_id: &str) -> Option<usize> {
    config.categories.iter().position(|cat| {
        cat.visible_entries().any(|entry| match entry {
            AppEntry::App(item) => item.id == entry_id,
            AppEntry::Folder(folder) => {
                folder.id == entry_id || folder.items.iter().any(|item| item.id == entry_id)
            }
            AppEntry::Unknown(_) => false,
        })
    })
}

pub fn owner<'a>(config: &'a LauncherConfig, entry_id: &str) -> Option<&'a AppCategory> {
    owner_index(config, entry_id).map(|idx| &config.categories[idx])
}

fn find_item_path(config: &LauncherConfig, entry_id: &str) -> Option<Option<String>> {
    for cat in &config.categories {
        for entry in cat.visible_entries() {
            match entry {
                AppEntry::App(item) if item.id == entry_id => return Some(item.path.clone()),
                AppEntry::Folder(folder) => {
                    if let Some(item) = folder.items.iter().find(|i| i.id == entry_id) {
                        return Some(item.path.clone());
                    }
                }
                _ => {}
            }
        }
    }
    None
}

fn find_folder<'a>(
    config: &'a LauncherConfig,
    folder_id: &str,
) -> Option<&'a crate::config::AppFolder> {
    for cat in &config.categories {
        for entry in cat.visible_entries() {
            if let AppEntry::Folder(folder) = entry
                && folder.id == folder_id
            {
                return Some(folder);
            }
        }
    }
    None
}

fn find_folder_mut<'a>(
    config: &'a mut LauncherConfig,
    folder_id: &str,
) -> Option<&'a mut crate::config::AppFolder> {
    for cat in &mut config.categories {
        for entry in cat.visible_entries_mut() {
            if let AppEntry::Folder(folder) = entry
                && folder.id == folder_id
            {
                return Some(folder);
            }
        }
    }
    None
}

fn entry_exists_visible(config: &LauncherConfig, entry_id: &str) -> bool {
    owner_index(config, entry_id).is_some()
}

fn detach_entry(config: &mut LauncherConfig, entry_id: &str) -> Option<AppEntry> {
    for cat in &mut config.categories {
        if let Some(pos) = cat
            .entries
            .iter()
            .position(|e| e.is_visible() && e.id() == Some(entry_id))
        {
            return Some(cat.entries.remove(pos));
        }
        for entry in &mut cat.entries {
            if let AppEntry::Folder(folder) = entry
                && let Some(pos) = folder.items.iter().position(|i| i.id == entry_id)
            {
                return Some(AppEntry::App(folder.items.remove(pos)));
            }
        }
    }
    None
}

fn detach_app_item(config: &mut LauncherConfig, entry_id: &str) -> Option<AppItem> {
    match detach_entry(config, entry_id) {
        Some(AppEntry::App(item)) => Some(item),
        _ => None,
    }
}

fn visible_to_raw_insert_index(entries: &[AppEntry], visible_index: usize) -> usize {
    let mut seen_visible = 0;
    for (raw_idx, entry) in entries.iter().enumerate() {
        if !entry.is_visible() {
            continue;
        }
        if seen_visible == visible_index {
            return raw_idx;
        }
        seen_visible += 1;
    }
    entries.len()
}

pub fn into_folder(
    config: &mut LauncherConfig,
    entry_id: &str,
    folder_id: &str,
    mut index: usize,
) -> Option<Vec<Collapsed>> {
    let item_path = find_item_path(config, entry_id)?;
    let folder = find_folder(config, folder_id)?;
    if folder.items.iter().any(|existing| {
        existing.id != entry_id
            && same_non_empty_path(existing.path.as_deref(), item_path.as_deref())
    }) {
        return None;
    }
    if let Some(prev) = folder.items.iter().position(|i| i.id == entry_id)
        && prev < index
    {
        index -= 1;
    }

    let item = detach_app_item(config, entry_id)?;
    let target = find_folder_mut(config, folder_id)?;
    let clamped = index.min(target.items.len());
    target.items.insert(clamped, item);

    let collapsed = collapse_small_folders(config, Some(folder_id));
    normalize_order(config);
    Some(collapsed)
}

pub fn into_category(
    config: &mut LauncherConfig,
    entry_id: &str,
    category_id: &str,
    mut index: usize,
    global_index: Option<usize>,
) -> Option<Vec<Collapsed>> {
    let cat_idx = config.categories.iter().position(|c| c.id == category_id)?;
    if !entry_exists_visible(config, entry_id) {
        return None;
    }

    normalize_order(config);
    let mut order = config.global_order.clone();
    let old_global = order.iter().position(|id| id == entry_id);

    let previous = config.categories[cat_idx]
        .visible_entries()
        .position(|e| e.id() == Some(entry_id));
    if let Some(prev) = previous
        && prev < index
    {
        index -= 1;
    }

    let detached = detach_entry(config, entry_id)?;
    let visible_len = config.categories[cat_idx].visible_entries().count();
    let raw_idx =
        visible_to_raw_insert_index(&config.categories[cat_idx].entries, index.min(visible_len));
    config.categories[cat_idx].entries.insert(raw_idx, detached);

    if let Some(mut destination) = global_index {
        if let Some(old) = old_global
            && old < destination
        {
            destination -= 1;
        }
        order.retain(|id| id != entry_id);
        let clamped = destination.min(order.len());
        order.insert(clamped, entry_id.to_string());
        config.global_order = order;
    }

    let collapsed = collapse_small_folders(config, None);
    normalize_order(config);
    Some(collapsed)
}

/// Inserts a newly constructed `AppItem` directly into an existing folder at `index`.
pub fn insert_item_into_folder(
    config: &mut LauncherConfig,
    folder_id: &str,
    item: AppItem,
    index: usize,
) -> bool {
    let Some(folder) = find_folder(config, folder_id) else {
        return false;
    };
    if folder.items.iter().any(|existing| {
        existing.id == item.id
            || same_non_empty_path(existing.path.as_deref(), item.path.as_deref())
    }) {
        return false;
    }
    let Some(target) = find_folder_mut(config, folder_id) else {
        return false;
    };
    let clamped = index.min(target.items.len());
    target.items.insert(clamped, item);
    normalize_order(config);
    true
}

/// Merges `dragged_id` and top-level `target_id` into a new folder `"<target.name> 等"`,
/// replacing `target` in its category and `global_order`, placing `target` first and `dragged` second.
pub fn merge_into_new_folder(
    config: &mut LauncherConfig,
    dragged_id: &str,
    target_id: &str,
) -> Option<MergeOutcome> {
    if dragged_id == target_id {
        return None;
    }

    let mut target_loc = None;
    for (ci, cat) in config.categories.iter().enumerate() {
        for (ei, entry) in cat.entries.iter().enumerate() {
            if let AppEntry::App(item) = entry
                && item.id == target_id
            {
                target_loc = Some((ci, ei, item.path.clone(), item.name.clone()));
                break;
            }
        }
        if target_loc.is_some() {
            break;
        }
    }
    let (target_cat_idx, target_raw_idx, target_path, target_name) = target_loc?;

    let dragged_path = find_item_path(config, dragged_id)?;
    if same_non_empty_path(target_path.as_deref(), dragged_path.as_deref()) {
        return None;
    }

    normalize_order(config);

    let mut folder = AppFolder::new(format!("{target_name} 等"));
    folder.added_at = Some(OffsetDateTime::now_utc());
    let folder_id = folder.id.clone();

    let AppEntry::App(target_item) = std::mem::replace(
        &mut config.categories[target_cat_idx].entries[target_raw_idx],
        AppEntry::Folder(folder),
    ) else {
        return None;
    };

    if let Some(slot) = config.global_order.iter_mut().find(|id| *id == target_id) {
        *slot = folder_id.clone();
    }

    let Some(dragged_item) = detach_app_item(config, dragged_id) else {
        config.categories[target_cat_idx].entries[target_raw_idx] = AppEntry::App(target_item);
        if let Some(slot) = config.global_order.iter_mut().find(|id| *id == &folder_id) {
            *slot = target_id.to_string();
        }
        return None;
    };

    if let Some(folder_ref) = find_folder_mut(config, &folder_id) {
        folder_ref.items.push(target_item);
        folder_ref.items.push(dragged_item);
    }

    let collapsed = collapse_small_folders(config, Some(&folder_id));
    normalize_order(config);
    Some(MergeOutcome {
        folder_id,
        collapsed,
    })
}

pub fn collapse_small_folders(
    config: &mut LauncherConfig,
    keep_folder_id: Option<&str>,
) -> Vec<Collapsed> {
    let mut collapsed = Vec::new();
    for cat in &mut config.categories {
        let mut idx = 0;
        while idx < cat.entries.len() {
            let action = match &cat.entries[idx] {
                AppEntry::Folder(folder)
                    if Some(folder.id.as_str()) != keep_folder_id && folder.items.len() <= 1 =>
                {
                    Some((folder.id.clone(), folder.items.len()))
                }
                _ => None,
            };

            let Some((folder_id, count)) = action else {
                idx += 1;
                continue;
            };

            if count == 1 {
                if let AppEntry::Folder(folder) = &mut cat.entries[idx] {
                    let remaining = folder.items.remove(0);
                    let remaining_id = remaining.id.clone();
                    if let Some(slot) = config.global_order.iter_mut().find(|id| **id == folder_id)
                    {
                        *slot = remaining_id.clone();
                    }
                    collapsed.push(Collapsed {
                        folder_id,
                        remaining_item_id: remaining_id,
                    });
                    cat.entries[idx] = AppEntry::App(remaining);
                }
                idx += 1;
            } else {
                cat.entries.remove(idx);
                config.global_order.retain(|id| id != &folder_id);
            }
        }
    }
    normalize_order(config);
    collapsed
}

pub fn normalize_order(config: &mut LauncherConfig) {
    let ids: Vec<String> = config
        .categories
        .iter()
        .flat_map(|c| c.entries.iter())
        .filter_map(|e| e.id().map(str::to_string))
        .collect();
    let valid: HashSet<&str> = ids.iter().map(String::as_str).collect();

    let mut normalized = Vec::with_capacity(ids.len());
    let mut seen = HashSet::with_capacity(ids.len());

    for id in &config.global_order {
        if valid.contains(id.as_str()) && seen.insert(id.clone()) {
            normalized.push(id.clone());
        }
    }
    for id in ids {
        if seen.insert(id.clone()) {
            normalized.push(id);
        }
    }

    config.global_order = normalized;
}

pub fn should_show_category_tab(config: &LauncherConfig, category: &AppCategory) -> bool {
    category.name != "未分类" || config.categories.iter().any(|c| c.name != "未分类")
}

pub fn rename_entry(config: &mut LauncherConfig, entry_id: &str, new_name: &str) -> bool {
    let trimmed = new_name.trim();
    if trimmed.is_empty() {
        return false;
    }
    for cat in &mut config.categories {
        for entry in cat.visible_entries_mut() {
            match entry {
                AppEntry::App(item) if item.id == entry_id => {
                    item.name = trimmed.to_string();
                    return true;
                }
                AppEntry::Folder(folder) if folder.id == entry_id => {
                    folder.name = trimmed.to_string();
                    return true;
                }
                AppEntry::Folder(folder) => {
                    if let Some(child) = folder.items.iter_mut().find(|i| i.id == entry_id) {
                        child.name = trimmed.to_string();
                        return true;
                    }
                }
                _ => {}
            }
        }
    }
    false
}

pub fn update_item_custom_icon(
    config: &mut LauncherConfig,
    item_id: &str,
    custom_icon_path: Option<String>,
) -> bool {
    for cat in &mut config.categories {
        for entry in cat.visible_entries_mut() {
            match entry {
                AppEntry::App(item) if item.id == item_id => {
                    item.custom_icon_path = custom_icon_path;
                    return true;
                }
                AppEntry::Folder(folder) => {
                    if let Some(child) = folder.items.iter_mut().find(|i| i.id == item_id) {
                        child.custom_icon_path = custom_icon_path;
                        return true;
                    }
                }
                _ => {}
            }
        }
    }
    false
}

pub fn update_item_icon_appearance(
    config: &mut LauncherConfig,
    item_id: &str,
    icon_background: Option<String>,
    icon_opacity: Option<f64>,
) -> bool {
    let clamped_opacity = icon_opacity.map(|v| {
        if v.is_finite() {
            v.clamp(0.0, 1.0)
        } else {
            0.0
        }
    });
    for cat in &mut config.categories {
        for entry in cat.visible_entries_mut() {
            match entry {
                AppEntry::App(item) if item.id == item_id => {
                    item.icon_background = icon_background;
                    item.icon_opacity = clamped_opacity;
                    return true;
                }
                AppEntry::Folder(folder) => {
                    if let Some(child) = folder.items.iter_mut().find(|i| i.id == item_id) {
                        child.icon_background = icon_background;
                        child.icon_opacity = clamped_opacity;
                        return true;
                    }
                }
                _ => {}
            }
        }
    }
    false
}

/// Dissolves a folder in place into its owning category, preserving item positions and `global_order`.
pub fn dissolve_folder(config: &mut LauncherConfig, folder_id: &str) -> bool {
    for cat in &mut config.categories {
        let Some(pos) = cat
            .entries
            .iter()
            .position(|e| matches!(e, AppEntry::Folder(f) if f.id == folder_id))
        else {
            continue;
        };
        let AppEntry::Folder(folder) = cat.entries.remove(pos) else {
            return false;
        };
        let child_ids: Vec<String> = folder.items.iter().map(|i| i.id.clone()).collect();
        cat.entries
            .splice(pos..pos, folder.items.into_iter().map(AppEntry::App));
        if let Some(g_pos) = config.global_order.iter().position(|id| id == folder_id) {
            config.global_order.splice(g_pos..=g_pos, child_ids);
        }
        normalize_order(config);
        return true;
    }
    false
}

/// Removes an entry (or dissolves a folder if `entry_id` points to a folder, matching C# `RemoveEntry`).
pub fn remove_entry(config: &mut LauncherConfig, entry_id: &str) -> Option<Vec<Collapsed>> {
    enum Action {
        Dissolved,
        RemovedItem,
    }
    let mut action = None;
    for cat in &mut config.categories {
        if let Some(pos) = cat
            .entries
            .iter()
            .position(|e| e.is_visible() && e.id() == Some(entry_id))
        {
            match cat.entries.remove(pos) {
                AppEntry::Folder(folder) => {
                    let child_ids: Vec<String> =
                        folder.items.iter().map(|i| i.id.clone()).collect();
                    cat.entries
                        .splice(pos..pos, folder.items.into_iter().map(AppEntry::App));
                    if let Some(g_pos) = config.global_order.iter().position(|id| id == entry_id) {
                        config.global_order.splice(g_pos..=g_pos, child_ids);
                    }
                    action = Some(Action::Dissolved);
                }
                _ => {
                    config.global_order.retain(|id| id != entry_id);
                    action = Some(Action::RemovedItem);
                }
            }
            break;
        }
        for entry in cat.visible_entries_mut() {
            if let AppEntry::Folder(folder) = entry
                && let Some(pos) = folder.items.iter().position(|i| i.id == entry_id)
            {
                folder.items.remove(pos);
                action = Some(Action::RemovedItem);
                break;
            }
        }
        if action.is_some() {
            break;
        }
    }

    match action? {
        Action::Dissolved => {
            normalize_order(config);
            Some(Vec::new())
        }
        Action::RemovedItem => {
            let collapsed = collapse_small_folders(config, None);
            normalize_order(config);
            Some(collapsed)
        }
    }
}

/// Deletes a category from `config.categories` without touching disk files, matching C# `DeleteCat_Click`.
pub fn delete_category(config: &mut LauncherConfig, category_id: &str) -> bool {
    let before = config.categories.len();
    config.categories.retain(|c| c.id != category_id);
    if config.categories.len() == before {
        return false;
    }
    normalize_order(config);
    true
}

/// Inserts a new entry into `category_idx` at an optional visible slot and optional global slot.
pub fn insert_entry_at(
    config: &mut LauncherConfig,
    category_idx: usize,
    entry: AppEntry,
    visible_index: Option<usize>,
    global_index: Option<usize>,
) -> bool {
    let Some(cat) = config.categories.get_mut(category_idx) else {
        return false;
    };
    let Some(id) = entry.id().map(str::to_string) else {
        return false;
    };
    let visible_len = cat.visible_entries().count();
    let target_vis = visible_index.unwrap_or(visible_len).min(visible_len);
    let raw_idx = visible_to_raw_insert_index(&cat.entries, target_vis);
    cat.entries.insert(raw_idx, entry);

    normalize_order(config);
    if let Some(g_idx) = global_index {
        config.global_order.retain(|existing| existing != &id);
        let clamped = g_idx.min(config.global_order.len());
        config.global_order.insert(clamped, id);
    }
    normalize_order(config);
    true
}

/// Stamps `last_opened_at = now_utc()` on the matching `AppItem` (top-level or inside a folder).
pub fn mark_opened(config: &mut LauncherConfig, item_id: &str) -> bool {
    let now = Some(OffsetDateTime::now_utc());
    for cat in &mut config.categories {
        for entry in &mut cat.entries {
            match entry {
                AppEntry::App(item) if item.id == item_id => {
                    item.last_opened_at = now;
                    return true;
                }
                AppEntry::Folder(folder) => {
                    if let Some(child) = folder.items.iter_mut().find(|i| i.id == item_id) {
                        child.last_opened_at = now;
                        return true;
                    }
                }
                _ => {}
            }
        }
    }
    false
}

pub mod sort {
    use super::*;

    #[derive(Debug, Clone, Copy, PartialEq, Eq)]
    pub enum EntrySortMode {
        Added,
        Name,
        Opened,
    }

    pub fn name_sort_key(name: &str) -> (String, String) {
        let mut pinyin_key = String::with_capacity(name.len() * 2);
        for ch in name.chars() {
            if let Some(py) = ch.to_pinyin() {
                pinyin_key.push_str(py.plain());
            } else {
                for lc in ch.to_lowercase() {
                    pinyin_key.push(lc);
                }
            }
        }
        (pinyin_key, name.to_lowercase())
    }

    fn sort_indices(entries: &[&AppEntry], mode: EntrySortMode) -> Vec<usize> {
        let mut indices: Vec<usize> = (0..entries.len()).collect();
        match mode {
            EntrySortMode::Added => {
                indices.sort_by(|&a, &b| entries[b].added_at().cmp(&entries[a].added_at()));
            }
            EntrySortMode::Opened => {
                indices.sort_by(|&a, &b| {
                    entries[b]
                        .last_opened_at()
                        .cmp(&entries[a].last_opened_at())
                });
            }
            EntrySortMode::Name => {
                let keys: Vec<(String, String)> = entries
                    .iter()
                    .map(|e| name_sort_key(e.name().unwrap_or("")))
                    .collect();
                indices.sort_by(|&a, &b| keys[a].cmp(&keys[b]));
            }
        }
        indices
    }

    pub fn order(entries: &[AppEntry], mode: EntrySortMode) -> Vec<AppEntry> {
        let refs: Vec<&AppEntry> = entries.iter().collect();
        sort_indices(&refs, mode)
            .into_iter()
            .map(|i| entries[i].clone())
            .collect()
    }

    pub fn apply(config: &mut LauncherConfig, category_id: Option<&str>, mode: EntrySortMode) {
        normalize_order(config);

        if let Some(cid) = category_id
            && !config.categories.iter().any(|c| c.id == cid)
        {
            return;
        }

        let mut by_id: HashMap<&str, &AppEntry> = HashMap::new();
        for cat in &config.categories {
            for entry in cat.visible_entries() {
                if let Some(id) = entry.id() {
                    by_id.insert(id, entry);
                }
            }
        }

        let source: Vec<&AppEntry> = match category_id {
            None => config
                .global_order
                .iter()
                .filter_map(|id| by_id.get(id.as_str()).copied())
                .collect(),
            Some(cid) => config
                .categories
                .iter()
                .find(|c| c.id == cid)
                .map(|c| c.visible_entries().collect())
                .unwrap_or_default(),
        };

        let sorted_ids: Vec<String> = sort_indices(&source, mode)
            .into_iter()
            .filter_map(|i| source[i].id().map(str::to_string))
            .collect();

        let target_ids: HashSet<String> = sorted_ids.iter().cloned().collect();
        let mut sorted_iter = sorted_ids.into_iter();
        for slot in &mut config.global_order {
            if target_ids.contains(slot.as_str())
                && let Some(next_id) = sorted_iter.next()
            {
                *slot = next_id;
            }
        }

        let rank: HashMap<&str, usize> = config
            .global_order
            .iter()
            .enumerate()
            .map(|(i, id)| (id.as_str(), i))
            .collect();

        for cat in &mut config.categories {
            if category_id.is_some_and(|cid| cat.id != cid) {
                continue;
            }
            let visible_slots: Vec<usize> = cat
                .entries
                .iter()
                .enumerate()
                .filter(|(_, e)| e.is_visible())
                .map(|(i, _)| i)
                .collect();
            let mut extracted: Vec<AppEntry> = Vec::with_capacity(visible_slots.len());
            for &slot in visible_slots.iter().rev() {
                extracted.push(cat.entries.remove(slot));
            }
            extracted.reverse();
            extracted.sort_by_key(|e| {
                e.id()
                    .and_then(|id| rank.get(id).copied())
                    .unwrap_or(usize::MAX)
            });
            for (slot, entry) in visible_slots.into_iter().zip(extracted) {
                cat.entries.insert(slot, entry);
            }
        }
    }
}
