#[cfg(test)]
mod tests;

use std::collections::{HashMap, HashSet};
use std::fs;
use std::future::Future;
use std::io::{self, ErrorKind};
use std::path::{Path, PathBuf};
use std::ptr;
use std::sync::Arc;
use std::task::{Context, Poll, Waker};

use async_trait::async_trait;
use tokio::runtime::Handle;
use tokio::task::AbortHandle;
use tuidom::event::KeyCode;
use tuidom::style::{Color, FlexDirection, Length, Overflow, Style};
use tuidom_ui::{
    Callback, NodeRef, Signal, View, batch, component, derived, effect, on_cleanup, state,
    untracked, view,
};

use crate::inherit::inherited;
use crate::tree::{Tree, TreeNode};

/// What a [`FilePicker`] picks.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
#[non_exhaustive]
pub enum PickMode {
    /// A file. Enter on a folder opens or closes it.
    #[default]
    File,
    /// A folder. Files are left out, and Right opens a folder, since Enter picks it.
    Folder,
}

/// One folder or file a [`FileSource`] lists.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub struct FileEntry {
    /// The name shown, the last part of `path`.
    pub name: String,
    /// Where it is, as the source names it. Opening a folder asks the source to list this.
    pub path: PathBuf,
    /// Whether it is a folder, which opens, rather than a file.
    pub dir: bool,
    /// Muted text drawn after the name, such as a size. Empty means none.
    pub detail: String,
}

impl FileEntry {
    /// An entry with no detail.
    pub fn new(name: impl Into<String>, path: impl Into<PathBuf>, dir: bool) -> Self {
        FileEntry {
            name: name.into(),
            path: path.into(),
            dir,
            detail: String::new(),
        }
    }

    /// Sets the muted text drawn after the name.
    pub fn detail(mut self, detail: impl Into<String>) -> Self {
        self.detail = detail.into();
        self
    }
}

/// Where a [`FilePicker`] reads folders from: the local disk with [`LocalFiles`], or anything
/// else an app can list, such as another machine's folders over its own connection. Implement it
/// under [`async_trait`](crate::async_trait).
#[async_trait]
pub trait FileSource: Send + Sync {
    /// The folders and files in `folder`, in any order, or why it cannot be read, shown in
    /// place of its contents.
    async fn list(&self, folder: &Path) -> Result<Vec<FileEntry>, String>;
}

/// Sources compare by identity, so a picker given the same source again keeps what it has read.
impl PartialEq for dyn FileSource {
    fn eq(&self, other: &Self) -> bool {
        ptr::addr_eq(self, other)
    }
}

/// The local file system, read with `std::fs` as soon as a folder is asked for.
#[derive(Debug, Clone, Copy, Default)]
pub struct LocalFiles;

#[async_trait]
impl FileSource for LocalFiles {
    async fn list(&self, folder: &Path) -> Result<Vec<FileEntry>, String> {
        read(folder)
    }
}

/// A re-read of one folder, held by a mounted [`FilePicker`]. Compares by identity.
#[derive(Clone)]
struct Reload(Arc<dyn Fn(&Path) + Send + Sync>);

impl PartialEq for Reload {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.0, &other.0)
    }
}

/// A handle for asking a mounted [`FilePicker`] to read a folder again, passed as its `picker_ref`.
///
/// It holds the picker while the picker is mounted and is empty otherwise; on an empty handle
/// [`refresh`](Self::refresh) does nothing. Make one with [`file_picker_ref`].
#[derive(Clone, Copy, PartialEq)]
pub struct FilePickerRef {
    slot: Signal<Option<Reload>>,
}

/// A fresh, empty handle, for an optional prop the caller may leave out.
impl Default for FilePickerRef {
    fn default() -> Self {
        file_picker_ref()
    }
}

/// Create an empty [`FilePickerRef`], owned by the current scope.
pub fn file_picker_ref() -> FilePickerRef {
    FilePickerRef { slot: state(None) }
}

impl FilePickerRef {
    /// Reads `folder` again from the picker's source, for a folder that changed or one that
    /// failed to read. Does nothing for a folder the picker has never asked for, or while no
    /// picker holds the handle.
    ///
    /// The folder's old listing stays shown until the new one arrives, and what is open and
    /// selected is left alone, though a selection whose row is gone moves to the first row once the
    /// new listing has arrived. A path written to `selected` while a folder above it is being read,
    /// for the first time or again, is held until the listing arrives, so an app that made an
    /// entry calls this on its folder and then writes `selected`.
    pub fn refresh(&self, folder: &Path) {
        if let Some(Reload(reload)) = untracked(|| self.slot.try_get()).flatten() {
            reload(folder);
        }
    }
}

/// A [`Tree`] of the folders and files under `root`, calling `on_pick` with the path picked.
///
/// Folders come first, then files, each by name, and a folder is read from `source` when it is
/// first opened. Names starting with `.` are left out until `.` is pressed, which shows or hides
/// them. Backspace moves the root up to its parent folder, with the folder it left open and
/// selected, unless `keep_root` is set: then the root stays and Backspace is left to the app's
/// own handlers. A line above the tree shows the selected path. A folder that cannot be read shows
/// why beside its name, as a leaf. Folders already read are not read again while the picker is
/// mounted.
///
/// `source` is the local disk unless given. A listing that is ready when first asked for, as
/// [`LocalFiles`]' always is, shows at once, so a local folder is read on the event task and one
/// on a slow disk holds the screen until it is read. One that is not is awaited on a Tokio task,
/// the folder labelled `loading…` until it arrives; unmounting the picker aborts the task, and
/// outside a Tokio runtime the folder stays loading. Paths are taken apart by this machine's
/// rules, which Backspace uses to find a parent folder.
///
/// The keys are a tree's: Up and Down move, Right and Left open and close folders, and Enter
/// picks, or in [`PickMode::File`] opens or closes the folder selected.
///
/// Given `selected`, the app may read and write the selected path. A path written under the root
/// opens the folders above it and selects it once it is listed; one that is not shown (outside
/// the root, hidden by `.`, or not listed) moves the selection to the first row. While a folder
/// above the path is being read, for the first time or again, the path is held until the listing
/// arrives, so an app that made an entry calls [`refresh`](FilePickerRef::refresh) on its folder
/// and then writes `selected`.
///
/// A folder is read once, so one that changes on disk is not seen again unless the app gives
/// `picker_ref` and calls [`refresh`](FilePickerRef::refresh) on it. That re-reads the one folder, so
/// a source over a network is not asked for every folder it has read, and a folder that failed
/// can be retried by name.
///
/// Given `expanded`, the app may read and write which folders are open, to keep them between
/// pickers or to open some itself; what it holds when the picker is mounted is what starts open.
/// A folder in it under the root is read whether or not the folders above it are open, which
/// adding it does not do. When the root changes the set is kept: folders outside the root stay in
/// it, unread until they are under the root, and are open again once they are.
///
/// `focus_ref` and `autofocus` are handed to the tree, which is what takes focus.
///
/// `style` is merged over the picker's own and must bound its height, as a tree's must.
#[component]
pub fn FilePicker(
    root: PathBuf,
    on_pick: Callback<PathBuf>,
    #[prop(default)] mode: PickMode,
    #[prop(default)] selected: Option<Signal<Option<PathBuf>>>,
    #[prop(default)] expanded: Option<Signal<HashSet<PathBuf>>>,
    #[prop(default)] picker_ref: Option<FilePickerRef>,
    #[prop(default)] keep_root: bool,
    #[prop(default = Arc::new(LocalFiles))] source: Arc<dyn FileSource>,
    #[prop(default)] focus_ref: NodeRef,
    #[prop(default)] autofocus: bool,
    #[prop(default)] style: Style,
) -> View {
    let at = state(untracked(|| root.get()));
    // Moves `at` to a root not followed yet, which leaves one Backspace moved alone.
    let followed = state(untracked(|| root.get()));
    let follow = move |root: PathBuf| {
        if untracked(|| followed.get()) != root {
            batch(|| {
                followed.set(root.clone());
                at.set(root);
            });
        }
    };
    effect(move || follow(root.get()));
    let listings = state(HashMap::<PathBuf, Listing>::new());
    let hidden = state(false);
    // The tree's open folders, and what they were when last brought in line with `expanded`,
    // which tells which of the two has changed since.
    let open = state(untracked(|| {
        expanded
            .get()
            .map_or_else(HashSet::new, |app| app.with(ids))
    }));
    let synced = state(untracked(|| open.get()));
    let chosen = state(None::<String>);
    let on_pick = state(on_pick);

    let tasks = state(Vec::<AbortHandle>::new());
    on_cleanup(move || {
        if let Some(tasks) = tasks.try_get() {
            tasks.iter().for_each(AbortHandle::abort);
        }
    });
    let generations = state(HashMap::<PathBuf, u64>::new());
    // Asks the source for `path`. Only the newest request for a path stores its answer.
    // Untracked as a whole, so an effect that refreshes subscribes neither to what this reads and
    // writes nor to what the source's `list` reads.
    let fetch = move |path: PathBuf| {
        untracked(|| {
            let generation =
                generations.with(|generations| generations.get(&path).copied().unwrap_or(0)) + 1;
            generations.update(|generations| {
                generations.insert(path.clone(), generation);
            });
            let arrived = move |path: PathBuf, listed: Result<Vec<FileEntry>, String>| {
                let listing = Listing {
                    contents: Some(listed.map(sorted)),
                    reading: false,
                };
                // One write, so no effect sees the request done without its entries. Checked
                // inside it, so that a newer request cannot start between the check and the store.
                listings.update(|listings| {
                    let newest =
                        generations.with(|generations| generations.get(&path) == Some(&generation));
                    if newest {
                        listings.insert(path, listing);
                    }
                });
            };
            let Some(source) = source.try_get() else {
                return;
            };
            let mut listing = Box::pin({
                let path = path.clone();
                async move { source.list(&path).await }
            });
            if let Poll::Ready(listed) = listing
                .as_mut()
                .poll(&mut Context::from_waker(Waker::noop()))
            {
                arrived(path, listed);
                return;
            }
            let runtime = Handle::try_current();
            // Before the task, which replaces the listing when it arrives.
            listings.update(|listings| {
                listings.entry(path.clone()).or_default().reading |= runtime.is_ok();
            });
            match runtime {
                Ok(runtime) => {
                    let task = runtime.spawn(async move { arrived(path, listing.await) });
                    tasks.update(|tasks| tasks.push(task.abort_handle()));
                }
                Err(_) => tracing::warn!(
                    ?path,
                    "file picker outside a Tokio runtime; folder left loading"
                ),
            }
        })
    };
    let load = move |path: &Path| {
        if untracked(|| listings.with(|listings| listings.contains_key(path))) {
            return;
        }
        fetch(path.to_path_buf());
    };
    let refresh = move |path: &Path| {
        if untracked(|| listings.with(|listings| listings.contains_key(path))) {
            fetch(path.to_path_buf());
        }
    };
    let reload = Reload(Arc::new(move |folder: &Path| refresh(folder)));
    effect({
        let reload = reload.clone();
        move || {
            if let Some(handle) = picker_ref.get() {
                handle.slot.set(Some(reload.clone()));
            }
        }
    });
    on_cleanup(move || {
        let Some(handle) = untracked(|| picker_ref.try_get()).flatten() else {
            return;
        };
        if handle.slot.try_get().flatten().as_ref() == Some(&reload) {
            handle.slot.set(None);
        }
    });
    effect(move || load(&at.get()));

    let entries = derived(move || {
        let mut entries = HashMap::new();
        listings.with(|listings| {
            for entry in listings.values().filter_map(Listing::entries).flatten() {
                entries.insert(id(&entry.path), (entry.path.clone(), entry.dir));
            }
        });
        entries
    });
    // The rows and the folders being read, as one value: a signal holds its new value before
    // the deriveds over it are marked stale, so an effect reading `listings` and then a derived
    // of it could pair a new listing with old rows.
    let listed = derived(move || {
        let (at, hidden, mode) = (at.get(), hidden.get(), mode.get());
        listings.with(|listings| {
            let reading: HashSet<PathBuf> = listings
                .iter()
                .filter(|(_, listing)| listing.reading || listing.contents.is_none())
                .map(|(folder, _)| folder.clone())
                .collect();
            (nodes(&at, listings, hidden, mode), reading)
        })
    });
    let nodes = derived(move || listed.with(|(nodes, _)| nodes.clone()));
    // The one place that writes the app's `expanded`: applies what the tree opened and closed
    // since the last time, and opens `reveal`, then gives the tree the result. An app write made
    // meanwhile survives, as only those changes are applied to its set.
    let sync = move |reveal: &[&Path]| {
        batch(|| {
            let now = open.get();
            let before = untracked(|| synced.get());
            let closed: HashSet<&String> = before.difference(&now).collect();
            let mut opened: HashMap<String, PathBuf> = untracked(|| {
                entries.with(|entries| {
                    now.difference(&before)
                        .map(|open| {
                            let path = entries
                                .get(open)
                                .map_or_else(|| PathBuf::from(open), |(path, _)| path.clone());
                            (open.clone(), path)
                        })
                        .collect()
                })
            });
            opened.extend(reveal.iter().map(|path| (id(path), path.to_path_buf())));
            let merged = match expanded.get() {
                None => now.iter().cloned().chain(opened.into_keys()).collect(),
                Some(app) => {
                    let have = app.with(ids);
                    opened.retain(|open, _| !have.contains(open));
                    if !opened.is_empty() || closed.iter().any(|open| have.contains(*open)) {
                        app.update(|set| {
                            set.retain(|path| !closed.contains(&id(path)));
                            set.extend(opened.into_values());
                        });
                    }
                    app.with(ids)
                }
            };
            synced.set(merged.clone());
            open.set(merged);
        });
    };
    effect(move || sync(&[]));

    // Reads the open folders under the root, however they were opened.
    effect(move || {
        let at = at.get();
        let open = open.get();
        untracked(|| {
            let given: HashMap<String, PathBuf> = expanded.get().map_or_else(HashMap::new, |app| {
                app.with(|set| set.iter().map(|path| (id(path), path.clone())).collect())
            });
            for folder in &open {
                // As listed, or as the app named it, since an id is lossy.
                let path = entries
                    .with(|entries| entries.get(folder).map(|(path, _)| path.clone()))
                    .or_else(|| given.get(folder).cloned())
                    .unwrap_or_else(|| PathBuf::from(folder));
                if path != at && path.starts_with(&at) {
                    load(&path);
                }
            }
        })
    });

    // An app write moves the selection in: the folders above the path open, and the path is
    // selected once its row exists.
    effect(move || {
        let Some(app) = selected.get() else {
            return;
        };
        let Some(wanted) = app.get() else {
            chosen.set(None);
            return;
        };
        let wanted_id = id(&wanted);
        if untracked(|| chosen.get()).as_deref() == Some(wanted_id.as_str()) {
            return;
        }
        // A root written together with the path may not have reached `at` yet.
        let at = untracked(|| {
            follow(root.get());
            at.get()
        });
        let above = below(&at, &wanted);
        untracked(|| sync(&above));
        // Here as well as by the effect above, so the folders are loading before the path is
        // selected, and so held until listed.
        above.into_iter().for_each(load);
        chosen.set(Some(wanted_id));
    });

    // The root's `loading…` and `(reason)` rows name no entry, so they are never selected. A
    // selection naming no row yet stays while there is no real row to move to, so the folder
    // Backspace selects survives its parent loading, and so does one inside a folder still loading.
    // One under a folder being read again stays too, since the new listing may have it.
    effect(move || {
        let current = chosen.get();
        let at = at.get();
        let first = listed.with(|(nodes, reading)| {
            let kept = current.as_ref().is_some_and(|current| {
                let path = Path::new(current);
                let pending = path.starts_with(&at)
                    && below(&at, path)
                        .into_iter()
                        .chain([at.as_path()])
                        .any(|folder| reading.contains(folder));
                pending || shows(nodes, current)
            });
            if kept {
                return None;
            }
            // A placeholder's id has a `\0` in it.
            nodes
                .iter()
                .find(|node| !node.id.contains('\0'))
                .map(|node| node.id.clone())
        });
        if first.is_some() {
            chosen.set(first);
        }
    });

    effect(move || {
        let Some(app) = selected.get() else {
            return;
        };
        let current = chosen.get();
        let path = current.and_then(|current| {
            let listed =
                entries.with(|entries| entries.get(&current).map(|(path, _)| path.clone()));
            listed.or_else(|| (!current.contains('\0')).then(|| PathBuf::from(current)))
        });
        app.set(path);
    });

    // Keys such as Home can land on a placeholder row, which is then let go of.
    effect(move || {
        if chosen.with(|current| current.as_ref().is_some_and(|id| id.contains('\0'))) {
            chosen.set(None);
        }
    });

    let entry = move |id: &str| entries.with(|entries| entries.get(id).cloned());
    let activate = move |id: String| {
        let Some((path, dir)) = entry(&id) else {
            return;
        };
        if dir && mode.get() == PickMode::File {
            open.update(|open| {
                if !open.remove(&id) {
                    open.insert(id);
                }
            });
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
        // One batch, so the selecting effect never sees `left` selected under the old root.
        batch(|| {
            open.update(|open| {
                open.insert(left.clone());
            });
            chosen.set(Some(left));
            at.set(parent.to_path_buf());
        });
    };
    let shown = move || {
        chosen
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
                    KeyCode::Backspace if !keep_root.get() => up(),
                    _ => return,
                }
                ev.prevent_default();
                ev.stop_propagation();
            },
            box {
                style: path_style(),
                text(shown()) { style: inherited() },
            },
            Tree {
                nodes: nodes.get(),
                expanded: open,
                selected: chosen,
                on_activate: move |id: String| activate(id),
                focus_ref: focus_ref,
                autofocus: autofocus.get(),
                style: tree_style(),
            },
        }
    }
}

/// What is known of a folder asked of the source.
#[derive(Debug, Clone, Default, PartialEq)]
struct Listing {
    /// The folder's entries, or why it could not be read; `None` if it never has been.
    contents: Option<Result<Vec<FileEntry>, String>>,
    /// Whether a request for it is out.
    reading: bool,
}

impl Listing {
    fn entries(&self) -> Option<&Vec<FileEntry>> {
        self.contents.as_ref()?.as_ref().ok()
    }
}

/// The contents of `path`.
fn read(path: &Path) -> Result<Vec<FileEntry>, String> {
    let entries = fs::read_dir(path)
        .map_err(|err| reason(&err))?
        .flatten()
        .map(|entry| {
            let path = entry.path();
            // Followed through a symlink, so a link to a folder opens like one.
            let dir = fs::metadata(&path).is_ok_and(|meta| meta.is_dir());
            FileEntry::new(entry.file_name().to_string_lossy().into_owned(), path, dir)
        })
        .collect();
    Ok(entries)
}

/// `entries` folders first, each by name.
fn sorted(mut entries: Vec<FileEntry>) -> Vec<FileEntry> {
    entries.sort_by(|a, b| {
        (!a.dir, a.name.to_lowercase(), &a.name).cmp(&(!b.dir, b.name.to_lowercase(), &b.name))
    });
    entries
}

fn reason(err: &io::Error) -> String {
    match err.kind() {
        ErrorKind::PermissionDenied => "permission denied".to_string(),
        ErrorKind::NotFound => "not found".to_string(),
        _ => err.to_string(),
    }
}

/// A path as a tree id. Lossy, so two paths differing only in bytes that are not UTF-8 would
/// share one; the entry it looks up is then one of them. Paths that compare equal, as with a
/// trailing separator, share one too.
fn id(path: &Path) -> String {
    let path: PathBuf = path.components().collect();
    path.to_string_lossy().into_owned()
}

fn ids(paths: &HashSet<PathBuf>) -> HashSet<String> {
    paths.iter().map(|path| id(path)).collect()
}

/// The folders strictly between `at` and `path`, nearest `path` first; none when `path` is not
/// under `at`.
fn below<'a>(at: &Path, path: &'a Path) -> Vec<&'a Path> {
    if !path.starts_with(at) {
        return Vec::new();
    }
    path.ancestors()
        .skip(1)
        .take_while(|folder| *folder != at)
        .collect()
}

/// Whether `id` is one of `nodes` or of their children, at any depth.
fn shows(nodes: &[TreeNode], id: &str) -> bool {
    nodes
        .iter()
        .any(|node| node.id == id || shows(&node.children, id))
}

/// The tree under `path` as far as it has been read.
fn nodes(
    path: &Path,
    listings: &HashMap<PathBuf, Listing>,
    hidden: bool,
    mode: PickMode,
) -> Vec<TreeNode> {
    let Some(listing) = listings.get(path) else {
        return Vec::new();
    };
    match &listing.contents {
        None => vec![TreeNode::new(
            format!("{}\0loading", id(path)),
            "loading…".to_string(),
        )],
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
                    return TreeNode::new(id(&entry.path), entry.name.clone())
                        .detail(entry.detail.clone());
                }
                let node = TreeNode::new(id(&entry.path), format!("{}/", entry.name))
                    .detail(entry.detail.clone());
                let contents = listings
                    .get(&entry.path)
                    .and_then(|listing| listing.contents.as_ref());
                if let Some(Err(reason)) = contents {
                    let failed = format!("({reason})");
                    let detail = if entry.detail.is_empty() {
                        failed
                    } else {
                        format!("{}  {failed}", entry.detail)
                    };
                    node.detail(detail)
                } else if contents.is_some() {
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
