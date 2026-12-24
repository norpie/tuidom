use tuidom::event::{KeyCode, KeyModifiers};

use super::{Key, Outcome, Vim, VimMode};

/// Feeds keys to a `Vim` and plays the Input's part for what it passes. The state prints with `|`
/// before the cursor's character, and a visual selection in `[` `]`.
struct Editor {
    vim: Vim,
    text: String,
    cursor: usize,
    mode: VimMode,
    selection: Option<std::ops::Range<usize>>,
    copied: Vec<String>,
    outcomes: Vec<&'static str>,
}

impl Editor {
    fn new(marked: &str) -> Self {
        let cursor = marked.find('|').unwrap_or(0);
        Self {
            vim: Vim::default(),
            text: marked.replacen('|', "", 1),
            cursor,
            mode: VimMode::Normal,
            selection: None,
            copied: Vec::new(),
            outcomes: Vec::new(),
        }
    }

    fn keys(&mut self, keys: &str) -> &mut Self {
        let mut rest = keys;
        while !rest.is_empty() {
            let (code, mods, len) = parse_key(rest);
            self.press(code, mods);
            rest = &rest[len..];
        }
        self
    }

    fn press(&mut self, code: KeyCode, mods: KeyModifiers) {
        let printable =
            matches!(code, KeyCode::Char(_)) && (mods.is_empty() || mods == KeyModifiers::SHIFT);
        let key = Key {
            code,
            mods,
            edits_input: printable
                || matches!(code, KeyCode::Backspace | KeyCode::Delete | KeyCode::Enter),
        };
        match self.vim.key(self.mode, &self.text, self.cursor, key) {
            Outcome::Pass => {
                self.outcomes.push("pass");
                if let KeyCode::Char(c) = code {
                    if self.mode == VimMode::Insert {
                        self.text.insert(self.cursor, c);
                        self.cursor += c.len_utf8();
                    }
                } else if code == KeyCode::Enter && self.mode == VimMode::Insert {
                    self.text.insert(self.cursor, '\n');
                    self.cursor += 1;
                }
            }
            Outcome::Swallow => self.outcomes.push("swallow"),
            Outcome::Act(a) => {
                self.outcomes.push("act");
                if let Some(t) = a.text {
                    self.text = t;
                }
                self.cursor = a.cursor;
                self.selection = a.selection;
                self.mode = a.mode;
                if let Some(c) = a.copied {
                    self.copied.push(c);
                }
            }
        }
    }

    fn enter(&mut self, to: VimMode) -> &mut Self {
        if let Some(a) = self.vim.enter(self.mode, to, &self.text, self.cursor) {
            if let Some(t) = a.text {
                self.text = t;
            }
            self.cursor = a.cursor;
            self.selection = a.selection;
            self.mode = a.mode;
        }
        self
    }

    fn show(&self) -> String {
        let mut s = self.text.clone();
        if let Some(r) = &self.selection {
            s.insert(r.end, ']');
            s.insert(r.start, '[');
            let shift = if self.cursor >= r.start { 1 } else { 0 }
                + if self.cursor >= r.end { 1 } else { 0 };
            s.insert(self.cursor + shift, '|');
        } else {
            s.insert(self.cursor, '|');
        }
        s
    }
}

fn parse_key(s: &str) -> (KeyCode, KeyModifiers, usize) {
    let none = KeyModifiers::empty();
    for (name, code, mods) in [
        ("<Esc>", KeyCode::Esc, none),
        ("<CR>", KeyCode::Enter, none),
        ("<Tab>", KeyCode::Tab, none),
        ("<BS>", KeyCode::Backspace, none),
        ("<Del>", KeyCode::Delete, none),
        ("<Left>", KeyCode::Left, none),
        ("<Right>", KeyCode::Right, none),
        ("<Up>", KeyCode::Up, none),
        ("<Down>", KeyCode::Down, none),
        ("<Home>", KeyCode::Home, none),
        ("<End>", KeyCode::End, none),
        ("<C-r>", KeyCode::Char('r'), KeyModifiers::CONTROL),
        ("<C-x>", KeyCode::Char('x'), KeyModifiers::CONTROL),
    ] {
        if s.starts_with(name) {
            return (code, mods, name.len());
        }
    }
    let c = s.chars().next().unwrap();
    let mods = if c.is_uppercase() {
        KeyModifiers::SHIFT
    } else {
        none
    };
    (KeyCode::Char(c), mods, c.len_utf8())
}

fn run(start: &str, keys: &str) -> String {
    Editor::new(start).keys(keys).show()
}

#[test]
fn horizontal_motions_stay_in_the_line() {
    assert_eq!(run("|abc\ndef", "l"), "a|bc\ndef");
    assert_eq!(run("|abc\ndef", "5l"), "ab|c\ndef");
    assert_eq!(run("ab|c\ndef", "h"), "a|bc\ndef");
    assert_eq!(run("a|bc\ndef", "9h"), "|abc\ndef");
    assert_eq!(run("a|bc", "<Right>"), "ab|c");
    assert_eq!(run("ab|c", "<Left>"), "a|bc");
    assert_eq!(run("ab|c", "<BS>"), "a|bc");
}

#[test]
fn vertical_motions_keep_the_goal_column() {
    assert_eq!(run("abcd|e\nxy\nabcdef", "j"), "abcde\nx|y\nabcdef");
    assert_eq!(run("abcd|e\nxy\nabcdef", "jj"), "abcde\nxy\nabcd|ef");
    assert_eq!(run("abcd|e\nxy\nabcdef", "jjk"), "abcde\nx|y\nabcdef");
    assert_eq!(run("abcd|e\nxy\nabcdef", "2j"), "abcde\nxy\nabcd|ef");
    assert_eq!(run("|a\nb", "5j"), "a\n|b");
    assert_eq!(run("|a\nb", "k"), "|a\nb");
    assert_eq!(run("a\n|b", "j"), "a\n|b");
    assert_eq!(run("ab|c\n\nxyz", "jj"), "abc\n\nxy|z");
    assert_eq!(run("ab|c\nxyz", "<Down>"), "abc\nxy|z");
    assert_eq!(run("abc\nxy|z", "<Up>"), "ab|c\nxyz");
}

#[test]
fn another_motion_drops_the_goal_column() {
    assert_eq!(run("abcd|e\nxy\nabcdef", "jhhj"), "abcde\nxy\n|abcdef");
    assert_eq!(run("abcd|e\nxy\nabcdef", "j0j"), "abcde\nxy\n|abcdef");
    assert_eq!(run("a|bc\nxyzw", "$j"), "abc\nxyz|w");
}

#[test]
fn j_and_k_count_columns_by_display_width() {
    assert_eq!(run("ab|c\n日本語", "j"), "abc\n日|本語");
    assert_eq!(run("日|本語\nabcdef", "j"), "日本語\nab|cdef");
}

#[test]
fn word_motions_use_vim_classes() {
    assert_eq!(run("|foo bar", "w"), "foo |bar");
    assert_eq!(run("|foo.bar", "w"), "foo|.bar");
    assert_eq!(run("|foo.bar", "ww"), "foo.|bar");
    assert_eq!(run("|foo_1 bar", "w"), "foo_1 |bar");
    assert_eq!(run("|foo   bar", "w"), "foo   |bar");
    assert_eq!(run("|foo\nbar", "w"), "foo\n|bar");
    assert_eq!(run("|foo\n\nbar", "w"), "foo\n|\nbar");
    assert_eq!(run("|foo\n\nbar", "ww"), "foo\n\n|bar");
    assert_eq!(run("|foo bar baz", "2w"), "foo bar |baz");
    assert_eq!(run("foo |bar", "w"), "foo ba|r");
    assert_eq!(run("foo bar|", "b"), "foo |bar");
    assert_eq!(run("foo b|ar", "b"), "foo |bar");
    assert_eq!(run("foo |bar", "b"), "|foo bar");
    assert_eq!(run("foo\n\n|bar", "b"), "foo\n|\nbar");
    assert_eq!(run("foo\n\n|bar", "bb"), "|foo\n\nbar");
    assert_eq!(run("foo.|bar", "b"), "foo|.bar");
    assert_eq!(run("|foo bar", "e"), "fo|o bar");
    assert_eq!(run("fo|o bar", "e"), "foo ba|r");
    assert_eq!(run("|foo\n\n bar", "ee"), "foo\n\n ba|r");
    assert_eq!(run("|foo bar baz", "3e"), "foo bar ba|z");
}

#[test]
fn line_motions() {
    assert_eq!(run("  a|bc  d", "0"), "|  abc  d");
    assert_eq!(run("a|bc", "<Home>"), "|abc");
    assert_eq!(run("  a|bc  d", "^"), "  |abc  d");
    assert_eq!(run("a|bc\ndef", "$"), "ab|c\ndef");
    assert_eq!(run("a|bc\ndef", "<End>"), "ab|c\ndef");
    assert_eq!(run("a|bc\ndef\nghi", "2$"), "abc\nde|f\nghi");
    assert_eq!(run("a|bc\ndef", "9$"), "abc\nde|f");
    assert_eq!(run("a|bc", "2$"), "a|bc");
    assert_eq!(run("a|bc\n\ndef", "j$"), "abc\n|\ndef");
}

#[test]
fn goto_lines() {
    assert_eq!(run("a\nb\n  |c", "gg"), "|a\nb\n  c");
    assert_eq!(run("a\n  b\n|c", "2gg"), "a\n  |b\nc");
    assert_eq!(run("a\n  b\n|c", "9gg"), "a\n  b\n|c");
    assert_eq!(run("|a\nb\n  c", "G"), "a\nb\n  |c");
    assert_eq!(run("|a\n  b\nc", "2G"), "a\n  |b\nc");
    assert_eq!(run("|a\nb", "g<Esc>"), "|a\nb");
}

#[test]
fn enter_and_plus_go_to_the_next_line() {
    assert_eq!(run("|a\n  b\nc", "<CR>"), "a\n  |b\nc");
    assert_eq!(run("|a\n  b\nc", "+"), "a\n  |b\nc");
    assert_eq!(run("|a\nb\nc", "2<CR>"), "a\nb\n|c");
    assert_eq!(run("a\n|b", "<CR>"), "a\n|b");
}

#[test]
fn delete_with_motions() {
    assert_eq!(run("|foo bar baz", "dw"), "|bar baz");
    assert_eq!(run("|foo bar baz", "2dw"), "|baz");
    assert_eq!(run("|foo bar baz", "d2w"), "|baz");
    assert_eq!(run("|foo bar baz bat qux", "2d2w"), "|qux");
    assert_eq!(run("foo |bar", "dw"), "foo| ");
    assert_eq!(run("foo b|ar", "db"), "foo |ar");
    assert_eq!(run("|foo bar", "de"), "| bar");
    assert_eq!(run("|foo bar", "d2e"), "|");
    assert_eq!(run("foo b|ar baz", "d$"), "foo |b");
    assert_eq!(run("foo b|ar baz", "d0"), "|ar baz");
    assert_eq!(run("  foo b|ar", "d^"), "  |ar");
    assert_eq!(run("a|bcd", "dl"), "a|cd");
    assert_eq!(run("ab|c", "dl"), "a|b");
    assert_eq!(run("a|bcd", "dh"), "|bcd");
    assert_eq!(run("a|bcd", "d2l"), "a|d");
    assert_eq!(run("a|bcd", "d9l"), "|a");
}

#[test]
fn dw_on_the_last_word_of_a_line_keeps_the_line_break() {
    assert_eq!(run("foo |bar\nbaz", "dw"), "foo| \nbaz");
    assert_eq!(run("foo |bar  \nbaz", "dw"), "foo| \nbaz");
    assert_eq!(run("|foo\nbar baz", "2dw"), "|baz");
    assert_eq!(run("a |b\nc d", "yw"), "a |b\nc d");
}

#[test]
fn linewise_operator_motions() {
    assert_eq!(run("a\n|b\nc\nd", "dj"), "a\n|d");
    assert_eq!(run("a\nb\n|c\nd", "dk"), "a\n|d");
    assert_eq!(run("a\n|b\nc\nd", "d2j"), "|a");
    assert_eq!(run("a\n|b\nc\nd", "dG"), "|a");
    assert_eq!(run("a\nb\n|c\nd", "dgg"), "|d");
    assert_eq!(run("|a\n  b\nc", "d<CR>"), "|c");
    assert_eq!(run("a\n|b", "dj"), "a\n|b");
    assert_eq!(run("|a\nb", "dk"), "|a\nb");
}

#[test]
fn dd_deletes_lines() {
    assert_eq!(run("a\n|b\nc", "dd"), "a\n|c");
    assert_eq!(run("a\nb\n|c", "dd"), "a\n|b");
    assert_eq!(run("|a", "dd"), "|");
    assert_eq!(run("|a\n  b\nc", "dd"), "  |b\nc");
    assert_eq!(run("|a\nb\nc\nd", "2dd"), "|c\nd");
    assert_eq!(run("a\nb\n|c\nd", "9dd"), "a\n|b");
    assert_eq!(run("|a\nb\nc\nd", "d2d"), "|c\nd");
    assert_eq!(run("|a\nb\nc\nd\ne\nf", "2d2d"), "|e\nf");
    assert_eq!(run("a\n|\nb", "dd"), "a\n|b");
}

#[test]
fn dd_leaves_the_line_break_when_it_ends_the_value() {
    assert_eq!(run("a\n|b\n", "dd"), "a\n|");
    assert_eq!(run("|a\n", "dd"), "|");
}

#[test]
fn big_d_and_x() {
    assert_eq!(run("ab|cd\nef", "D"), "a|b\nef");
    assert_eq!(run("ab|cd\nef\ngh", "2D"), "a|b\ngh");
    assert_eq!(run("ab|cd", "x"), "ab|d");
    assert_eq!(run("ab|cd", "2x"), "a|b");
    assert_eq!(run("ab|cd", "9x"), "a|b");
    assert_eq!(run("ab|cd", "<Del>"), "ab|d");
    assert_eq!(run("|\nb", "x"), "|\nb");
}

#[test]
fn yank_leaves_the_text_and_moves_to_the_start() {
    assert_eq!(run("foo |bar baz", "yb"), "|foo bar baz");
    assert_eq!(run("foo |bar baz", "yw"), "foo |bar baz");
    assert_eq!(run("a\n|b\nc", "yy"), "a\n|b\nc");
    assert_eq!(run("a\n|b\nc", "yk"), "|a\nb\nc");
    assert_eq!(run("a\nb\n|c", "2yk"), "|a\nb\nc");
    let mut e = Editor::new("|foo bar");
    e.keys("yw");
    assert_eq!(e.copied, ["foo "]);
    let mut e = Editor::new("a\n|b\nc");
    e.keys("yy");
    assert_eq!(e.copied, ["b\n"]);
}

#[test]
fn change_enters_insert() {
    let mut e = Editor::new("|foo bar");
    e.keys("cwxy");
    assert_eq!((e.show().as_str(), e.mode), ("xy| bar", VimMode::Insert));
    assert_eq!(run("|foo bar", "cwxy<Esc>"), "x|y bar");
    assert_eq!(run("foo b|ar", "cwxy<Esc>"), "foo bx|y");
    assert_eq!(run("fo|o bar", "cwX<Esc>"), "fo|X bar");
    assert_eq!(run("|foo bar baz", "2cwX<Esc>"), "|X baz");
    assert_eq!(run("|foo  bar", "lllcwX<Esc>"), "foo|Xbar");
    assert_eq!(run("|foo bar", "cex<Esc>"), "|x bar");
    assert_eq!(run("a|b cd", "c$Z<Esc>"), "a|Z");
    assert_eq!(run("a|b cd", "CZ<Esc>"), "a|Z");
    assert_eq!(run("a|bcd", "clZ<Esc>"), "a|Zcd");
    assert_eq!(run("a|bcd", "chZ<Esc>"), "|Zbcd");
    assert_eq!(run("|\nb", "cwZ<Esc>"), "|Z\nb");
}

#[test]
fn cc_empties_the_lines_and_inserts() {
    assert_eq!(run("a\n|bcd\ne", "ccX<Esc>"), "a\n|X\ne");
    assert_eq!(run("|a\nb\nc", "2ccX<Esc>"), "|X\nc");
    assert_eq!(run("|a\nb\nc", "c2cX<Esc>"), "|X\nc");
    assert_eq!(run("a\n|b\nc", "cjX<Esc>"), "a\n|X");
    let mut e = Editor::new("a\n|b\nc");
    e.keys("cc");
    assert_eq!(e.show(), "a\n|\nc");
    assert_eq!(e.mode, VimMode::Insert);
}

#[test]
fn insert_commands() {
    assert_eq!(run("a|bc", "iX<Esc>"), "a|Xbc");
    assert_eq!(run("a|bc", "aX<Esc>"), "ab|Xc");
    assert_eq!(run("ab|c", "aX<Esc>"), "abc|X");
    assert_eq!(run("  a|bc", "IX<Esc>"), "  |Xabc");
    assert_eq!(run("a|bc\nd", "AX<Esc>"), "abc|X\nd");
    assert_eq!(run("a|bc\nd", "oX<Esc>"), "abc\n|X\nd");
    assert_eq!(run("a|bc\nd", "OX<Esc>"), "|X\nabc\nd");
    assert_eq!(run("a|bc", "3iX<Esc>"), "a|Xbc");
    assert_eq!(run("a|bc", "oX<CR>Y<Esc>"), "abc\nX\n|Y");
}

#[test]
fn escape_from_insert_steps_left_except_at_line_start() {
    assert_eq!(run("|abc", "i<Esc>"), "|abc");
    assert_eq!(run("a|bc", "i<Esc>"), "|abc");
    assert_eq!(run("|", "i<Esc>"), "|");
    let mut e = Editor::new("|abc");
    e.keys("iX<Esc>");
    assert_eq!((e.show().as_str(), e.mode), ("|Xabc", VimMode::Normal));
}

#[test]
fn replace_characters() {
    assert_eq!(run("|abc", "rx"), "|xbc");
    assert_eq!(run("|abcd", "2rx"), "x|xcd");
    assert_eq!(run("|abc", "4rx"), "|abc");
    assert_eq!(run("a|bc", "3rx"), "a|bc");
    assert_eq!(run("|abc", "r<Esc>"), "|abc");
    assert_eq!(run("|abc", "r<Esc>l"), "a|bc");
    assert_eq!(run("|abc", "rÉ"), "|Ébc");
    assert_eq!(run("|\nb", "rx"), "|\nb");
}

#[test]
fn paste_charwise() {
    assert_eq!(run("|foo bar", "ywP"), "foo| foo bar");
    assert_eq!(run("|foo bar", "ywp"), "ffoo| oo bar");
    assert_eq!(run("|ab", "ylp"), "a|ab");
    assert_eq!(run("|ab", "yl3p"), "aaa|ab");
    assert_eq!(run("|ab", "ylP"), "|aab");
    assert_eq!(run("|abc", "xp"), "b|ac");
    assert_eq!(run("|a\n", "ylj"), "a\n|");
    assert_eq!(run("|", "p"), "|");
    assert_eq!(run("a|b", "ylj"), "a|b");
}

#[test]
fn paste_linewise() {
    assert_eq!(run("|a\nb", "yyp"), "a\n|a\nb");
    assert_eq!(run("a\n|b", "yyp"), "a\nb\n|b");
    assert_eq!(run("a\n|b", "yyP"), "a\n|b\nb");
    assert_eq!(run("|a\nb", "yy2p"), "a\n|a\na\nb");
    assert_eq!(run("|a\nb\nc", "2yyGp"), "a\nb\nc\n|a\nb");
    assert_eq!(run("a\n  |b\nc", "ddP"), "a\n  |b\nc");
    assert_eq!(run("|a\n  b", "jyyP"), "a\n  |b\n  b");
    assert_eq!(run("x|y", "ddp"), "\n|xy");
    assert_eq!(run("a\n|b\nc", "ddp"), "a\nc\n|b");
}

#[test]
fn delete_fills_the_register() {
    assert_eq!(run("|foo bar", "dwP"), "foo| bar");
    assert_eq!(run("a\n|b\nc", "ddkP"), "|b\na\nc");
}

#[test]
fn undo_and_redo_operator_changes() {
    assert_eq!(run("|foo bar", "dwu"), "|foo bar");
    assert_eq!(run("|foo bar", "dwdwu"), "|bar");
    assert_eq!(run("|foo bar", "dwdw2u"), "|foo bar");
    assert_eq!(run("|foo bar", "dwdwuu<C-r>"), "|bar");
    assert_eq!(run("|foo bar", "dwdwuu2<C-r>"), "|");
    assert_eq!(run("|foo bar", "dwu<C-r>"), "|bar");
    assert_eq!(run("|foo bar", "u"), "|foo bar");
    assert_eq!(run("|foo bar", "<C-r>"), "|foo bar");
    assert_eq!(run("a b|c", "xu"), "a b|c");
    assert_eq!(run("|abc", "xuix<Esc>u<C-r>"), "|xabc");
}

#[test]
fn a_new_change_clears_redo() {
    assert_eq!(run("|a b c", "dwudd<C-r>"), "|");
    assert_eq!(run("|a b c", "dwuxu<C-r>"), "| b c");
}

#[test]
fn an_insert_session_is_one_undo_step() {
    assert_eq!(run("|abc", "iXYZ<Esc>u"), "|abc");
    assert_eq!(run("|abc", "iXYZ<Esc>u<C-r>"), "XY|Zabc");
    assert_eq!(run("|foo bar", "cwXYZ<Esc>u"), "|foo bar");
    assert_eq!(run("a\n|b", "oXY<Esc>u"), "a\n|b");
    assert_eq!(run("a\n|b", "ccXY<Esc>u"), "a\n|b");
    assert_eq!(run("|abc", "iX<Esc>iY<Esc>u"), "|Xabc");
    assert_eq!(run("|abc", "i<Esc>u"), "|abc");
}

#[test]
fn undo_clamps_the_cursor() {
    assert_eq!(run("abc|d", "A<CR>xy<Esc>u"), "abc|d");
    assert_eq!(run("abc|d", "$A<CR>xy<Esc>uu"), "abc|d");
}

#[test]
fn visual_selection_includes_the_character_under_the_cursor() {
    assert_eq!(run("a|bcd", "v"), "a[|b]cd");
    assert_eq!(run("a|bcd", "vl"), "a[b|c]d");
    assert_eq!(run("a|bcd", "vh"), "[|ab]cd");
    assert_eq!(run("a|bcd", "v2l"), "a[bc|d]");
    assert_eq!(run("a|bc\nd", "vj"), "a[bc\n|d]");
    assert_eq!(run("a|bc\nd", "v$"), "a[b|c]\nd");
}

#[test]
fn visual_line_selects_whole_lines() {
    assert_eq!(run("a\nb|c\nd", "V"), "a\n[b|c\n]d");
    assert_eq!(run("a\nb|c\nd", "Vj"), "a\n[bc\n|d]");
    assert_eq!(run("a\nb|c\nd", "Vk"), "[|a\nbc\n]d");
    assert_eq!(run("a\nb|c", "V"), "a\n[b|c]");
}

#[test]
fn visual_modes_switch_and_leave() {
    let mut e = Editor::new("a|bc");
    e.keys("v");
    assert_eq!(e.mode, VimMode::Visual);
    e.keys("V");
    assert_eq!(e.mode, VimMode::VisualLine);
    e.keys("v");
    assert_eq!(e.mode, VimMode::Visual);
    e.keys("v");
    assert_eq!((e.mode, e.show().as_str()), (VimMode::Normal, "a|bc"));
    e.keys("V");
    e.keys("V");
    assert_eq!((e.mode, e.show().as_str()), (VimMode::Normal, "a|bc"));
    e.keys("vl<Esc>");
    assert_eq!((e.mode, e.show().as_str()), (VimMode::Normal, "ab|c"));
    assert_eq!(run("a|bc", "vgg"), "[|ab]c");
    assert_eq!(run("a|bc\nd", "vG"), "a[bc\n|d]");
}

#[test]
fn visual_delete_yank_and_change() {
    assert_eq!(run("a|bcd", "vld"), "a|d");
    assert_eq!(run("a|bcd", "vlx"), "a|d");
    assert_eq!(run("a|bcd", "vhd"), "|cd");
    assert_eq!(run("a|bcd", "vly"), "a|bcd");
    assert_eq!(run("a|bcd", "vhy"), "|abcd");
    assert_eq!(run("a|bcd", "vlcX<Esc>"), "a|Xd");
    assert_eq!(run("a|bcd", "vlyP"), "ab|cbcd");
    let mut e = Editor::new("a|bcd");
    e.keys("vld");
    assert_eq!(e.copied, ["bc"]);
    assert_eq!(e.mode, VimMode::Normal);
    assert_eq!(e.selection, None);
}

#[test]
fn visual_line_delete_yank_and_change() {
    assert_eq!(run("a\n|b\nc\nd", "Vd"), "a\n|c\nd");
    assert_eq!(run("a\n|b\nc\nd", "Vjd"), "a\n|d");
    assert_eq!(run("a\nb\n|c", "Vd"), "a\n|b");
    assert_eq!(run("a\nb\n|c", "Vkd"), "|a");
    assert_eq!(run("a\n|b\nc", "VyP"), "a\n|b\nb\nc");
    assert_eq!(run("a\n|b\nc", "VjyP"), "a\n|b\nc\nb\nc");
    assert_eq!(run("a\n|b\nc", "VkyP"), "|a\nb\na\nb\nc");
    assert_eq!(run("a\n|b\nc", "VcX<Esc>"), "a\n|X\nc");
    assert_eq!(run("a\n|b\nc", "VjcX<Esc>"), "a\n|X");
    let mut e = Editor::new("a\n|b\nc");
    e.keys("Vjy");
    assert_eq!(e.copied, ["b\nc\n"]);
}

#[test]
fn visual_undo_is_one_step() {
    assert_eq!(run("a|bcd", "vldu"), "ab|cd");
}

#[test]
fn counts_in_visual_mode_move_the_cursor() {
    assert_eq!(run("|abcdef", "v3l"), "[abc|d]ef");
    assert_eq!(run("|ab cd ef", "v2w"), "[ab cd |e]f");
}

#[test]
fn the_app_writing_the_mode() {
    let mut e = Editor::new("a|bc");
    e.enter(VimMode::Insert);
    assert_eq!((e.mode, e.show().as_str()), (VimMode::Insert, "a|bc"));
    e.keys("X");
    assert_eq!(e.show(), "aX|bc");
    e.enter(VimMode::Normal);
    assert_eq!((e.mode, e.show().as_str()), (VimMode::Normal, "a|Xbc"));
    e.keys("u");
    assert_eq!(e.show(), "a|bc");
    e.enter(VimMode::Visual);
    assert_eq!(e.show(), "a[|b]c");
    e.keys("l");
    assert_eq!(e.show(), "a[b|c]");
    e.enter(VimMode::VisualLine);
    assert_eq!(e.show(), "[ab|c]");
    e.enter(VimMode::Normal);
    assert_eq!((e.mode, e.selection.clone()), (VimMode::Normal, None));
    assert_eq!(e.show(), "ab|c");
}

#[test]
fn unbound_printable_keys_never_pass_in_normal_and_visual() {
    let mut e = Editor::new("a|bc");
    e.keys("Z");
    e.keys("q");
    e.keys("1");
    e.keys("<C-x>");
    e.keys("v");
    e.keys("Z");
    e.keys("<C-x>");
    assert_eq!(e.outcomes[..3], ["swallow", "swallow", "swallow"]);
    assert_eq!(e.outcomes[5], "swallow");
    assert_eq!(e.text, "abc");
}

#[test]
fn tab_and_non_editing_chords_pass() {
    let mut e = Editor::new("a|bc");
    e.keys("<Tab>");
    assert_eq!(e.outcomes, ["pass"]);
    let mut v = Editor::new("a|bc");
    v.keys("v<Tab>");
    assert_eq!(v.outcomes[1], "pass");
    let mut i = Editor::new("a|bc");
    i.keys("i<Tab><C-x>");
    assert_eq!(i.outcomes[1..], ["pass", "pass"]);
    let mut p = Editor::new("a|bc");
    p.press(KeyCode::PageDown, KeyModifiers::empty());
    assert_eq!(p.outcomes, ["pass"]);
}

#[test]
fn escape_passes_unless_something_is_pending() {
    let mut e = Editor::new("a|bc");
    e.keys("<Esc>");
    assert_eq!(e.outcomes, ["pass"]);
    e.keys("d<Esc>");
    assert_eq!(e.outcomes[1..], ["swallow", "act"]);
    assert_eq!(run("a|bc", "d<Esc>w"), "ab|c");
    assert_eq!(run("|a b", "2<Esc>w"), "a |b");
    let mut e = Editor::new("a|bc");
    e.keys("v<Esc><Esc>");
    assert_eq!(e.outcomes[1..], ["act", "pass"]);
    e.keys("i<Esc>");
    assert_eq!(e.outcomes[3], "act");
}

#[test]
fn unknown_keys_clear_what_is_pending() {
    assert_eq!(run("|foo bar", "dzw"), "foo |bar");
    assert_eq!(run("|foo bar", "d2zw"), "foo |bar");
    assert_eq!(run("|foo bar", "dcw"), "foo |bar");
    assert_eq!(run("|foo bar", "3zw"), "foo |bar");
    assert_eq!(run("|foo bar", "gzw"), "foo |bar");
    assert_eq!(run("|foo bar", "dxw"), "foo |bar");
}

#[test]
fn zero_continues_a_count() {
    assert_eq!(run("|abcdefghijklm", "10l"), "abcdefghij|klm");
    assert_eq!(run("ab|cd", "0"), "|abcd");
}

#[test]
fn empty_text_is_safe() {
    for keys in [
        "x", "dd", "dw", "D", "p", "P", "u", "<C-r>", "w", "b", "e", "$", "0", "j", "k", "G", "gg",
        "rx", "yy", "cc<Esc>", "o<Esc>", "v", "Vd", "vd",
    ] {
        let mut e = Editor::new("|");
        e.keys(keys);
        assert!(e.cursor <= e.text.len(), "{keys}");
    }
}

#[test]
fn multibyte_text_keeps_the_cursor_on_boundaries() {
    assert_eq!(run("|héllo wörld", "w"), "héllo |wörld");
    assert_eq!(run("|héllo", "$"), "héll|o");
    assert_eq!(run("|héllo", "2x"), "|llo");
    assert_eq!(run("|e\u{301}a", "l"), "e\u{301}|a");
    assert_eq!(run("|e\u{301}a", "x"), "|a");
}
