//! Themed components for `tuidom-ui`: controls, containers, menus, feedback, and virtualized lists,
//! tables and trees.
//!
//! Install a [`Theme`] once at the root, and wrap the app in a [`Toaster`] if anything shows toasts:
//!
//! ```no_run
//! use tuidom_components::{Button, Panel, TextInput, Theme, install_theme};
//! use tuidom_ui::{App, View, component, state, use_document, view};
//!
//! #[component]
//! fn Rename() -> View {
//!     let name = state(String::new());
//!     view! {
//!         Panel {
//!             title: "Rename",
//!             TextInput { label: "Name", value: name, autofocus: true },
//!             Button {
//!                 label: "Quit",
//!                 on_press: move |_| {
//!                     if let Some(doc) = use_document() {
//!                         doc.quit();
//!                     }
//!                 },
//!             },
//!         }
//!     }
//! }
//!
//! #[tokio::main]
//! async fn main() -> std::io::Result<()> {
//!     App::new(|| {
//!         install_theme(Theme::default());
//!         view! { Rename {} }
//!     })
//!     .run()
//!     .await
//! }
//! ```
//!
//! Components draw their colors from the variables the theme declares and their shape from the theme
//! in context, so installing or switching a theme restyles everything below it. Each component is
//! listed here as a struct, whose docs have its props and keys.
//!
//! The [components guide](https://github.com/norpie/tuidom/blob/main/docs/components.md)
//! covers themes and the conventions the components share.
//!
//! # Features
//!
//! - `markdown` (default): `MarkdownView` and `markdown_lines`.
//! - `time`, `chrono`: conversions between [`Date`] and those crates' dates.
#![warn(missing_docs)]

// Compiles the programs in the README.
#[cfg(doctest)]
#[doc = include_str!("../README.md")]
struct Readme;

mod accordion;
mod autofocus;
mod badge;
mod breadcrumbs;
mod button;
mod calendar;
mod checkbox;
mod choice;
mod code_view;
mod combobox;
mod command_palette;
mod confirm_dialog;
mod context_menu;
mod date;
mod date_picker;
mod divider;
mod drawer;
mod fact_line;
mod field;
mod file_picker;
mod filtered_list;
pub mod fuzzy;
mod inherit;
mod key_help;
mod keys;
mod label;
mod list;
mod log_view;
#[cfg(feature = "markdown")]
mod markdown_view;
mod marking;
mod menu;
mod menu_bar;
mod modal;
mod number_input;
mod pagination;
mod panel;
mod popover;
mod popup_list;
mod progress_bar;
mod radio_group;
mod roving;
mod scrollable;
mod segmented_control;
mod select;
mod slider;
mod snake_spinner;
mod spinner;
mod split;
mod status_bar;
mod suggestions;
mod switch;
mod table;
mod tabs;
#[cfg(test)]
mod test_support;
mod text_area;
mod text_input;
mod theme;
mod toast;
mod tone;
mod tooltip;
mod tree;

pub use accordion::Accordion;
/// The attribute an `impl` of [`FileSource`] is written under, re-exported so that an app needs
/// no `async-trait` dependency of its own.
pub use async_trait::async_trait;
pub use badge::Badge;
pub use breadcrumbs::Breadcrumbs;
pub use button::{Button, ButtonVariant};
pub use calendar::Calendar;
pub use checkbox::Checkbox;
pub use code_view::CodeView;
pub use combobox::Combobox;
pub use command_palette::CommandPalette;
pub use confirm_dialog::ConfirmDialog;
pub use context_menu::ContextMenu;
#[cfg(feature = "chrono")]
pub use date::DateOutOfRange;
pub use date::{Date, ParseDateError, Weekday};
pub use date_picker::DatePicker;
pub use divider::{Divider, DividerOrientation};
pub use drawer::{Drawer, DrawerEdge};
pub use fact_line::{Fact, FactLine};
pub use file_picker::{
    FileEntry, FilePicker, FilePickerRef, FileSource, LocalFiles, PickMode, file_picker_ref,
};
pub use key_help::{KeyGroup, KeyHelp};
pub use keys::{KeyBinding, ListKeys, SuggestionKeys};
pub use label::{Label, LabelTone};
pub use list::List;
pub use log_view::LogView;
#[cfg(feature = "markdown")]
pub use markdown_view::{LineLink, MarkdownLine, MarkdownView, markdown_lines};
pub use menu::{Menu, MenuItem};
pub use menu_bar::{MenuBar, MenuBarMenu};
pub use modal::Modal;
pub use number_input::NumberInput;
pub use pagination::Pagination;
pub use panel::Panel;
pub use popover::{Popover, PopoverDismiss, PopoverPlacement};
pub use progress_bar::ProgressBar;
pub use radio_group::RadioGroup;
pub use scrollable::{ScrollAxis, Scrollable};
pub use segmented_control::SegmentedControl;
pub use select::Select;
pub use slider::Slider;
pub use snake_spinner::SnakeSpinner;
pub use spinner::Spinner;
pub use split::Split;
pub use status_bar::{KeyHint, StatusBar};
pub use suggestions::{SuggestionHints, Suggestions};
pub use switch::Switch;
pub use table::{Column, Sort, Table};
pub use tabs::Tabs;
pub use text_area::{BarShown, TextArea, VimMode};
pub use text_input::TextInput;
pub use theme::{
    Density, FocusMark, Palette, RootBackground, RowHighlight, Shape, Surface, Theme, ThemeScope,
    accent_bar, install_theme, use_palette, use_shape,
};
pub use toast::{Toast, ToastId, ToastPlacement, Toaster, ToasterHandle, use_toaster};
pub use tone::Tone;
pub use tooltip::{Tooltip, TooltipSide};
pub use tree::{Tree, TreeMark, TreeNode};
