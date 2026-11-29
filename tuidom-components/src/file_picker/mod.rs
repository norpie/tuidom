#[cfg(test)]
mod tests;

use std::collections::{HashMap, HashSet};
use std::fs;
use std::io::{self, ErrorKind};
use std::path::{Path, PathBuf};

use tuidom::event::KeyCode;
use tuidom::style::{Color, FlexDirection, Length, Overflow, Style};
use tuidom_ui::{Callback, View, component, derived, effect, state, untracked, view};

use crate::tree::{Tree, TreeNode, TreeProps};

/// What a [`FilePicker`] picks.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum PickMode {
    /// A file. Enter on a folder opens or closes it.
    #[default]
    File,
    /// A folder. Files are left out, and Right opens a folder, since Enter picks it.
    Folder,
}

/// A [`Tree`] of the folders and files under `root`, calling `on_pick` with the path picked.
///
/// Folders come first, then files, each by name, and a folder is read when it is first opened.
/// Names starting with `.` are left out until `.` is pressed, which shows or hides them.
/// Backspace moves the root up to its parent folder, with the folder it left open and selected.
/// A line above the tree shows the selected path. A folder that cannot be read shows why in
/// place of its contents. Folders are read on the event task, so one on a slow disk holds the
/// screen until it is read; folders already read are not read again while the picker is mounted.
///
/// The keys are a tree's: Up and Down move, Right and Left open and close folders, and Enter
/// picks, or in [`PickMode::File`] opens or closes the folder selected.
///
/// `style` is merged over the picker's own and must bound its height, as a tree's must.
#[component]
pub fn FilePicker(
    root: PathBuf,
    on_pick: Callback<PathBuf>,
    #[prop(default)] mode: PickMode,
    #[prop(default)] style: Style,
) -> View {
    let at = state(untracked(|| root.get()));
    effect(move || at.set(root.get()));
    let listings = state(HashMap::<PathBuf, Listing>::new());
    let hidden = state(false);
    let expanded = state(HashSet::<String>::new());
    let selected = state(None::<String>);
    let on_pick = state(on_pick);

    let load = move |path: &Path| {
        if untracked(|| listings.with(|listings| !listings.contains_key(path))) {
            let listing = read(path);
            listings.update(|listings| {
                listings.insert(path.to_path_buf(), listing);
            });
        }
    };
    effect(move || load(&at.get()));

    let entries = derived(move || {
        let mut entries = HashMap::new();
        listings.with(|listings| {
            for entry in listings.values().flatten().flatten() {
                entries.insert(id(&entry.path), (entry.path.clone(), entry.dir));
            }
        });
        entries
    });
    let nodes = derived(move || {
        let (at, hidden, mode) = (at.get(), hidden.get(), mode.get());
        listings.with(|listings| nodes(&at, listings, hidden, mode))
    });
    effect(move || {
        let first = nodes.with(|nodes| nodes.first().map(|node| node.id.clone()));
        if untracked(|| selected.get()).is_none() && first.is_some() {
            selected.set(first);
        }
    });

    let entry = move |id: &str| entries.with(|entries| entries.get(id).cloned());
    let expand = move |id: String| {
        if let Some((path, true)) = entry(&id) {
            load(&path);
        }
    };
    let activate = move |id: String| {
        let Some((path, dir)) = entry(&id) else {
            return;
        };
        if dir && mode.get() == PickMode::File {
            let opening = expanded.with(|open| !open.contains(&id));
            expanded.update(|open| {
                if !open.remove(&id) {
                    open.insert(id);
                }
            });
            if opening {
                load(&path);
            }
        } else if let Some(on_pick) = on_pick.try_get() {
            on_pick.call(path);
        }
    };
    let up = move || {
        let current = at.get();
        let Some(parent) = current.parent() else {
            return;
        };
        let left = id(&current);
        expanded.update(|open| {
            open.insert(left.clone());
        });
        selected.set(Some(left));
        at.set(parent.to_path_buf());
    };
    let shown = move || {
        selected
            .get()
            .and_then(|id| entry(&id))
            .map_or_else(|| at.get(), |(path, _)| path)
            .to_string_lossy()
            .into_owned()
    };

    let frame = derived(move || {
        let mut frame = Style::new();
        frame.flex_direction(FlexDirection::Column);
        frame.overflow_y(Overflow::Clip);
        frame.merge(&style.get());
        frame
    });

    view! {
        box {
            style: frame.get(),
            on_key_press: move |ev| {
                if !ev.modifiers.is_empty() {
                    return;
                }
                match ev.code {
                    KeyCode::Char('.') => hidden.update(|hidden| *hidden = !*hidden),
                    KeyCode::Backspace => up(),
                    _ => return,
                }
                ev.prevent_default();
                ev.stop_propagation();
            },
            box {
                style: path_style(),
                text(shown()),
            },
            Tree {
                nodes: nodes.get(),
                expanded: expanded,
                selected: selected,
                on_activate: move |id: String| activate(id),
                on_expand: move |id: String| expand(id),
                style: tree_style(),
            },
        }
    }
}

/// A folder's contents, or why it could not be read.
type Listing = Result<Vec<Entry>, String>;

#[derive(Debug, Clone, PartialEq)]
struct Entry {
    name: String,
    path: PathBuf,
    dir: bool,
}

/// The contents of `path`, folders first and each by name.
fn read(path: &Path) -> Listing {
    let mut entries: Vec<Entry> = fs::read_dir(path)
        .map_err(|err| reason(&err))?
        .flatten()
        .map(|entry| {
            let path = entry.path();
            // Followed through a symlink, so a link to a folder opens like one.
            let dir = fs::metadata(&path).is_ok_and(|meta| meta.is_dir());
            Entry {
                name: entry.file_name().to_string_lossy().into_owned(),
                path,
                dir,
            }
        })
        .collect();
    entries.sort_by(|a, b| {
        (!a.dir, a.name.to_lowercase(), &a.name).cmp(&(!b.dir, b.name.to_lowercase(), &b.name))
    });
    Ok(entries)
}

fn reason(err: &io::Error) -> String {
    match err.kind() {
        ErrorKind::PermissionDenied => "permission denied".to_string(),
        ErrorKind::NotFound => "not found".to_string(),
        _ => err.to_string(),
    }
}

/// A path as a tree id. Lossy, so two paths differing only in bytes that are not UTF-8 would
/// share one; the entry it looks up is then one of them.
fn id(path: &Path) -> String {
    path.to_string_lossy().into_owned()
}

/// The tree under `path` as far as it has been read.
fn nodes(
    path: &Path,
    listings: &HashMap<PathBuf, Listing>,
    hidden: bool,
    mode: PickMode,
) -> Vec<TreeNode> {
    match listings.get(path) {
        None => Vec::new(),
        Some(Err(reason)) => vec![TreeNode::new(
            format!("{}\0error", id(path)),
            format!("({reason})"),
        )],
        Some(Ok(entries)) => entries
            .iter()
            .filter(|entry| hidden || !entry.name.starts_with('.'))
            .filter(|entry| entry.dir || mode == PickMode::File)
            .map(|entry| {
                if !entry.dir {
                    return TreeNode::new(id(&entry.path), entry.name.clone());
                }
                let node = TreeNode::new(id(&entry.path), format!("{}/", entry.name));
                if listings.contains_key(&entry.path) {
                    let children = nodes(&entry.path, listings, hidden, mode);
                    let expandable = !children.is_empty();
                    node.with_children(children).expandable(expandable)
                } else {
                    node.expandable(true)
                }
            })
            .collect(),
    }
}

fn path_style() -> Style {
    let mut style = Style::new();
    style.height(Length::Cells(1));
    style.flex_shrink(0.0);
    style.overflow_x(Overflow::Clip);
    style.color(Color::var("--muted-foreground"));
    style
}

fn tree_style() -> Style {
    let mut style = Style::new();
    style.flex_grow(1.0);
    style.min_height(Length::Cells(0));
    style
}
