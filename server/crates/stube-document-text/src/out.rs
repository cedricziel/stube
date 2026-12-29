//! Collects blocks up to [`MAX_OUTPUT`].

use crate::{Block, Document, MAX_OUTPUT, Stop};

/// What a paragraph is, once it ends.
#[derive(Debug, Clone, Copy, Default)]
pub(crate) enum Role {
    #[default]
    Paragraph,
    Heading(u8),
    Item(u8),
}

/// A block's own JSON beside its text, rounded up.
const BLOCK: usize = 48;
/// The document's own JSON beside its blocks, rounded up.
const FRAME: usize = 48;
/// The quotes and the comma of a cell, or the brackets and the comma of a row.
const CELL: usize = 3;

#[derive(Default)]
pub(crate) struct Out {
    blocks: Vec<Block>,
    used: usize,
    /// Paragraphs that are open; a text box puts one inside another.
    open: Vec<String>,
    /// Rows of the outermost table; a table inside a cell adds its words to that cell.
    rows: Vec<Vec<String>>,
    tables: usize,
    /// The table is a sheet: what is empty at the end of a row or of the sheet is not there.
    sheet: bool,
    /// Empty cells of a sheet before the next one, paid for once there is a next one.
    blanks: usize,
}

impl Out {
    /// Counts `bytes` of JSON.
    fn spend(&mut self, bytes: usize) -> Result<(), Stop> {
        self.used += bytes;
        if self.used > MAX_OUTPUT - FRAME {
            Err(Stop::Cut)
        } else {
            Ok(())
        }
    }

    /// Opens a paragraph; its block is paid for now, so that it always fits when it ends.
    pub(crate) fn start_paragraph(&mut self) -> Result<(), Stop> {
        self.spend(BLOCK)?;
        self.open.push(String::new());
        Ok(())
    }

    /// Adds `text` to the open paragraph; text outside one is no text of the document.
    pub(crate) fn text(&mut self, text: &str) -> Result<(), Stop> {
        if self.open.is_empty() {
            return Ok(());
        }
        for char in text.chars() {
            self.spend(bytes(char))?;
            if let Some(paragraph) = self.open.last_mut() {
                paragraph.push(char);
            }
        }
        Ok(())
    }

    /// Adds `count` spaces, or as many as fit, to the open paragraph.
    pub(crate) fn spaces(&mut self, count: usize) -> Result<(), Stop> {
        if self.open.is_empty() {
            return Ok(());
        }
        for _ in 0..count {
            self.text(" ")?;
        }
        Ok(())
    }

    /// Adds a space unless the paragraph has none to add it to or ends in one (ODF).
    pub(crate) fn space(&mut self) -> Result<(), Stop> {
        let wanted = self
            .open
            .last()
            .is_some_and(|text| !text.is_empty() && !text.ends_with(char::is_whitespace));
        if wanted { self.text(" ") } else { Ok(()) }
    }

    pub(crate) fn end_paragraph(&mut self, role: Role) -> Result<(), Stop> {
        let text = self.open.pop().unwrap_or_default();
        if text.trim().is_empty() {
            self.used = self.used.saturating_sub(BLOCK);
            return Ok(());
        }
        let text = text.trim_end().to_owned();
        if self.tables > 0 {
            self.fill()?;
            if let Some(cell) = self.rows.last_mut().and_then(|row| row.last_mut()) {
                if !cell.is_empty() {
                    cell.push('\n');
                }
                cell.push_str(&text);
            }
            self.used = self.used.saturating_sub(BLOCK);
            return self.spend(2);
        }
        self.blocks.push(match role {
            Role::Paragraph => Block::Paragraph { text },
            Role::Heading(level) => Block::Heading { level, text },
            Role::Item(level) => Block::Item { level, text },
        });
        Ok(())
    }

    pub(crate) fn start_table(&mut self) -> Result<(), Stop> {
        if self.tables == 0 {
            self.spend(BLOCK)?;
        }
        self.tables += 1;
        Ok(())
    }

    /// Opens a table that is a sheet.
    pub(crate) fn start_sheet(&mut self) -> Result<(), Stop> {
        self.sheet = true;
        self.start_table()
    }

    /// Adds a paragraph of its own.
    pub(crate) fn line(&mut self, text: &str, role: Role) -> Result<(), Stop> {
        self.start_paragraph()?;
        self.text(text)?;
        self.end_paragraph(role)
    }

    /// Leaves the cells of a sheet's row empty up to `column`; a column that is behind the last
    /// cell is no place to go to.
    pub(crate) fn go_to(&mut self, column: usize) {
        let there = self.rows.last().map_or(0, Vec::len);
        self.blanks = self.blanks.max(column.saturating_sub(there));
    }

    /// Puts the empty cells before the open one, now that it holds something.
    fn fill(&mut self) -> Result<(), Stop> {
        if self.blanks == 0 {
            return Ok(());
        }
        let Some(cell) = self.rows.last_mut().and_then(Vec::pop) else {
            return Ok(());
        };
        for _ in 0..std::mem::take(&mut self.blanks) {
            self.spend(CELL)?;
            if let Some(row) = self.rows.last_mut() {
                row.push(String::new());
            }
        }
        if let Some(row) = self.rows.last_mut() {
            row.push(cell);
        }
        Ok(())
    }

    pub(crate) fn start_row(&mut self) -> Result<(), Stop> {
        if self.tables != 1 {
            return Ok(());
        }
        self.spend(CELL)?;
        self.rows.push(Vec::new());
        Ok(())
    }

    pub(crate) fn start_cell(&mut self) -> Result<(), Stop> {
        if self.tables != 1 {
            return Ok(());
        }
        self.spend(CELL)?;
        if let Some(row) = self.rows.last_mut() {
            row.push(String::new());
        }
        Ok(())
    }

    /// Makes the last cell `times` cells.
    pub(crate) fn repeat_cell(&mut self, times: usize) -> Result<(), Stop> {
        let last = self.rows.last().and_then(|row| row.last());
        let Some(cell) = last.filter(|_| self.tables == 1).cloned() else {
            return Ok(());
        };
        if self.sheet && cell.is_empty() {
            if let Some(row) = self.rows.last_mut() {
                row.pop();
            }
            self.used = self.used.saturating_sub(CELL);
            self.blanks = self.blanks.saturating_add(times);
            return Ok(());
        }
        for _ in 1..times {
            self.spend(cost(&cell))?;
            if let Some(row) = self.rows.last_mut() {
                row.push(cell.clone());
            }
        }
        Ok(())
    }

    /// Makes the last row `times` rows.
    pub(crate) fn repeat_row(&mut self, times: usize) -> Result<(), Stop> {
        let Some(row) = self.rows.last().filter(|_| self.tables == 1).cloned() else {
            return Ok(());
        };
        self.blanks = 0;
        if self.sheet && row.is_empty() {
            self.rows.pop();
            self.used = self.used.saturating_sub(CELL);
            return Ok(());
        }
        for _ in 1..times {
            self.spend(CELL + row.iter().map(|cell| cost(cell)).sum::<usize>())?;
            self.rows.push(row.clone());
        }
        Ok(())
    }

    pub(crate) fn end_table(&mut self) {
        self.tables = self.tables.saturating_sub(1);
        if self.tables == 0 {
            self.sheet = false;
            self.push_table();
        }
    }

    fn push_table(&mut self) {
        let rows = std::mem::take(&mut self.rows);
        if rows.iter().flatten().any(|cell| !cell.is_empty()) {
            self.blocks.push(Block::Table { rows });
        }
    }

    /// The document; one that was cut keeps what its open paragraph and table held.
    pub(crate) fn finish(mut self, truncated: bool) -> Document {
        while !self.open.is_empty() {
            // The limit is reached already.
            let _ = self.end_paragraph(Role::Paragraph);
        }
        self.push_table();
        Document {
            blocks: self.blocks,
            truncated,
        }
    }
}

/// What `char` takes in JSON: a quote, a backslash and a line break two bytes, other signs six.
fn bytes(char: char) -> usize {
    match char {
        '"' | '\\' | '\n' | '\t' | '\r' => 2,
        char if char.is_control() => 6,
        char => char.len_utf8(),
    }
}

/// What a cell takes in JSON.
fn cost(cell: &str) -> usize {
    CELL + cell.chars().map(bytes).sum::<usize>()
}
