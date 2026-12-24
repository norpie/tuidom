//! Terminal I/O — crossterm initialization, flush, and cleanup.

use std::io::{self, Stdout, Write};
use std::sync::atomic::{AtomicBool, AtomicU8, Ordering};

use crossterm::cursor::{Hide, MoveTo, SetCursorStyle, Show};
use crossterm::event::{
    DisableFocusChange, DisableMouseCapture, EnableFocusChange, EnableMouseCapture,
};
use crossterm::queue;
use crossterm::style::{
    Attribute, Print, ResetColor, SetAttribute, SetBackgroundColor, SetForegroundColor,
};
use crossterm::terminal::{
    BeginSynchronizedUpdate, EndSynchronizedUpdate, EnterAlternateScreen, LeaveAlternateScreen,
    disable_raw_mode, enable_raw_mode,
};

use crate::image::base64;
use crate::panic::install_hook;
use crate::render::RenderCursor;
use crate::render::diff::CellChange;
use crate::render::grid::{Cell, CellAttrs, Grid};
use crate::render::placed::ImageDraws;
use crate::style::CursorShape;
use crate::style::color::Rgb;

/// Terminal modes currently active on the real terminal.
///
/// Global because the panic hook has no handle to [`Terminal`] — it runs wherever
/// the panic did. Setup guards, the live terminal, and the hook all restore from
/// this one source of truth, and [`take_active`] hands the bits to exactly one
/// caller, so a panic followed by an unwinding `Drop` cannot restore twice.
static ACTIVE: AtomicU8 = AtomicU8::new(0);

/// Whether a [`Terminal`] already owns the process's terminal.
///
/// [`ACTIVE`] describes the terminal, not any one owner, so a second `Terminal`
/// would share it: whichever dropped first would restore modes the other was
/// still using, and the survivor would render into a cooked normal screen. That
/// configuration cannot work anyway — two renderers diff against separate grids
/// and would fight over every cell — so it is refused rather than counted.
static INSTANCE_HELD: AtomicBool = AtomicBool::new(false);

const RAW_MODE: u8 = 1 << 0;
const ALTERNATE_SCREEN: u8 = 1 << 1;
const MOUSE_CAPTURE: u8 = 1 << 2;
const CURSOR_HIDDEN: u8 = 1 << 3;
const FOCUS_CHANGE: u8 = 1 << 4;

fn mark_active(flag: u8) {
    ACTIVE.fetch_or(flag, Ordering::SeqCst);
}

/// Claim the active modes, leaving none behind for a second restorer.
fn take_active() -> u8 {
    ACTIVE.swap(0, Ordering::SeqCst)
}

/// Wraps stdout with crossterm setup and teardown.
pub(crate) struct Terminal {
    stdout: Stdout,
}

impl Terminal {
    /// Initialize the terminal: raw mode, alternate screen, hide cursor.
    ///
    /// Fails if another [`Terminal`] is already live — one process drives one
    /// terminal, so a second concurrent `Document::run()` is refused here rather
    /// than left to corrupt the screen.
    pub fn new() -> io::Result<Self> {
        if INSTANCE_HELD
            .compare_exchange(false, true, Ordering::SeqCst, Ordering::SeqCst)
            .is_err()
        {
            return Err(io::Error::other(
                "a terminal is already active; only one Document may run() per process",
            ));
        }

        // Installed before the first mode is turned on, so a panic partway through
        // setup is covered by the same restore path as a panic during the run.
        install_hook();

        let mut setup = TerminalSetup::new(io::stdout());
        // Every `?` here drops `setup`, restoring whatever was turned on; the
        // instance claim has to be released on those paths too.
        let started = (|| {
            setup.enable_raw_mode()?;
            setup.enter_alternate_screen()?;
            setup.enable_mouse_capture()?;
            setup.enable_focus_change()?;
            setup.hide_cursor()?;
            setup.finish()
        })();

        match started {
            Ok(stdout) => Ok(Self { stdout }),
            Err(err) => {
                INSTANCE_HELD.store(false, Ordering::SeqCst);
                Err(err)
            }
        }
    }

    /// Flush only the changed cells to the terminal.
    pub fn flush_changes(
        &mut self,
        changes: &[CellChange],
        graphics: &[u8],
        images: &ImageDraws,
        cursor: Option<RenderCursor>,
        outbound: &Outbound,
    ) -> io::Result<()> {
        flush_changes_into(
            &mut self.stdout,
            changes,
            graphics,
            images,
            cursor,
            outbound,
        )
    }

    /// Flush the entire grid — used on resize.
    pub fn flush_full(
        &mut self,
        grid: &Grid,
        graphics: &[u8],
        images: &ImageDraws,
        cursor: Option<RenderCursor>,
        outbound: &Outbound,
    ) -> io::Result<()> {
        flush_full_into(&mut self.stdout, grid, graphics, images, cursor, outbound)
    }

    /// Write bytes that are not a frame, such as image deletes on the way out.
    pub fn write_raw(&mut self, bytes: &[u8]) -> io::Result<()> {
        self.stdout.write_all(bytes)?;
        self.stdout.flush()
    }
}

/// What a flush sends the terminal besides the frame: a bell and a clipboard write, claimed
/// from the document by the frame that flushes them.
#[derive(Debug, Default)]
pub(crate) struct Outbound {
    /// Ring the bell.
    pub bell: bool,
    /// Put this text on the system clipboard.
    pub clipboard: Option<String>,
}

/// Queue a frame's outbound requests ahead of its own output.
///
/// First in the flush so they are not held hostage by however long the frame's cell writes
/// take, and so they still go out when the frame writes nothing. Outside the synchronized
/// update too, which is for drawing.
fn queue_outbound<W: Write>(out: &mut W, outbound: &Outbound) -> io::Result<()> {
    if outbound.bell {
        queue!(out, Print("\x07"))?;
    }
    if let Some(text) = &outbound.clipboard {
        queue!(out, Print(osc52(text)))?;
    }
    Ok(())
}

/// The OSC 52 sequence that sets the system clipboard (`c`) to `text`.
///
/// Terminated by BEL rather than ST, which more terminals accept. tmux passes it on as it is
/// with `set-clipboard on`, so there is no DCS passthrough wrapping.
fn osc52(text: &str) -> String {
    format!("\x1b]52;c;{}\x07", base64(text.as_bytes()))
}

/// Encode a set of cell changes as terminal output into `out`.
///
/// Split from [`Terminal`] so the flush path can be driven against any writer —
/// a headless byte sink runs exactly the code a real terminal gets, which is
/// what makes the flush side measurable and assertable without a tty.
///
/// Both flushes wrap the frame in a synchronized update, so a terminal that supports it shows
/// the frame only once all of it has arrived, and others ignore it, unless
/// `images.unsynchronized` is set. `graphics`, the image commands the frame needs, goes first,
/// so an image is uploaded before the cells that show it. `images`, drawn over their cells with
/// sixel or iTerm2, go after the cells, each followed by the cells inside it it covered.
pub(crate) fn flush_changes_into<W: Write>(
    out: &mut W,
    changes: &[CellChange],
    graphics: &[u8],
    images: &ImageDraws,
    cursor: Option<RenderCursor>,
    outbound: &Outbound,
) -> io::Result<()> {
    queue_outbound(out, outbound)?;
    if !images.unsynchronized {
        queue!(out, BeginSynchronizedUpdate)?;
    }
    out.write_all(graphics)?;
    // Attributes are sticky, so each flush starts from a known state and then emits only
    // transitions. `Attribute::Reset` also resets colors, which is harmless here because
    // every cell write re-specifies its own fg and bg.
    queue!(out, Hide, SetAttribute(Attribute::Reset))?;
    let mut pen = Pen::default();
    for change in changes {
        queue_cell(out, change.x, change.y, &change.cell, &mut pen)?;
    }
    queue_images(out, images, &mut pen)?;
    queue_cursor(out, cursor)?;
    if !images.unsynchronized {
        queue!(out, EndSynchronizedUpdate)?;
    }
    out.flush()
}

/// Encode an entire grid as terminal output into `out`.
///
/// Batches all commands with `queue!` then flushes once. Every cell is written, so the screen
/// is never cleared first: a clear would show the terminal's own background until the cells
/// arrive.
pub(crate) fn flush_full_into<W: Write>(
    out: &mut W,
    grid: &Grid,
    graphics: &[u8],
    images: &ImageDraws,
    cursor: Option<RenderCursor>,
    outbound: &Outbound,
) -> io::Result<()> {
    queue_outbound(out, outbound)?;
    if !images.unsynchronized {
        queue!(out, BeginSynchronizedUpdate)?;
    }
    out.write_all(graphics)?;
    queue!(out, Hide, SetAttribute(Attribute::Reset))?;
    let mut current_attrs = CellAttrs::default();

    for (y, row) in grid.cells.iter().enumerate() {
        let y = y as u16;
        let mut x = 0u16;
        while x < grid.width {
            let cell = &row[x as usize];
            if cell.is_wide_continuation() {
                x += 1;
                continue;
            }

            queue!(
                out,
                MoveTo(x, y),
                SetForegroundColor(to_crossterm_color(cell.fg)),
                SetBackgroundColor(to_crossterm_color(cell.bg)),
            )?;

            let fg = cell.fg;
            let bg = cell.bg;
            let attrs = cell.attrs;
            queue_attr_transitions(out, &mut current_attrs, attrs)?;

            let mut run_text = String::new();
            while x < grid.width {
                let cell = &row[x as usize];
                if cell.is_wide_continuation() {
                    x += 1;
                    continue;
                }
                // A run is one span of identical colors *and* attributes — attributes stay
                // on until turned off, so a change has to break the run.
                if cell.fg != fg || cell.bg != bg || cell.attrs != attrs {
                    break;
                }

                run_text.push_str(cell.terminal_text());
                x = x.saturating_add(cell.content_width() as u16);
            }

            queue!(out, Print(run_text))?;
        }
    }
    let mut pen = Pen {
        attrs: current_attrs,
        ..Pen::default()
    };
    queue_images(out, images, &mut pen)?;
    queue_cursor(out, cursor)?;
    if !images.unsynchronized {
        queue!(out, EndSynchronizedUpdate)?;
    }
    out.flush()
}

impl Drop for Terminal {
    fn drop(&mut self) {
        restore_terminal(&mut self.stdout);
        INSTANCE_HELD.store(false, Ordering::SeqCst);
    }
}

struct TerminalSetup {
    stdout: Option<Stdout>,
}

impl TerminalSetup {
    fn new(stdout: Stdout) -> Self {
        Self {
            stdout: Some(stdout),
        }
    }

    fn enable_raw_mode(&mut self) -> io::Result<()> {
        enable_raw_mode()?;
        mark_active(RAW_MODE);
        Ok(())
    }

    fn enter_alternate_screen(&mut self) -> io::Result<()> {
        queue!(self.stdout()?, EnterAlternateScreen)?;
        mark_active(ALTERNATE_SCREEN);
        self.stdout()?.flush()
    }

    fn enable_mouse_capture(&mut self) -> io::Result<()> {
        queue!(self.stdout()?, EnableMouseCapture)?;
        mark_active(MOUSE_CAPTURE);
        self.stdout()?.flush()
    }

    /// Ask the terminal to report window focus changes.
    ///
    /// Terminals that do not support it ignore the sequence and simply never send
    /// the events, so this needs no capability check.
    fn enable_focus_change(&mut self) -> io::Result<()> {
        queue!(self.stdout()?, EnableFocusChange)?;
        mark_active(FOCUS_CHANGE);
        self.stdout()?.flush()
    }

    fn hide_cursor(&mut self) -> io::Result<()> {
        queue!(self.stdout()?, Hide)?;
        mark_active(CURSOR_HIDDEN);
        self.stdout()?.flush()
    }

    fn stdout(&mut self) -> io::Result<&mut Stdout> {
        self.stdout
            .as_mut()
            .ok_or_else(|| io::Error::other("terminal setup missing stdout"))
    }

    /// Hand the initialized terminal over, disarming this guard.
    ///
    /// The active bitset deliberately stays set: those modes are still on, and
    /// undoing them passes to [`Terminal`]'s own `Drop`. Taking the stdout handle
    /// is what disarms the guard — with none left, its `Drop` restores nothing.
    fn finish(mut self) -> io::Result<Stdout> {
        self.stdout
            .take()
            .ok_or_else(|| io::Error::other("terminal setup missing stdout"))
    }
}

impl Drop for TerminalSetup {
    fn drop(&mut self) {
        if let Some(stdout) = self.stdout.as_mut() {
            restore_terminal(stdout);
        }
    }
}

/// Restore the terminal modes that are still active, exactly once.
fn restore_terminal(stdout: &mut Stdout) {
    let state = take_active();
    // Nothing was ever turned on — or another restorer already claimed it. Writing
    // resets to a terminal this process never touched would be scribbling on it.
    if state == 0 {
        return;
    }

    let _ = queue_restore(stdout, state);
    let _ = stdout.flush();
    if state & RAW_MODE != 0 {
        let _ = disable_raw_mode();
    }
}

/// Restore the terminal from the panic hook.
///
/// Takes a fresh stdout handle because the hook runs wherever the panic did, with
/// no access to the live [`Terminal`]. With no terminal set up the bitset is empty
/// and this writes nothing, which is what makes the hook safe to leave installed.
pub(crate) fn restore_for_panic() {
    restore_terminal(&mut io::stdout());
}

/// Queue the teardown sequence for the modes in `state`.
///
/// Split from [`restore_terminal`] so the emitted sequence can be asserted without
/// a tty, the same way the flush path is. Raw mode is absent by design: it is a
/// syscall rather than a sequence, so it stays with the caller.
fn queue_restore<W: Write>(out: &mut W, state: u8) -> io::Result<()> {
    if state & CURSOR_HIDDEN != 0 {
        queue!(out, Show)?;
    }
    if state & MOUSE_CAPTURE != 0 {
        queue!(out, DisableMouseCapture)?;
    }
    if state & FOCUS_CHANGE != 0 {
        queue!(out, DisableFocusChange)?;
    }
    if state & ALTERNATE_SCREEN != 0 {
        queue!(out, LeaveAlternateScreen)?;
    }
    queue!(
        out,
        SetCursorStyle::DefaultUserShape,
        Print("\x1b]112\x07"),
        ResetColor,
        SetAttribute(Attribute::Reset),
        // A flush that failed partway leaves the terminal holding its output back.
        EndSynchronizedUpdate
    )
}

fn queue_cursor<W: Write>(stdout: &mut W, cursor: Option<RenderCursor>) -> io::Result<()> {
    let Some(cursor) = cursor else {
        queue!(stdout, Hide)?;
        return Ok(());
    };

    if !cursor.visible || cursor.x < 0 || cursor.y < 0 {
        queue!(stdout, Hide)?;
        return Ok(());
    }

    let Ok(x) = u16::try_from(cursor.x) else {
        queue!(stdout, Hide)?;
        return Ok(());
    };
    let Ok(y) = u16::try_from(cursor.y) else {
        queue!(stdout, Hide)?;
        return Ok(());
    };
    if !cursor.native {
        queue!(stdout, Hide)?;
        return Ok(());
    }

    queue!(
        stdout,
        cursor_style(cursor),
        Print(cursor_color_sequence(cursor.color)),
        MoveTo(x, y),
        Show
    )
}

fn cursor_color_sequence(color: Rgb) -> String {
    format!("\x1b]12;#{:02x}{:02x}{:02x}\x07", color.r, color.g, color.b)
}

fn cursor_style(cursor: RenderCursor) -> SetCursorStyle {
    // Steady even while blinking: the engine hides it in the off phases, and a terminal's own
    // blink restarts every time a frame shows the cursor again.
    match cursor.shape {
        CursorShape::Block => SetCursorStyle::SteadyBlock,
        CursorShape::Underline => SetCursorStyle::SteadyUnderScore,
        CursorShape::Bar => SetCursorStyle::SteadyBar,
    }
}

fn queue_images<W: Write>(out: &mut W, images: &ImageDraws, pen: &mut Pen) -> io::Result<()> {
    for image in &images.draws {
        queue!(out, MoveTo(image.x, image.y))?;
        out.write_all(&image.bytes)?;
        pen.forget_position_and_colors();
        for change in &image.cover {
            queue_cell(out, change.x, change.y, &change.cell, pen)?;
        }
    }
    Ok(())
}

/// What the terminal holds after the cells written so far in a flush, so each cell sends
/// only what differs from it: a cell right after the previous one needs no cursor move, and
/// a color already set is not sent again. `None` means unknown, which always sends.
///
/// Attributes are tracked exactly, from the reset each flush starts with. Their transitions
/// never send SGR 0, which would also reset the colors tracked here.
#[derive(Default)]
struct Pen {
    at: Option<(u16, u16)>,
    fg: Option<Option<Rgb>>,
    bg: Option<Option<Rgb>>,
    attrs: CellAttrs,
}

impl Pen {
    /// After bytes that may move the cursor or change colors without going through here.
    fn forget_position_and_colors(&mut self) {
        self.at = None;
        self.fg = None;
        self.bg = None;
    }
}

/// Queue a single cell (no flush), sending only what the terminal does not already hold.
///
/// The cursor is taken to advance by the cell's width once its text is printed, as a full
/// redraw already assumes within a run.
fn queue_cell<W: Write>(out: &mut W, x: u16, y: u16, cell: &Cell, pen: &mut Pen) -> io::Result<()> {
    if cell.is_wide_continuation() {
        return Ok(());
    }

    if pen.at != Some((x, y)) {
        queue!(out, MoveTo(x, y))?;
    }
    if pen.fg != Some(cell.fg) {
        queue!(out, SetForegroundColor(to_crossterm_color(cell.fg)))?;
        pen.fg = Some(cell.fg);
    }
    if pen.bg != Some(cell.bg) {
        queue!(out, SetBackgroundColor(to_crossterm_color(cell.bg)))?;
        pen.bg = Some(cell.bg);
    }
    queue_attr_transitions(out, &mut pen.attrs, cell.attrs)?;
    queue!(out, Print(cell.terminal_text()))?;
    pen.at = Some((x.saturating_add(u16::from(cell.content_width())), y));
    Ok(())
}

/// Emit only the SGR changes between the terminal's current attribute state and `target`.
///
/// A blanket `Attribute::Reset` per cell is not an option: SGR 0 also resets colors, so it
/// would fight the color writes.
fn queue_attr_transitions<W: Write>(
    stdout: &mut W,
    current: &mut CellAttrs,
    target: CellAttrs,
) -> io::Result<()> {
    // SGR 22 ends bold and dim together, so dropping either one ends both and the other is set
    // again.
    let dropped = (current.bold && !target.bold) || (current.dim && !target.dim);
    if dropped {
        queue!(stdout, SetAttribute(Attribute::NormalIntensity))?;
    }
    if target.bold && (dropped || !current.bold) {
        queue!(stdout, SetAttribute(Attribute::Bold))?;
    }
    if target.dim && (dropped || !current.dim) {
        queue!(stdout, SetAttribute(Attribute::Dim))?;
    }
    if target.italic != current.italic {
        let attr = if target.italic {
            Attribute::Italic
        } else {
            Attribute::NoItalic
        };
        queue!(stdout, SetAttribute(attr))?;
    }
    if target.underline != current.underline {
        let attr = if target.underline {
            Attribute::Underlined
        } else {
            Attribute::NoUnderline
        };
        queue!(stdout, SetAttribute(attr))?;
    }
    if target.strikethrough != current.strikethrough {
        let attr = if target.strikethrough {
            Attribute::CrossedOut
        } else {
            Attribute::NotCrossedOut
        };
        queue!(stdout, SetAttribute(attr))?;
    }

    *current = target;
    Ok(())
}

/// Convert optional [`Rgb`] to a crossterm color.
fn to_crossterm_color(color: Option<Rgb>) -> crossterm::style::Color {
    match color {
        Some(rgb) => crossterm::style::Color::Rgb {
            r: rgb.r,
            g: rgb.g,
            b: rgb.b,
        },
        None => crossterm::style::Color::Reset,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::render::grid::{CellContent, Glyph};

    /// Every mode that shows up as an escape sequence. Raw mode is a syscall, so
    /// it is deliberately not part of what [`queue_restore`] emits.
    const SEQUENCED: [u8; 4] = [CURSOR_HIDDEN, MOUSE_CAPTURE, FOCUS_CHANGE, ALTERNATE_SCREEN];

    fn restore_bytes(state: u8) -> String {
        let mut out = Vec::new();
        queue_restore(&mut out, state).expect("writing to a Vec cannot fail");
        String::from_utf8(out).expect("restore sequence is valid utf-8")
    }

    #[test]
    fn each_active_mode_adds_its_own_teardown() {
        let tail = restore_bytes(0);
        for flag in SEQUENCED {
            let emitted = restore_bytes(flag);
            assert!(
                emitted.len() > tail.len(),
                "mode {flag:#06b} emitted no teardown"
            );
            assert!(
                emitted.ends_with(&tail),
                "the unconditional reset tail must come last, after mode {flag:#06b}"
            );
        }
    }

    #[test]
    fn inactive_modes_are_left_alone() {
        let all: u8 = SEQUENCED.iter().fold(0, |acc, flag| acc | flag);
        for flag in SEQUENCED {
            let without = restore_bytes(all & !flag);
            assert!(
                without.len() < restore_bytes(all).len(),
                "mode {flag:#06b} was torn down despite being inactive"
            );
        }
    }

    /// The one sequence worth pinning literally: failing to leave the alternate
    /// screen is what strands a user looking at a dead frame.
    #[test]
    fn leaving_the_alternate_screen_emits_its_sequence() {
        assert!(restore_bytes(ALTERNATE_SCREEN).contains("\x1b[?1049l"));
        assert!(!restore_bytes(CURSOR_HIDDEN).contains("\x1b[?1049l"));
    }

    #[test]
    fn raw_mode_alone_emits_only_the_reset_tail() {
        assert_eq!(restore_bytes(RAW_MODE), restore_bytes(0));
    }

    #[test]
    fn a_clipboard_write_goes_after_the_bell_and_before_the_frame() {
        let outbound = Outbound {
            bell: true,
            clipboard: Some("héllo".to_string()),
        };
        let mut out = Vec::new();
        flush_changes_into(&mut out, &[], &[], &ImageDraws::default(), None, &outbound)
            .expect("writing to a Vec cannot fail");
        let frame = String::from_utf8(out).expect("flush output is valid utf-8");

        let rest = frame
            .strip_prefix("\x07\x1b]52;c;aMOpbGxv\x07")
            .unwrap_or_else(|| panic!("{frame:?}"));
        assert!(rest.starts_with(BEGIN_SYNC), "{frame:?}");
    }

    const BEGIN_SYNC: &str = "\x1b[?2026h";
    const END_SYNC: &str = "\x1b[?2026l";

    fn ringing(bell: bool) -> Outbound {
        Outbound {
            bell,
            clipboard: None,
        }
    }

    fn full_bytes(bell: bool) -> String {
        let mut out = Vec::new();
        flush_full_into(
            &mut out,
            &Grid::new(4, 2),
            &[],
            &ImageDraws::default(),
            None,
            &ringing(bell),
        )
        .expect("writing to a Vec cannot fail");
        String::from_utf8(out).expect("flush output is valid utf-8")
    }

    fn changes_bytes(bell: bool) -> String {
        let mut out = Vec::new();
        flush_changes_into(
            &mut out,
            &[],
            &[],
            &ImageDraws::default(),
            None,
            &ringing(bell),
        )
        .expect("writing to a Vec cannot fail");
        String::from_utf8(out).expect("flush output is valid utf-8")
    }

    #[test]
    fn a_full_redraw_writes_over_the_screen_without_clearing_it() {
        let full = full_bytes(false);
        assert!(!full.contains("\x1b[2J"), "{full:?}");
        assert_eq!(full.matches(' ').count(), 8, "{full:?}");
    }

    #[test]
    fn both_flushes_are_one_synchronized_update_after_the_bell() {
        for frame in [full_bytes(true), changes_bytes(true)] {
            let rest = frame.strip_prefix('\x07').expect("the bell comes first");
            assert!(rest.starts_with(BEGIN_SYNC), "{frame:?}");
            assert!(rest.ends_with(END_SYNC), "{frame:?}");
            assert_eq!(rest.matches(BEGIN_SYNC).count(), 1, "{frame:?}");
        }
    }

    #[test]
    fn restoring_ends_any_synchronized_update() {
        assert!(restore_bytes(0).contains(END_SYNC));
    }

    const WHITE: Rgb = Rgb {
        r: 255,
        g: 255,
        b: 255,
        a: 255,
    };
    const NAVY: Rgb = Rgb {
        r: 0,
        g: 0,
        b: 128,
        a: 255,
    };
    const RED: Rgb = Rgb {
        r: 255,
        g: 0,
        b: 0,
        a: 255,
    };

    fn glyph(x: u16, y: u16, text: &str, width: u8) -> CellChange {
        CellChange {
            x,
            y,
            cell: Cell {
                content: CellContent::Glyph {
                    text: Glyph::new(text),
                    width,
                },
                fg: Some(WHITE),
                bg: Some(NAVY),
                attrs: CellAttrs::default(),
            },
        }
    }

    fn flushed(changes: &[CellChange]) -> String {
        let mut out = Vec::new();
        flush_changes_into(
            &mut out,
            changes,
            &[],
            &ImageDraws::default(),
            None,
            &Outbound::default(),
        )
        .expect("writing to a Vec cannot fail");
        String::from_utf8(out).expect("flush output is valid utf-8")
    }

    /// Every cursor move in `bytes`, as zero-based (x, y).
    fn moves(bytes: &str) -> Vec<(u16, u16)> {
        bytes
            .split("\x1b[")
            .filter_map(|sequence| {
                let (row, rest) = sequence.split_once(';')?;
                let (column, _) = rest.split_once('H')?;
                Some((
                    column.parse::<u16>().ok()? - 1,
                    row.parse::<u16>().ok()? - 1,
                ))
            })
            .collect()
    }

    fn foregrounds(bytes: &str) -> usize {
        bytes.matches("\x1b[38;").count()
    }

    fn backgrounds(bytes: &str) -> usize {
        bytes.matches("\x1b[48;").count()
    }

    #[test]
    fn a_run_of_adjacent_changes_sends_one_move_and_one_color_pair() {
        let bytes = flushed(&[
            glyph(2, 1, "a", 1),
            glyph(3, 1, "b", 1),
            glyph(4, 1, "c", 1),
        ]);
        assert_eq!(moves(&bytes), [(2, 1)], "{bytes:?}");
        assert_eq!(
            (foregrounds(&bytes), backgrounds(&bytes)),
            (1, 1),
            "{bytes:?}"
        );
        assert!(bytes.contains("abc"), "{bytes:?}");
    }

    #[test]
    fn a_gap_or_a_new_row_moves_the_cursor_without_resending_colors() {
        let bytes = flushed(&[
            glyph(0, 0, "a", 1),
            glyph(2, 0, "b", 1),
            glyph(3, 0, "c", 1),
            glyph(0, 1, "d", 1),
        ]);
        assert_eq!(moves(&bytes), [(0, 0), (2, 0), (0, 1)], "{bytes:?}");
        assert_eq!(
            (foregrounds(&bytes), backgrounds(&bytes)),
            (1, 1),
            "{bytes:?}"
        );
    }

    #[test]
    fn only_the_color_that_changed_is_sent() {
        let mut red = glyph(1, 0, "b", 1);
        red.cell.fg = Some(RED);
        let mut unset = glyph(2, 0, "c", 1);
        unset.cell.fg = Some(RED);
        unset.cell.bg = None;
        let bytes = flushed(&[glyph(0, 0, "a", 1), red, unset]);
        assert_eq!(moves(&bytes), [(0, 0)], "{bytes:?}");
        assert_eq!(foregrounds(&bytes), 2, "{bytes:?}");
        assert_eq!(backgrounds(&bytes), 1, "{bytes:?}");
        assert!(bytes.contains("\x1b[49m"), "{bytes:?}");
    }

    #[test]
    fn an_attribute_change_keeps_the_run() {
        let mut bold = glyph(1, 0, "b", 1);
        bold.cell.attrs.bold = true;
        let bytes = flushed(&[glyph(0, 0, "a", 1), bold, glyph(2, 0, "c", 1)]);
        assert_eq!(moves(&bytes), [(0, 0)], "{bytes:?}");
        assert_eq!(
            (foregrounds(&bytes), backgrounds(&bytes)),
            (1, 1),
            "{bytes:?}"
        );
        assert!(bytes.contains("a\x1b[1mb\x1b[22mc"), "{bytes:?}");
    }

    #[test]
    fn ending_dim_under_bold_sets_bold_again() {
        let mut both = glyph(0, 0, "a", 1);
        both.cell.attrs.bold = true;
        both.cell.attrs.dim = true;
        let mut bold = glyph(1, 0, "b", 1);
        bold.cell.attrs.bold = true;
        let bytes = flushed(&[both, bold, glyph(2, 0, "c", 1)]);
        assert!(
            bytes.contains("\x1b[1m\x1b[2ma\x1b[22m\x1b[1mb\x1b[22mc"),
            "{bytes:?}"
        );
    }

    #[test]
    fn strikethrough_is_written_on_and_off() {
        let mut struck = glyph(1, 0, "b", 1);
        struck.cell.attrs.strikethrough = true;
        let bytes = flushed(&[glyph(0, 0, "a", 1), struck, glyph(2, 0, "c", 1)]);
        assert!(bytes.contains("a\x1b[9mb\x1b[29mc"), "{bytes:?}");
    }

    #[test]
    fn a_wide_glyph_advances_the_cursor_past_its_continuation() {
        let mut continuation = glyph(1, 0, "", 1);
        continuation.cell.content = CellContent::WideContinuation;
        let bytes = flushed(&[glyph(0, 0, "世", 2), continuation, glyph(2, 0, "a", 1)]);
        assert_eq!(moves(&bytes), [(0, 0)], "{bytes:?}");
        assert!(bytes.contains("世a"), "{bytes:?}");
    }
}
