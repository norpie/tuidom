# How dataverse styles its TUI

Read-only investigation of `/home/norpie/repos/dataverse/main` (HEAD d746a53, "bump dataverse-tui to v0.4.0"). Paths below are relative to that checkout. Nothing was built or run, so the hex values in section 2 are my own OKLCH-to-sRGB conversions of the source values, not taken from the project.

## 1. The project and its stack

- A Cargo workspace for Microsoft Dataverse / Dynamics 365 tooling (`Cargo.toml:1-12`, `README.md`): `dataverse-lib` (API client), `dataverse-cli`, `dataverse-tui` (the distributable binary), plus `rafter`, `rafter-derive` and `tuidom`.
- Its own stack, no ratatui. `tuidom/` is an earlier, separate in-repo DOM-style terminal library (elements, flex layout, OKLCH colors, focus, transitions, diff rendering). `rafter/` is a web-inspired framework on top of it: a `page!` macro with HTML-like views and inline `style (...)` attributes, async handlers, apps, modals, "systems" (global keybinds plus edge overlays), toasts, context menus.
- So `tuidom` there is not the tuidom repo this brief lives in. The styling was done in the layer above it (rafter's theme and widgets, plus `dataverse-tui` pages).
- Workflow notes for agents are in `CLAUDE.md`, `claude.general.md`, `claude.dataverse-tui.md`; they say nothing about visuals.

## 2. Palette

Single dark theme, `default_theme()` at `rafter/src/theme/default.rs:149-250`, installed with `terminal.set_theme(...)` at `rafter/src/runtime/mod.rs:178`. There is no light theme and no theme switching: a search for light/dark finds nothing, and `DefaultTheme` in `tuidom/src/types/theme.rs:20-70` is only a minimal fallback. Colors are written as OKLCH `(L, C, h)` and resolved by name (`Color::var("surface")`, groups as `"button.normal"`, `"text.muted"`).

Core colors (`default.rs:153-161`), approximate hex in the third column:

| Name | OKLCH | Hex | Role |
| --- | --- | --- | --- |
| background | 0.1684, 0, 0 | #0f0f0f | App background, neutral gray |
| surface | 0.1957, 0.014, 291.6 | #15141b | Panels, lists, tables, modal bodies; faint violet tint |
| elevated | 0.25, 0.02, 291.6 | #22202b | Toasts, context menus ("lighter than surface for popups/menus") |
| border | 0.3, 0.02, 280 | #2c2d38 | Defined but not used by any widget (borders are off) |
| primary | 0.9, 0, 0 | #dedede | Primary text |
| secondary | 0.75, 0.02, 280 | #abadbb | Secondary text; used in a few trees |
| muted | 0.5, 0.02, 280 | #61626f | Descriptions, hints, labels |
| interact | 0.674, 0.1945, 295.27 | #a277ff | The purple accent: titles, focus and selection fill |
| accent | 0.8044, 0.1774, 323.99 | #f694ff | Pink; rare (query builder tree, `apps/query_builder/tree.rs:141-153`) |
| success | 0.7, 0.15, 145 | #5bb661 | Green |
| info | 0.7, 0.15, 220 | #00b2de | Blue |
| warning | 0.75, 0.15, 85 | #d9a514 | Yellow-orange |
| error | 0.65, 0.2, 25 | #f14d4c | Red |

Text group (`default.rs:187-193`): `text.primary` = primary, `text.secondary` = secondary, `text.muted` = muted (same values), `text.disabled` (0.35, 0.01, 280, #393a40), `text.inverted` (0.15, 0, 0, #0b0b0b; dark text on filled highlights).

Component groups are derived from the core colors with additive lightness steps in OKLCH (`ColorOp::Lighten(x)` adds x to L, `tuidom/src/types/theme.rs:120-135`), so they follow the surface:
- button: normal = surface +0.05 (#211f27), hover = +0.15 (#393840), active = +0.25 (#54535b), disabled = -0.05 (#0a0910) (`default.rs:169-174`).
- input group (`background` = surface -0.02, `border`, `border_focus`, `placeholder` = muted, `cursor_fg` = inverted, `cursor_bg` = primary, `selection_fg` = inverted, `selection_bg` = interact; `default.rs:176-185`). Only the cursor entries are read by the engine (`tuidom/src/render/mod.rs:742-743`); the text input widget itself uses the button colors (section 3). `date_picker` and `number_input` use `input.background`.
- list/tree/table: focused row = `interact`; selected row = `interact` darkened 0.3 (#4e0d99); table header bg = surface +0.1, header focused = interact (`default.rs:212-247`).
- checkbox/radio/card/collapsible/select/autocomplete: focused = surface +0.1, disabled = surface -0.1; dropdown_bg = surface.
- scrollbar group (`track` L 0.15, `thumb` L 0.4) is not used. The scrollbar widget hardcodes RGB (60,60,60) track and (150,150,150) thumb with `░` / `█` (`rafter/src/widgets/scroll.rs:254-266`).
- Context menu focused row is a hardcoded `oklch(0.30, 0.02, 291.6)` (#2e2c37), `rafter/src/runtime/mod.rs:1442`.

Quirk: dataverse-tui pages use `bg: surface2` for a second layer inside modals (see 3). `surface2` is not defined anywhere (searched `rafter`, `rafter-derive`, `tuidom`, `dataverse-tui`). An unknown variable resolves to RGB (0,0,0) (`tuidom/src/types/theme.rs`, the `Color::Var` arm of `resolve`), so in practice the "second layer" is pure black, darker than the modal body, not lighter. `DESIGN_LANGUAGE.md:11` describes it as a layering color.

## 3. Surfaces

Borders are off everywhere: `DESIGN_LANGUAGE.md:22` ("Borders: None"). A search for `Border::` in rafter and dataverse-tui finds no uses. Structure comes from flat fills only.

- Level order: `background` (page and launcher/list modals) < `surface` (lists, tables, trees, panels, confirm modal body, taskbar) < `elevated` (toasts, context menus). Buttons and inputs sit at surface + 0.05.
- Page pattern: `column (padding: (1, 2), gap: 1, width: fill, height: fill) style (bg: background)`; the list or table sits in a `box_ (...) style (bg: surface)` inside it. Example: `dataverse-tui/src/apps/migration/list/mod.rs:474-510`.
- Modal body: `bg: surface` for the confirm modal (`dataverse-tui/src/modals/confirm.rs:71`) but `bg: background` for the searchable list / launcher modal (`modals/searchable_list.rs:305`), with the list in a `surface` box (`:312`). So modals are inconsistent about their base level; the design doc says surface (`DESIGN_LANGUAGE.md:11`). Inside modals, sub-panels use `surface2` (undefined, see 2), e.g. `apps/migration/modals/passes.rs:114`, `modals/filter_builder.rs:439`.
- Modal sizing (`rafter/src/runtime/mod.rs:1292-1345`): `Auto`, `Sm` 30%, `Md` 50%, `Lg` 80% of the screen, `Fixed`, `Proportional`; width is multiplied by an `aspect_ratio` (the launcher uses `size = Md, aspect_ratio = 0.6`, `searchable_list.rs:218`). Centered by default, or `At {x, y}`. Each modal is a full-screen absolute wrapper with `interaction_scope(true)` (traps focus and clicks) and a dim backdrop.
- Inputs: a text input is a `text_input` with `padding (0, 1)`, full width by default, background = `button.normal`, focused = `button.hover`, disabled = `button.disabled` (`rafter/src/widgets/input.rs:158-187`). No border and no underline. An optional label is a muted text row directly above (`:221-225`). Cursor is `input.cursor_bg` (primary) with `cursor_fg` (inverted) text.
- Buttons: `padding (0, 1)`, same three backgrounds as inputs; text is the label, optionally followed by a muted hint (`rafter/src/widgets/button.rs:114-162`). A `ghost` button has no padding or background and no hover change.
- Lists/trees/tables: rows are full-width, fixed height, no fill by default; fill appears only for focus or selection (section 5). Tree icons `▶` / `▼` (`tree.rs:511-512`); collapsible the same (`collapsible.rs:145`); select arrow `▲` / `▼` (`select.rs:359`); radio `●` / `○` (`radio.rs:205`). Dropdowns (select, autocomplete) use `dropdown_bg` = surface with padding `(0, 1)`.
- Context menu: `elevated` flat column, width from content, items are plain text in primary (muted if disabled), `→` marks a submenu, separators are 1-row elevated boxes (`rafter/src/runtime/mod.rs:1395-1490`).
- Toast: `box_` with `elevated` background and padding `(1, 1)`, text color by kind: info = primary, success, warning, error = their status color (`rafter/src/toast.rs:93-99`, `:32-72`). No bar or border marks the kind.
- Spacing: padding `(1, 2)` (vertical 1, horizontal 2, to look even given cell aspect), `gap: 1` between header, content and footer only, "NOT between every element" (`DESIGN_LANGUAGE.md:14-22`). Density is "Compact".
- There is no left accent bar anywhere. A search for `▎ ▌ ▏ ┃ ▍` in rafter, tuidom and dataverse-tui finds none in widget code. Selection and focus are whole-row fills, not a bar.

## 4. Text hierarchy

- Title: bold, `interact` (`text (content: ...) style (bold, fg: interact)`), `DESIGN_LANGUAGE.md:26`. Used at the top of pages and modals and for section headings in the taskbar (`systems/taskbar.rs:517-528`).
- Body: default color, which is `primary` (#dedede).
- Secondary: `muted` (descriptions, labels, hints, categories, empty-state text, paths and URLs). `secondary` is lighter than muted but is used sparingly (a couple of tree views).
- Fuzzy-match highlight in the launcher: matched characters are `primary`, unmatched stay default (`modals/searchable_list.rs:73-110`); category text on the right is `muted`, row is `justify: space-between`.
- Key hints: key text in `primary`, action in `muted`, `row (gap: 1)`, several hints spread with `justify: between`, keys lowercase and spelled as pressed (`esc`, `ctrl+p`), `DESIGN_LANGUAGE.md:64-81`. The buttons in footers use the `hint:` parameter, which renders "Label key" with the key in muted (the key is dim there, opposite of the row-of-texts pattern). Both exist: `button (label: "Close", hint: "esc")` in page footers (`migration/list/mod.rs:494-506`), plain key/action texts in modals (`searchable_list.rs:317-326`).
- Emphasis point: `●` in `interact` + "Tip" in interact + text, with keys in primary (`DESIGN_LANGUAGE.md:152-166`).
- Status indicator: a colored `●` plus a label (`DESIGN_LANGUAGE.md:141-150`); the taskbar uses muted, warning, success or error dots (`systems/taskbar.rs:165-189`, `:537-562`).
- Text attributes available on the engine side: bold, italic, underline, dim, strikethrough (`tuidom/src/types/enums.rs`, `TextStyle`). `dim` is a text attribute and is not used for the muted look; muted is a color.

## 5. States

- Focus and hover are the same state: the engine focuses a focusable element when the mouse hovers it (`tuidom/src/focus.rs:329-330`). There is no separate hover style. Focus style is set per widget with `style_focused`.
- Focused fills: buttons and inputs go from surface +0.05 to +0.15 (a lighter gray-violet step); list, tree and table rows get a solid `interact` purple fill with `text.inverted` dark text (`rafter/src/widgets/list.rs:711-715`, `tree.rs:875-880`, `table.rs:1113-1118`); checkbox/radio/card/collapsible get surface +0.1.
- Selected (not focused) rows: `interact` darkened 0.3 (#4e0d99) with inverted text. Selected rows keep their style when focus moves elsewhere; both are shown by fill, not marker.
- Disabled: buttons/inputs use `button.disabled` (surface -0.05, darker than the base); disabled elements are not focusable or clickable. Context menu disabled items use `muted` text.
- Active/pressed: `button.active` (+0.25) is defined; the button widget code reads only normal, hover and disabled.
- Text selection in inputs: `interact` background with inverted text.
- Dim behind a modal: `Backdrop::Dim(0.5)` on the full-screen wrapper (`rafter/src/runtime/mod.rs:1323` and `:1338`). The renderer applies it when it reaches that element, to everything already drawn in the buffer: for every cell, fg and bg get OKLCH lightness multiplied by `1 - amount` (`tuidom/src/render/mod.rs:388`, `:1168-1180`; `types/color.rs:50-55`). So it is a lightness scale, not an alpha blend or a mix toward black. Chroma and hue stay, and the page background #0f0f0f goes to about #020202. Stacked modals each dim everything beneath them, including earlier modals. `Backdrop::Desaturate(amount)` also exists but is not used by rafter. Toasts and context menus are added after the modals and are not dimmed. The wrapper also traps focus and clicks (a click on the context-menu backdrop dismisses it, `rafter/src/runtime/dispatch.rs:557-558`).
- Transitions: elements can carry `Transitions` (animated x/y/colors); rafter uses them for the toast slide only (400 ms ease-out, `runtime/mod.rs:81`, `:1524-1528`).

## 6. Layout patterns

- Footer: no global status bar. Each page has its own footer row at the bottom, `row (width: fill, justify: between)`: close/back button on the left, action buttons on the right with `hint:` keys. Modals use a bottom row of key/action pairs or Cancel/Ok buttons (`confirm.rs:77-80`: Cancel `n` left, Ok `y` right).
- Sidebar: the "taskbar" system is a collapsible right-hand overlay (`systems/taskbar.rs`): collapsed to a 1-column strip with `◀`, expanded 42 columns with `▶` (`:12-14`), `bg: surface`, padding `(1, 2, 1, 1)`. Sections "Instances" and "Status" in bold interact, a blank row after each title, a fill spacer pushing Status to the bottom; entries have colored `●` status dots; instance groups open a 30-column overlay to the left. Toggle `alt+t`; focused entries use `list.item_focused` (purple).
- Tabs: none (no tab widget in rafter or dataverse-tui).
- Command palette: the launcher (`ctrl+p`, `systems/launcher/mod.rs:22`) opens `SearchableListModal` ("Launcher"): bold interact title, an input, a `surface` box holding the list with fuzzy-match highlighting and a muted right-aligned category, then the `esc close` / `enter select` hint row. No section headings and no right-aligned shortcut column; the right-aligned element is the category.
- Toasts: absolute, top-right, 40 wide, 1-column right margin, 1-row top offset, 1-row gap, at most 5, oldest on top, slide in from the right, default 4 s (`runtime/mod.rs:81-86`, `toast.rs:6`).
- Context menus: `elevated` panel at the pointer, submenus to the right.
- Empty states: centered text in muted, e.g. "No migrations" / "Press n to create one" (`migration/list/mod.rs:481-484`); loading uses the `Spinner` widget (a hue-cycling snake in a track, `dataverse-tui/src/widgets/spinner.rs`, `braille_spinner.rs`).
- Welcome screen: `apps/welcome/mod.rs:17-24`: padding 2, bold interact "Dataverse TUI", muted "Press Ctrl+P to open launcher" and "Press Ctrl+Q to quit", plus a spinner, on `background`.

## 7. Design notes and departures from opencode

- Written notes: `dataverse-tui/DESIGN_LANGUAGE.md` (166 lines), the only style doc. It covers colors (names `interact`, `primary`, `muted`, `surface`, `background`; `surface2` for layering in modals), density (compact), spacing (padding `(1, 2)`, gap 1 between header/content/footer, no borders), typography, icons (`■ □ ▣ ▲ ▼ ▶ ◀ ● ○`), buttons, form fields (label always above the field, never inline), key hints (key primary, description muted, lowercase), modals, `ConfirmModal`, spinner, empty states (spinner if loading, else centered message), feedback (toasts for info and minor errors, modals for critical errors and confirmations), status dot, emphasis point.
- Same ideas as opencode: near-black base with slightly lighter flat panels and no box borders; muted vs bright text; one purple accent for titles and highlights; `key action` hints with the key bright and the action dim (in modal rows); a flat lighter popup (`elevated`) for menus and toasts; the background dimmed behind modals.
- Different from opencode:
  - No left accent bar. Selected and focused rows are filled entirely with purple and dark text.
  - Interactive controls (buttons, inputs) are lighter filled blocks with `padding (0, 1)`, not text-only keys.
  - Focus and hover are one thing (focus follows the mouse).
  - Dim is a lightness scale of everything beneath the modal, applied to the buffer; there is no separate scrim color.
  - Hint pairs have two forms: key bright in text rows, key muted inside buttons.
  - Palette is a violet-tinted surface over a neutral gray background (chroma 0 vs hue 291.6), not one neutral ramp.
  - Single dark theme only.
  - The command palette has no section headings or shortcut column.
  - Accent is split in two: `interact` (purple) for UI, `accent` (pink) barely used.

## 8. What tuidom might need that dataverse has (as what dataverse does)

- A theme of named colors with groups (`button.normal`, `text.muted`) that components look up by name, so a theme change recolors everything.
- Color derivation in OKLCH at lookup time: lighten/darken as additive lightness steps on a named color, plus `alpha`, `mix`, `saturate`, `hue_shift` (`tuidom/src/types/color.rs:114-150`). Derived hover and disabled fills depend on it.
- A full-screen backdrop that darkens everything already painted: per cell, fg and bg lightness multiplied by `1 - amount`, applied at the moment the overlay is drawn so it also dims earlier modals (`render/mod.rs:388`, `:1168-1190`). Also a `Desaturate` variant.
- A focus trap per overlay ("interaction scope") so clicks and Tab stay in the modal, with a click-on-backdrop dismissal hook for menus.
- Focus-follows-mouse: hover moves focus, and a `style_focused` fill gives the highlight.
- Per-state styles on one node: base, focused, disabled, each merged on top of the base.
- Whole-row fill highlighting for list/tree/table rows with an inverted foreground color (`text.inverted`), and a separate selected fill.
- Absolute-positioned overlay containers for toasts (right and top offsets) with position transitions (slide) and a render order where toasts and menus come after modals.
- Edge overlays ("systems") that carve a fixed strip from the screen (top/bottom/left/right) before the app content is laid out (`runtime/mod.rs:1170-1245`).
- Flex layout with `justify: space-between`, `fill` sizes, percent sizes with an aspect ratio, and `padding (v, h)`.
- Virtualized list/tree/table rows with fixed row height.
- Text spans inside one row for the fuzzy-match highlight (a row of text elements, each with its own style).
- Not in dataverse, so nothing to read there: partial-cell or half-block bars, left accent bars, section headings in palettes, tabs, light themes.
