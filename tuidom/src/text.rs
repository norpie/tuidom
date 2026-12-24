//! Where text sits on screen, one row at a time.
//!
//! Painting, hit-testing, selection, measurement and the Input cursor all split text into rows
//! through [`rows`] and place each row through [`VisualLine`], so where lines wrap and the order
//! glyphs are drawn in are decided in one place. Today that order is the stored order.

use unicode_segmentation::UnicodeSegmentation;
use unicode_width::UnicodeWidthStr;

/// Each line of `text` with the byte offset it starts at, split as `str::lines` splits:
/// on `\n`, dropping a `\r` before it, with no empty line after a trailing newline.
pub(crate) fn lines(text: &str) -> impl Iterator<Item = (usize, &str)> {
    text.split_inclusive('\n').scan(0, |start, piece| {
        let line_start = *start;
        *start += piece.len();
        let line = match piece.strip_suffix('\n') {
            Some(line) => line.strip_suffix('\r').unwrap_or(line),
            None => piece,
        };
        Some((line_start, line))
    })
}

/// As [`lines`], plus the empty line after a trailing newline, or the one line of empty
/// text, since an Input's cursor can sit there.
pub(crate) fn input_lines(text: &str) -> impl Iterator<Item = (usize, &str)> {
    let last = (text.is_empty() || text.ends_with('\n')).then_some((text.len(), ""));
    lines(text).chain(last)
}

/// One screen row of text: a whole line, or the part of one that fits before it wraps.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) struct Row<'a> {
    /// Byte offset of the row's first grapheme in the whole text.
    pub(crate) start: usize,
    /// The row's text, without the newline ending its line.
    pub(crate) text: &'a str,
    /// Whether the line goes on in the next row, so the offset ending this row also starts that
    /// one.
    pub(crate) soft: bool,
}

/// Each of `lines` as the rows it takes at `width` cells, or one row each when `width` is `None`
/// or 0.
///
/// A line breaks after a run of break spaces (see [`is_break_space`]), which stays at the end of
/// the upper row even where it runs past `width`. A word wider than a row breaks between
/// graphemes, though a wide glyph is never split and a row always takes at least one grapheme.
/// Rows are found as they are taken, so walking them allocates nothing.
pub(crate) fn rows<'a, I>(lines: I, width: Option<u16>) -> Rows<'a, I::IntoIter>
where
    I: IntoIterator<Item = (usize, &'a str)>,
{
    Rows {
        lines: lines.into_iter(),
        width: width.filter(|&width| width > 0).map(i32::from),
        line: None,
    }
}

/// The iterator [`rows`] returns.
pub(crate) struct Rows<'a, I> {
    lines: I,
    width: Option<i32>,
    /// The line being wrapped, its start in the whole text, and where its next row starts.
    line: Option<(usize, &'a str, usize)>,
}

impl<'a, I: Iterator<Item = (usize, &'a str)>> Iterator for Rows<'a, I> {
    type Item = Row<'a>;

    fn next(&mut self) -> Option<Row<'a>> {
        let (start, line, from) = match self.line.take() {
            Some(line) => line,
            None => {
                let (start, line) = self.lines.next()?;
                (start, line, 0)
            }
        };
        let end = match self.width {
            Some(width) => row_end(line, from, width),
            None => line.len(),
        };
        let soft = end < line.len();
        if soft {
            self.line = Some((start, line, end));
        }
        Some(Row {
            start: start + from,
            text: &line[from..end],
            soft,
        })
    }
}

/// The index of the row `offset` is drawn on, and the row. An offset ending a row that wraps is
/// drawn at the start of the next one, or at the end of that row with `at_row_end`.
pub(crate) fn row_at<'a>(
    rows: impl Iterator<Item = Row<'a>>,
    offset: usize,
    at_row_end: bool,
) -> Option<(usize, Row<'a>)> {
    let mut found = None;
    for (index, row) in rows.enumerate() {
        if row.start > offset {
            break;
        }
        found = Some((index, row));
        if at_row_end && row.soft && row.start + row.text.len() == offset {
            break;
        }
    }
    found
}

/// Whether a line may break after `c`: whitespace, apart from the no-break spaces.
pub(crate) fn is_break_space(c: char) -> bool {
    c.is_whitespace() && !matches!(c, '\u{a0}' | '\u{2007}' | '\u{202f}')
}

/// Where the row of `line` starting at `from` ends: after its last break space before a
/// grapheme that does not fit, or before that grapheme when the row has no break space.
fn row_end(line: &str, from: usize, width: i32) -> usize {
    let mut column = 0;
    let mut break_at = None;
    for (offset, grapheme) in line[from..].grapheme_indices(true) {
        let offset = from + offset;
        let cells = UnicodeWidthStr::width(grapheme).min(2) as i32;
        if grapheme.chars().all(is_break_space) {
            column += cells;
            break_at = Some(offset + grapheme.len());
        } else if column + cells > width && offset > from {
            return break_at.unwrap_or(offset);
        } else {
            column += cells;
        }
    }
    line.len()
}

/// One line of text as it is laid out in cells.
///
/// Offsets are bytes into the line as stored; columns count cells from the line's left edge.
#[derive(Debug, Clone, Copy)]
pub(crate) struct VisualLine<'a> {
    text: &'a str,
}

/// A visible glyph: the grapheme at `offset`, drawn from `column` across `width` cells.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Placement {
    pub(crate) offset: usize,
    pub(crate) column: i32,
    pub(crate) width: i32,
}

/// The offset a column maps to, and how many columns away from a glyph it is: 0 for a
/// glyph under the column, else the distance to the nearer end of the line.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct ColumnHit {
    pub(crate) offset: usize,
    pub(crate) distance: u32,
}

impl<'a> VisualLine<'a> {
    pub(crate) fn new(text: &'a str) -> Self {
        VisualLine { text }
    }

    /// The line's graphemes in the order they are drawn, left to right.
    pub(crate) fn text(&self) -> &'a str {
        self.text
    }

    /// Every grapheme that takes a cell, left to right. Zero-width graphemes take none and
    /// are left out; a wider one counts as two, as the grid draws it.
    pub(crate) fn placements(&self) -> impl Iterator<Item = Placement> + 'a {
        self.text
            .grapheme_indices(true)
            .scan(0i32, |column, (offset, grapheme)| {
                let width = UnicodeWidthStr::width(grapheme).min(2) as i32;
                let placement = Placement {
                    offset,
                    column: *column,
                    width,
                };
                *column = column.saturating_add(width);
                Some(placement)
            })
            .filter(|placement| placement.width > 0)
    }

    /// The column a cursor at `offset` is drawn in: the start of the glyph there, or the
    /// cell after the line's last glyph.
    pub(crate) fn column_of(&self, offset: usize) -> i32 {
        self.placements()
            .take_while(|placement| placement.offset < offset)
            .last()
            .map_or(0, |placement| {
                placement.column.saturating_add(placement.width)
            })
    }

    /// The offset under `column`. A column inside a wide glyph maps to that glyph. A column
    /// left of the line maps to its start, and one past its last glyph to its end, the cell
    /// right after the last glyph counting as one column away.
    pub(crate) fn offset_at(&self, column: i32) -> ColumnHit {
        if column < 0 {
            return ColumnHit {
                offset: 0,
                distance: column.unsigned_abs(),
            };
        }
        let mut end = 0;
        for placement in self.placements() {
            if column < placement.column.saturating_add(placement.width) {
                return ColumnHit {
                    offset: placement.offset,
                    distance: 0,
                };
            }
            end = placement.column.saturating_add(placement.width);
        }
        ColumnHit {
            offset: self.text.len(),
            distance: column.abs_diff(end).saturating_add(1),
        }
    }

    /// The column runs, start inclusive and end exclusive, covered by the glyphs whose
    /// offsets fall in `from..to`. Empty when no visible glyph does.
    pub(crate) fn selected_runs(&self, from: usize, to: usize) -> Vec<(i32, i32)> {
        let mut runs: Vec<(i32, i32)> = Vec::new();
        for placement in self.placements() {
            if placement.offset < from || placement.offset >= to {
                continue;
            }
            let end = placement.column.saturating_add(placement.width);
            match runs.last_mut() {
                Some(run) if run.1 == placement.column => run.1 = end,
                _ => runs.push((placement.column, end)),
            }
        }
        runs
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn placed(text: &str) -> Vec<(usize, i32, i32)> {
        VisualLine::new(text)
            .placements()
            .map(|p| (p.offset, p.column, p.width))
            .collect()
    }

    fn hit(offset: usize, distance: u32) -> ColumnHit {
        ColumnHit { offset, distance }
    }

    #[test]
    fn wide_glyphs_take_two_columns() {
        assert_eq!(placed("a中b"), vec![(0, 0, 1), (1, 1, 2), (4, 3, 1)]);
    }

    #[test]
    fn zero_width_graphemes_take_no_column() {
        // A lone combining mark at the start is its own grapheme, with no width.
        assert_eq!(placed("\u{301}ab"), vec![(2, 0, 1), (3, 1, 1)]);
        // After a letter it joins it, and the letter keeps one column.
        assert_eq!(placed("e\u{301}x"), vec![(0, 0, 1), (3, 1, 1)]);
    }

    #[test]
    fn a_cursor_column_is_the_width_before_it() {
        let line = VisualLine::new("a中b");
        assert_eq!(line.column_of(0), 0);
        assert_eq!(line.column_of(1), 1);
        assert_eq!(line.column_of(4), 3);
        assert_eq!(line.column_of(5), 4);
        assert_eq!(VisualLine::new("").column_of(0), 0);
    }

    #[test]
    fn a_column_inside_a_wide_glyph_maps_to_that_glyph() {
        let line = VisualLine::new("a中b");
        assert_eq!(line.offset_at(1), hit(1, 0));
        assert_eq!(line.offset_at(2), hit(1, 0));
        assert_eq!(line.offset_at(3), hit(4, 0));
    }

    #[test]
    fn columns_off_the_line_snap_to_its_ends() {
        let line = VisualLine::new("ab");
        assert_eq!(line.offset_at(-2), hit(0, 2));
        assert_eq!(line.offset_at(2), hit(2, 1));
        assert_eq!(line.offset_at(4), hit(2, 3));
        assert_eq!(VisualLine::new("").offset_at(0), hit(0, 1));
    }

    #[test]
    fn a_selection_covers_the_columns_of_its_glyphs() {
        let line = VisualLine::new("a中bc");
        assert_eq!(line.selected_runs(1, 5), vec![(1, 4)]);
        assert_eq!(line.selected_runs(0, 6), vec![(0, 5)]);
        // A range ending inside a glyph covers it only if the glyph starts in it.
        assert_eq!(line.selected_runs(2, 5), vec![(3, 4)]);
    }

    #[test]
    fn a_selection_of_nothing_visible_has_no_runs() {
        let line = VisualLine::new("a\u{200b}b");
        assert_eq!(line.selected_runs(1, 4), Vec::<(i32, i32)>::new());
        assert_eq!(line.selected_runs(2, 2), Vec::<(i32, i32)>::new());
    }

    #[test]
    fn lines_split_on_newlines_and_drop_carriage_returns() {
        let split: Vec<_> = lines("ab\ncd\r\nef").collect();
        assert_eq!(split, vec![(0, "ab"), (3, "cd"), (7, "ef")]);
        assert_eq!(lines("a\rb").collect::<Vec<_>>(), vec![(0, "a\rb")]);
    }

    #[test]
    fn lines_match_str_lines_at_the_edges() {
        for text in ["", "\n", "a\n", "a\n\nb", "\r\n", "a\r"] {
            let ours: Vec<_> = lines(text).map(|(_, line)| line).collect();
            let std: Vec<_> = text.lines().collect();
            assert_eq!(ours, std, "{text:?}");
        }
    }

    #[test]
    fn input_lines_keep_the_line_after_a_trailing_newline() {
        assert_eq!(input_lines("").collect::<Vec<_>>(), vec![(0, "")]);
        assert_eq!(
            input_lines("a\n").collect::<Vec<_>>(),
            vec![(0, "a"), (2, "")]
        );
        assert_eq!(input_lines("a").collect::<Vec<_>>(), vec![(0, "a")]);
    }

    fn wrapped(text: &str, width: u16) -> Vec<(usize, &str, bool)> {
        rows(input_lines(text), Some(width))
            .map(|row| (row.start, row.text, row.soft))
            .collect()
    }

    #[test]
    fn without_a_width_each_line_is_one_row() {
        let unwrapped: Vec<_> = rows(lines("a long line\nb"), None)
            .map(|row| (row.start, row.text, row.soft))
            .collect();
        assert_eq!(unwrapped, vec![(0, "a long line", false), (12, "b", false)]);
        assert_eq!(wrapped("a long line", 0), vec![(0, "a long line", false)]);
    }

    #[test]
    fn lines_break_after_whitespace_which_stays_on_the_upper_row() {
        assert_eq!(
            wrapped("the quick fox", 9),
            vec![(0, "the quick ", true), (10, "fox", false)]
        );
        assert_eq!(
            wrapped("the quick fox", 8),
            vec![(0, "the ", true), (4, "quick ", true), (10, "fox", false)]
        );
        assert_eq!(
            wrapped("ab   cd", 3),
            vec![(0, "ab   ", true), (5, "cd", false)]
        );
        assert_eq!(wrapped("fits", 4), vec![(0, "fits", false)]);
    }

    const NO_BREAK_SPACES: [char; 3] = ['\u{a0}', '\u{2007}', '\u{202f}'];

    #[test]
    fn a_no_break_space_moves_its_words_to_the_next_row_together() {
        for space in NO_BREAK_SPACES {
            let text = format!("a bb{space}cc");
            assert_eq!(
                wrapped(&text, 5),
                vec![(0, "a ", true), (2, &text[2..], false)],
                "{space:?}"
            );
        }
    }

    #[test]
    fn words_joined_by_a_no_break_space_wider_than_a_row_break_between_graphemes() {
        for space in NO_BREAK_SPACES {
            let text = format!("ab{space}cdef");
            let cut = 3 + space.len_utf8();
            assert_eq!(
                wrapped(&text, 4),
                vec![(0, &text[..cut], true), (cut, "def", false)],
                "{space:?}"
            );
        }
    }

    #[test]
    fn a_word_joiner_gives_no_break() {
        assert_eq!(
            wrapped("a bc\u{2060}de", 5),
            vec![(0, "a ", true), (2, "bc\u{2060}de", false)]
        );
    }

    #[test]
    fn a_word_wider_than_a_row_breaks_between_graphemes() {
        assert_eq!(
            wrapped("abcdefg", 3),
            vec![(0, "abc", true), (3, "def", true), (6, "g", false)]
        );
        assert_eq!(
            wrapped("a bcdefg", 3),
            vec![(0, "a ", true), (2, "bcd", true), (5, "efg", false)]
        );
    }

    #[test]
    fn wide_glyphs_are_never_split() {
        assert_eq!(
            wrapped("中文字", 5),
            vec![(0, "中文", true), (6, "字", false)]
        );
        assert_eq!(wrapped("中a", 1), vec![(0, "中", true), (3, "a", false)]);
    }

    #[test]
    fn zero_width_graphemes_stay_with_their_row() {
        assert_eq!(
            wrapped("ab\u{200b}cd", 2),
            vec![(0, "ab\u{200b}", true), (5, "cd", false)]
        );
    }

    #[test]
    fn hard_lines_wrap_on_their_own_and_keep_their_offsets() {
        assert_eq!(
            wrapped("abc\nde f\n", 2),
            vec![
                (0, "ab", true),
                (2, "c", false),
                (4, "de ", true),
                (7, "f", false),
                (9, "", false),
            ]
        );
    }
}
