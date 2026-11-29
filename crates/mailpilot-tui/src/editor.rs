//! Minimal multi-line text field for composing drafts (no external dependency).

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct TextField {
    pub lines: Vec<String>,
    pub row: usize,
    /// Cursor position in characters.
    pub col: usize,
    pub multiline: bool,
}

impl TextField {
    pub fn new(text: &str, multiline: bool) -> Self {
        let mut lines: Vec<String> = text
            .replace("\r\n", "\n")
            .split('\n')
            .map(str::to_owned)
            .collect();
        if lines.is_empty() {
            lines.push(String::new());
        }
        if !multiline {
            lines = vec![lines.join(" ")];
        }
        Self {
            row: 0,
            col: 0,
            lines,
            multiline,
        }
    }

    pub fn text(&self) -> String {
        self.lines.join("\n")
    }

    fn byte(&self, row: usize, col: usize) -> usize {
        self.lines[row]
            .char_indices()
            .nth(col)
            .map(|(i, _)| i)
            .unwrap_or(self.lines[row].len())
    }

    fn len(&self, row: usize) -> usize {
        self.lines[row].chars().count()
    }

    pub fn insert(&mut self, c: char) {
        if c.is_control() {
            return;
        }
        let b = self.byte(self.row, self.col);
        self.lines[self.row].insert(b, c);
        self.col += 1;
    }

    pub fn newline(&mut self) {
        if !self.multiline {
            return;
        }
        let b = self.byte(self.row, self.col);
        let rest = self.lines[self.row].split_off(b);
        self.row += 1;
        self.lines.insert(self.row, rest);
        self.col = 0;
    }

    pub fn backspace(&mut self) {
        if self.col > 0 {
            let start = self.byte(self.row, self.col - 1);
            let end = self.byte(self.row, self.col);
            self.lines[self.row].replace_range(start..end, "");
            self.col -= 1;
        } else if self.row > 0 {
            let cur = self.lines.remove(self.row);
            self.row -= 1;
            self.col = self.len(self.row);
            self.lines[self.row].push_str(&cur);
        }
    }

    pub fn delete(&mut self) {
        if self.col < self.len(self.row) {
            let start = self.byte(self.row, self.col);
            let end = self.byte(self.row, self.col + 1);
            self.lines[self.row].replace_range(start..end, "");
        } else if self.row + 1 < self.lines.len() {
            let next = self.lines.remove(self.row + 1);
            self.lines[self.row].push_str(&next);
        }
    }

    pub fn left(&mut self) {
        if self.col > 0 {
            self.col -= 1;
        } else if self.row > 0 {
            self.row -= 1;
            self.col = self.len(self.row);
        }
    }

    pub fn right(&mut self) {
        if self.col < self.len(self.row) {
            self.col += 1;
        } else if self.row + 1 < self.lines.len() {
            self.row += 1;
            self.col = 0;
        }
    }

    pub fn up(&mut self) {
        if self.row > 0 {
            self.row -= 1;
            self.col = self.col.min(self.len(self.row));
        }
    }

    pub fn down(&mut self) {
        if self.row + 1 < self.lines.len() {
            self.row += 1;
            self.col = self.col.min(self.len(self.row));
        }
    }

    pub fn home(&mut self) {
        self.col = 0;
    }

    pub fn end(&mut self) {
        self.col = self.len(self.row);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn editing_unicode_lines() {
        let mut f = TextField::new("Héé", true);
        f.end();
        f.insert('ü');
        f.newline();
        f.insert('x');
        assert_eq!(f.text(), "Hééü\nx");
        f.backspace();
        f.backspace();
        assert_eq!(f.text(), "Hééü");
        f.left();
        f.backspace();
        assert_eq!(f.text(), "Héü");
        f.home();
        f.delete();
        assert_eq!(f.text(), "éü");
    }

    #[test]
    fn single_line_ignores_newline_and_controls() {
        let mut f = TextField::new("a\nb", false);
        assert_eq!(f.text(), "a b");
        f.end();
        f.newline();
        f.insert('\u{1b}');
        assert_eq!(f.text(), "a b");
    }
}
