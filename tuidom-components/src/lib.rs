//! `tuidom-components` — an opinionated, themed component library on `tuidom-ui`.
//!
//! Components draw their colors from the variables a [`Theme`] declares and their shape from
//! the theme in context, so installing or switching a theme restyles everything below it.
#![warn(missing_docs)]

mod accordion;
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

pub use accordion::{Accordion, AccordionProps};
pub use badge::{Badge, BadgeProps};
pub use breadcrumbs::{Breadcrumbs, BreadcrumbsProps};
pub use button::{Button, ButtonProps, ButtonVariant};
pub use calendar::{Calendar, CalendarProps};
pub use checkbox::{Checkbox, CheckboxProps};
pub use code_view::{CodeView, CodeViewProps};
pub use combobox::{Combobox, ComboboxProps};
pub use command_palette::{CommandPalette, CommandPaletteProps};
pub use confirm_dialog::{ConfirmDialog, ConfirmDialogProps};
pub use context_menu::{ContextMenu, ContextMenuProps};
#[cfg(feature = "chrono")]
pub use date::OutOfRange;
pub use date::{Date, ParseDateError, Weekday};
pub use date_picker::{DatePicker, DatePickerProps};
pub use divider::{Divider, DividerProps, Orientation};
pub use drawer::{Drawer, DrawerProps, Edge};
pub use fact_line::{Fact, FactLine, FactLineProps};
pub use file_picker::{
    FileEntry, FilePicker, FilePickerProps, FilePickerRef, FileSource, LocalFiles, PickMode,
    file_picker_ref,
};
pub use key_help::{KeyHelp, KeyHelpProps};
pub use keys::{KeyBinding, ListKeys, SuggestionKeys};
pub use label::{Label, LabelProps, LabelTone};
pub use list::{List, ListProps};
pub use log_view::{LogView, LogViewProps};
#[cfg(feature = "markdown")]
pub use markdown_view::{LineLink, MarkdownLine, MarkdownView, MarkdownViewProps, markdown_lines};
pub use menu::{Menu, MenuItem, MenuProps};
pub use menu_bar::{MenuBar, MenuBarMenu, MenuBarProps};
pub use modal::{Modal, ModalProps};
pub use number_input::{NumberInput, NumberInputProps};
pub use pagination::{Pagination, PaginationProps};
pub use panel::{Panel, PanelProps};
pub use popover::{Popover, PopoverDismiss, PopoverPlacement, PopoverProps};
pub use progress_bar::{ProgressBar, ProgressBarProps};
pub use radio_group::{RadioGroup, RadioGroupProps};
pub use scrollable::{ScrollAxis, Scrollable, ScrollableProps};
pub use segmented_control::{SegmentedControl, SegmentedControlProps};
pub use select::{Select, SelectProps};
pub use slider::{Slider, SliderProps};
pub use snake_spinner::{SnakeSpinner, SnakeSpinnerProps};
pub use spinner::{Spinner, SpinnerProps};
pub use split::{Split, SplitProps};
pub use status_bar::{KeyHint, KeyHintProps, StatusBar, StatusBarProps};
pub use suggestions::{Hints, Suggestions, SuggestionsProps};
pub use switch::{Switch, SwitchProps};
pub use table::{Column, Sort, Table, TableProps};
pub use tabs::{Tabs, TabsProps};
pub use text_area::{BarShown, TextArea, TextAreaProps, VimMode};
pub use text_input::{TextInput, TextInputProps};
pub use theme::{
    Density, FocusMark, Palette, RootBackground, RowHighlight, Shape, Surface, Theme, ThemeScope,
    ThemeScopeProps, accent_bar, install_theme, use_palette, use_shape,
};
pub use toast::{Placement, Toast, Toaster, ToasterHandle, ToasterProps, use_toaster};
pub use tone::Tone;
pub use tooltip::{Side, Tooltip, TooltipProps};
pub use tree::{Tree, TreeMark, TreeNode, TreeProps};
