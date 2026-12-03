use crate::source::Source;

/// A location in a source file. `line` and `col` are 1-based, `len` is in characters.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Span {
    pub line: usize,
    pub col: usize,
    pub len: usize,
}

impl Span {
    pub fn new(line: usize, col: usize, len: usize) -> Self {
        Span { line, col, len }
    }

    /// Span from the start of `self` to the end of `other` (if on the same line).
    pub fn to(self, other: Span) -> Span {
        if self.line == other.line && other.col + other.len >= self.col {
            Span::new(self.line, self.col, other.col + other.len - self.col)
        } else {
            self
        }
    }
}

/// A user-facing compiler error with a source location.
#[derive(Debug, Clone)]
pub struct Diagnostic {
    pub message: String,
    pub span: Span,
    pub label: Option<String>,
    pub notes: Vec<String>,
}

impl Diagnostic {
    pub fn error(message: impl Into<String>, span: Span) -> Self {
        Diagnostic {
            message: message.into(),
            span,
            label: None,
            notes: Vec::new(),
        }
    }

    pub fn with_label(mut self, label: impl Into<String>) -> Self {
        self.label = Some(label.into());
        self
    }

    pub fn with_note(mut self, note: impl Into<String>) -> Self {
        self.notes.push(note.into());
        self
    }

    /// Renders the diagnostic with file, line, column, source line and caret.
    pub fn render(&self, source: &Source) -> String {
        let line_no = self.span.line;
        let width = line_no.to_string().len();
        let pad = " ".repeat(width);
        let text = source.line_text(line_no);

        let start = self.span.col.saturating_sub(1);
        let line_len = text.chars().count();
        let max_len = line_len.saturating_sub(start).max(1);
        let len = self.span.len.clamp(1, max_len);

        let mut out = String::new();
        out.push_str(&format!("error: {}\n", self.message));
        out.push_str(&format!(
            "{pad}--> {}:{}:{}\n",
            source.name, self.span.line, self.span.col
        ));
        out.push_str(&format!("{pad} |\n"));
        out.push_str(&format!("{line_no} | {text}\n"));
        out.push_str(&format!("{pad} | {}{}", " ".repeat(start), "^".repeat(len)));
        if let Some(label) = &self.label {
            out.push(' ');
            out.push_str(label);
        }
        out.push('\n');
        for note in &self.notes {
            out.push_str(&format!("{pad} = note: {note}\n"));
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn renders_location_source_line_and_caret() {
        let src = Source::new("main.sf", "int age = 31\nage = \"32\"\n");
        let d = Diagnostic::error("mismatched types", Span::new(2, 7, 4)).with_label("here");
        let text = d.render(&src);
        assert!(text.contains("--> main.sf:2:7"));
        assert!(text.contains("2 | age = \"32\""));
        assert!(text.contains("      ^^^^ here"));
    }
}
