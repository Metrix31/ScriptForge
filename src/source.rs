use std::fs;
use std::io;
use std::path::Path;

/// A loaded source file: its display name and its text.
#[derive(Debug, Clone)]
pub struct Source {
    pub name: String,
    pub text: String,
}

impl Source {
    pub fn new(name: impl Into<String>, text: impl Into<String>) -> Self {
        Source {
            name: name.into(),
            text: text.into(),
        }
    }

    pub fn load(path: &Path) -> io::Result<Self> {
        let text = fs::read_to_string(path)?;
        Ok(Source::new(path.display().to_string(), text))
    }

    /// Returns the text of a 1-based line number (without line ending).
    pub fn line_text(&self, line: usize) -> &str {
        self.text
            .split('\n')
            .nth(line.saturating_sub(1))
            .map(|l| l.strip_suffix('\r').unwrap_or(l))
            .unwrap_or("")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn line_text_is_one_based_and_strips_cr() {
        let s = Source::new("t.sf", "a\r\nbb\nccc");
        assert_eq!(s.line_text(1), "a");
        assert_eq!(s.line_text(2), "bb");
        assert_eq!(s.line_text(3), "ccc");
        assert_eq!(s.line_text(9), "");
    }
}
