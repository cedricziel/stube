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

#[derive(Default)]
pub(crate) struct Out {
    blocks: Vec<Block>,
    used: usize,
    /// Paragraphs that are open; a text box puts one inside another.
    open: Vec<String>,
    /// Rows of the outermost table; a table inside a cell adds its words to that cell.
    rows: Vec<Vec<String>>,
    tables: usize,
}

impl Out {
    /// Counts `bytes` of JSON.
    fn spend(&mut self, bytes: usize) -> Result<(), Stop> {
        self.used += bytes;
        if self.used > MAX_OUTPUT {
            Err(Stop::Cut)
        } else {
            Ok(())
        }
    }

    pub(crate) fn start_paragraph(&mut self) {
        self.open.push(String::new());
    }

    /// Adds `text` to the open paragraph; text outside one is no text of the document.
    pub(crate) fn text(&mut self, text: &str) -> Result<(), Stop> {
        if self.open.is_empty() {
            return Ok(());
        }
        for char in text.chars() {
            // A quote, a backslash and a line break take two bytes in JSON, other signs six.
            let bytes = match char {
                '"' | '\\' | '\n' | '\t' | '\r' => 2,
                char if char.is_control() => 6,
                char => char.len_utf8(),
            };
            self.spend(bytes)?;
            if let Some(paragraph) = self.open.last_mut() {
                paragraph.push(char);
            }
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
            return Ok(());
        }
        let text = text.trim_end().to_owned();
        if self.tables > 0 {
            if let Some(cell) = self.rows.last_mut().and_then(|row| row.last_mut()) {
                if !cell.is_empty() {
                    cell.push('\n');
                }
                cell.push_str(&text);
            }
            return self.spend(2);
        }
        self.blocks.push(match role {
            Role::Paragraph => Block::Paragraph { text },
            Role::Heading(level) => Block::Heading { level, text },
            Role::Item(level) => Block::Item { level, text },
        });
        self.spend(BLOCK)
    }

    pub(crate) fn start_table(&mut self) {
        self.tables += 1;
    }

    pub(crate) fn start_row(&mut self) -> Result<(), Stop> {
        if self.tables != 1 {
            return Ok(());
        }
        self.rows.push(Vec::new());
        self.spend(3)
    }

    pub(crate) fn start_cell(&mut self) -> Result<(), Stop> {
        if self.tables != 1 {
            return Ok(());
        }
        if let Some(row) = self.rows.last_mut() {
            row.push(String::new());
        }
        self.spend(3)
    }

    pub(crate) fn end_table(&mut self) -> Result<(), Stop> {
        self.tables = self.tables.saturating_sub(1);
        if self.tables == 0 {
            self.push_table();
            self.spend(BLOCK)?;
        }
        Ok(())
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
