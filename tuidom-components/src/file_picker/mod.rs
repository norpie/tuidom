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
    Callback, Signal, View, batch, component, derived, effect, on_cleanup, state, untracked, view,
};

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
/// else an app can list, such as another machine's folders over its own connection.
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

/// A handle for asking a mounted [`FilePicker`] to read a folder again, passed as its `handle`.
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
    /// selected is left alone, though a selection whose row is gone moves to the first row.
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
/// the root, hidden by `.`, or not listed) moves the selection to the first row.
///
/// A folder is read once, so one that changes on disk is not seen again unless the app gives
/// `handle` and calls [`refresh`](FilePickerRef::refresh) on it. That re-reads the one folder, so
/// a source over a network is not asked for every folder it has read, and a folder that failed
/// can be retried by name.
///
/// `style` is merged over the picker's own and must bound its height, as a tree's must.
#[component]
pub fn FilePicker(
    root: PathBuf,
    on_pick: Callback<PathBuf>,
    #[prop(default)] mode: PickMode,
    #[prop(default)] selected: Option<Signal<Option<PathBuf>>>,
    #[prop(default)] handle: Option<FilePickerRef>,
    #[prop(default)] keep_root: bool,
    #[prop(default = Arc::new(LocalFiles))] source: Arc<dyn FileSource>,
    #[prop(default)] style: Style,
) -> View {
    let at = state(untracked(|| root.get()));
    effect(move || at.set(root.get()));
    let listings = state(HashMap::<PathBuf, Listing>::new());
    let hidden = state(false);
    let expanded = state(HashSet::<String>::new());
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
    let fetch = move |path: PathBuf, show_loading: bool| {
        let generation = untracked(|| {
            generations.with(|generations| generations.get(&path).copied().unwrap_or(0))
        }) + 1;
        generations.update(|generations| {
            generations.insert(path.clone(), generation);
        });
        let arrived = move |path: PathBuf, listed: Result<Vec<FileEntry>, String>| {
            let newest =
                generations.with(|generations| generations.get(&path) == Some(&generation));
            if newest {
                listings.update(|listings| {
                    listings.insert(path, Listing::Read(listed.map(sorted)));
                });
            }
        };
        let Some(source) = untracked(|| source.try_get()) else {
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
        if show_loading {
            listings.update(|listings| {
                listings.insert(path.clone(), Listing::Loading);
            });
        }
        match Handle::try_current() {
            Ok(runtime) => {
                let task = runtime.spawn(async move { arrived(path, listing.await) });
                tasks.update(|tasks| tasks.push(task.abort_handle()));
            }
            Err(_) => tracing::warn!(
                ?path,
                "file picker outside a Tokio runtime; folder left loading"
            ),
        }
    };
    let load = move |path: &Path| {
        if untracked(|| listings.with(|listings| listings.contains_key(path))) {
            return;
        }
        fetch(path.to_path_buf(), true);
    };
    let refresh = move |path: &Path| {
        if untracked(|| listings.with(|listings| listings.contains_key(path))) {
            fetch(path.to_path_buf(), false);
        }
    };
    let reload = Reload(Arc::new(move |folder: &Path| refresh(folder)));
    effect({
        let reload = reload.clone();
        move || {
            if let Some(handle) = handle.get() {
                handle.slot.set(Some(reload.clone()));
            }
        }
    });
    on_cleanup(move || {
        let Some(handle) = untracked(|| handle.try_get()).flatten() else {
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
    let nodes = derived(move || {
        let (at, hidden, mode) = (at.get(), hidden.get(), mode.get());
        listings.with(|listings| nodes(&at, listings, hidden, mode))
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
        let at = untracked(|| at.get());
        for folder in below(&at, &wanted) {
            expanded.update(|open| {
                open.insert(id(folder));
            });
            load(folder);
        }
        chosen.set(Some(wanted_id));
    });

    // The root's `loading…` and `(reason)` rows name no entry, so they are never selected. A
    // selection naming no row yet stays while there is no real row to move to, so the folder
    // Backspace selects survives its parent loading, and so does one inside a folder still loading.
    effect(move || {
        let current = chosen.get();
        let at = at.get();
        let pending = current.as_ref().is_some_and(|current| {
            let folders = below(&at, Path::new(current));
            listings.with(|listings| {
                folders
                    .into_iter()
                    .any(|folder| matches!(listings.get(folder), Some(Listing::Loading)))
            })
        });
        let tops = nodes.with(|nodes| {
            let kept = pending || current.is_some_and(|current| shows(nodes, &current));
            if kept {
                Vec::new()
            } else {
                nodes.iter().map(|node| node.id.clone()).collect()
            }
        });
        let first = entries.with(|entries| tops.into_iter().find(|id| entries.contains_key(id)));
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
        // One batch, so the selecting effect never sees `left` selected under the old root.
        batch(|| {
            expanded.update(|open| {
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
                text(shown()),
            },
            Tree {
                nodes: nodes.get(),
                expanded: expanded,
                selected: chosen,
                on_activate: move |id: String| activate(id),
                on_expand: move |id: String| expand(id),
                style: tree_style(),
            },
        }
    }
}

/// A folder asked of the source: waiting for it, or its contents or why it could not be read.
#[derive(Debug, Clone, PartialEq)]
enum Listing {
    Loading,
    Read(Result<Vec<FileEntry>, String>),
}

impl Listing {
    fn entries(&self) -> Option<&Vec<FileEntry>> {
        match self {
            Listing::Read(Ok(entries)) => Some(entries),
            _ => None,
        }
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
/// share one; the entry it looks up is then one of them.
fn id(path: &Path) -> String {
    path.to_string_lossy().into_owned()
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
    match listings.get(path) {
        None => Vec::new(),
        Some(Listing::Loading) => vec![TreeNode::new(
            format!("{}\0loading", id(path)),
            "loading…".to_string(),
        )],
        Some(Listing::Read(Err(reason))) => vec![TreeNode::new(
            format!("{}\0error", id(path)),
            format!("({reason})"),
        )],
        Some(Listing::Read(Ok(entries))) => entries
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
                if let Some(Listing::Read(Err(reason))) = listings.get(&entry.path) {
                    let failed = format!("({reason})");
                    let detail = if entry.detail.is_empty() {
                        failed
                    } else {
                        format!("{}  {failed}", entry.detail)
                    };
                    node.detail(detail)
                } else if matches!(listings.get(&entry.path), Some(Listing::Read(_))) {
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
