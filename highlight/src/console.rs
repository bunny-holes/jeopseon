//! Ported from Rouge 5.1.0 (`lib/rouge/lexers/console.rb`, `irb.rb`; MIT, Copyright (c) 2012 Jeanine Adkisson): code as
//! a terminal shows it.

use super::interpret::{Lexer, Out, Stop};
use super::{Class, strip};

/// Commands after a prompt, and what they say.
pub(crate) struct Console {
    language: Lexer,
    /// `None` for output that is not colored.
    output: Option<Lexer>,
    irb: bool,
    out: Out,
}

impl Console {
    pub(crate) fn new(tag: Class, out: &Out) -> Result<Self, Stop> {
        let irb = tag == "irb";
        Ok(Self {
            language: Lexer::new(if irb { "ruby" } else { "shell" }, out)?,
            output: irb.then(|| Lexer::new("irb_output", out)).transpose()?,
            irb,
            out: out.clone(),
        })
    }

    pub(crate) fn lex(&self, code: &str) -> Result<(), Stop> {
        self.language.reset()?;
        self.reset_output()?;
        for line in code.split_inclusive('\n') {
            self.line(line)?;
        }
        Ok(())
    }

    fn emit(&self, token: Class, text: &str) {
        self.out.borrow_mut().push(token, text);
    }

    fn reset_output(&self) -> Result<(), Stop> {
        self.output.as_ref().map_or(Ok(()), Lexer::reset)
    }

    fn line(&self, line: &str) -> Result<(), Stop> {
        let space = |c: char| matches!(c, '\t' | '\n' | '\x0b' | '\x0c' | '\r' | ' ');
        let bare = line.trim_matches(space);
        let inner = bare
            .strip_prefix('<')
            .and_then(|bare| bare.strip_suffix('>'))
            .unwrap_or(bare);
        if !inner.is_empty() && inner.bytes().all(|byte| byte == b'.') {
            self.reset_output()?;
            self.language.reset()?;
            self.emit("c", line);
            return Ok(());
        }
        if let Some(end) = self.prompt(line) {
            self.reset_output()?;
            let (prompt, rest) = line.split_at(end);
            self.emit("gp", prompt);
            let command = rest.trim_start_matches(space);
            self.emit("w", &rest[..rest.len() - command.len()]);
            return self.language.continue_lex(command);
        }
        if self.irb && strip(line).starts_with('#') {
            self.reset_output()?;
            self.language.reset()?;
            self.emit("c", line);
            return Ok(());
        }
        self.language.reset()?;
        if let Some(output) = &self.output {
            return output.continue_lex(line);
        }
        self.emit("go", line);
        Ok(())
    }

    /// Where the prompt of a line ends.
    fn prompt(&self, line: &str) -> Option<usize> {
        if !self.irb {
            return line.find(['$', '#', '>', ';']).map(|at| at + 1);
        }
        let line = line.split('\n').next().unwrap_or_default();
        // The first place where either ends: `irb` or `pry` and then a sign, or two signs.
        let bytes = line.as_bytes();
        (0..bytes.len()).find_map(|at| {
            let rest = &line.get(at..)?;
            if rest.starts_with("irb") || rest.starts_with("pry") {
                return rest[3..].find(['>', '"', '*']).map(|end| at + 3 + end + 1);
            }
            let two = matches!(bytes[at], b'>' | b'"' | b'*') && bytes.get(at + 1) == Some(&b'>');
            two.then_some(at + 2)
        })
    }
}
