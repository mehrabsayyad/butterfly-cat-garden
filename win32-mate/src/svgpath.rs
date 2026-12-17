//! A small SVG path-data parser, producing `tiny_skia` paths.
//!
//! Only the commands the garden art uses are supported: move, line, cubic,
//! quadratic, smooth variants, horizontal/vertical lines and close, in both
//! absolute and relative form. Arcs (A/a) are not used by the art and are
//! rejected rather than silently misinterpreted.

use tiny_skia::{Path, PathBuilder};

struct Scanner<'a> {
    bytes: &'a [u8],
    pos: usize,
}

impl<'a> Scanner<'a> {
    fn new(s: &'a str) -> Self {
        Self { bytes: s.as_bytes(), pos: 0 }
    }

    fn skip_separators(&mut self) {
        while self.pos < self.bytes.len() {
            let c = self.bytes[self.pos];
            if c.is_ascii_whitespace() || c == b',' {
                self.pos += 1;
            } else {
                break;
            }
        }
    }

    fn peek_command(&mut self) -> Option<u8> {
        self.skip_separators();
        let c = *self.bytes.get(self.pos)?;
        if c.is_ascii_alphabetic() {
            Some(c)
        } else {
            None
        }
    }

    fn take_command(&mut self) -> Option<u8> {
        let c = self.peek_command()?;
        self.pos += 1;
        Some(c)
    }

    fn at_number(&mut self) -> bool {
        self.skip_separators();
        match self.bytes.get(self.pos) {
            Some(c) => *c == b'-' || *c == b'+' || *c == b'.' || c.is_ascii_digit(),
            None => false,
        }
    }

    fn number(&mut self) -> Option<f32> {
        self.skip_separators();
        let start = self.pos;
        if matches!(self.bytes.get(self.pos), Some(&b'-') | Some(&b'+')) {
            self.pos += 1;
        }
        let mut seen_digit = false;
        while let Some(&c) = self.bytes.get(self.pos) {
            if c.is_ascii_digit() {
                seen_digit = true;
                self.pos += 1;
            } else {
                break;
            }
        }
        if self.bytes.get(self.pos) == Some(&b'.') {
            self.pos += 1;
            while let Some(&c) = self.bytes.get(self.pos) {
                if c.is_ascii_digit() {
                    seen_digit = true;
                    self.pos += 1;
                } else {
                    break;
                }
            }
        }
        if !seen_digit {
            self.pos = start;
            return None;
        }
        // exponent form, e.g. 1e-3
        if matches!(self.bytes.get(self.pos), Some(&b'e') | Some(&b'E')) {
            let save = self.pos;
            self.pos += 1;
            if matches!(self.bytes.get(self.pos), Some(&b'-') | Some(&b'+')) {
                self.pos += 1;
            }
            if let Some(&c) = self.bytes.get(self.pos) {
                if c.is_ascii_digit() {
                    while let Some(&c) = self.bytes.get(self.pos) {
                        if !c.is_ascii_digit() {
                            break;
                        }
                        self.pos += 1;
                    }
                }
            } else {
                self.pos = save;
            }
        }
        std::str::from_utf8(&self.bytes[start..self.pos])
            .ok()
            .and_then(|t| t.parse::<f32>().ok())
    }
}

/// Parse SVG path data into a tiny-skia path.
pub fn parse(d: &str) -> Option<Path> {
    let mut sc = Scanner::new(d);
    let mut pb = PathBuilder::new();

    // Current point and the start of the current subpath.
    let mut cur = (0.0f32, 0.0f32);
    let mut start = (0.0f32, 0.0f32);
    // Last control point, for the smooth variants.
    let mut last_cubic: Option<(f32, f32)> = None;
    let mut last_quad: Option<(f32, f32)> = None;

    let mut command: Option<u8> = None;

    loop {
        // A new command letter, or a repeat of the previous one. A repeat of a
        // move becomes a line, as the SVG spec requires.
        if let Some(c) = sc.take_command() {
            command = Some(c);
        } else if !sc.at_number() {
            break;
        } else if let Some(c) = command {
            if c == b'M' {
                command = Some(b'L');
            } else if c == b'm' {
                command = Some(b'l');
            }
        } else {
            return None;
        }

        let cmd = command?;
        let rel = cmd.is_ascii_lowercase();
        let cx = if rel { cur.0 } else { 0.0 };
        let cy = if rel { cur.1 } else { 0.0 };

        match cmd.to_ascii_uppercase() {
            b'M' => {
                let x = sc.number()? + cx;
                let y = sc.number()? + cy;
                cur = (x, y);
                start = (x, y);
                pb.move_to(x, y);
                last_cubic = None;
                last_quad = None;
            }
            b'L' => {
                let x = sc.number()? + cx;
                let y = sc.number()? + cy;
                cur = (x, y);
                pb.line_to(x, y);
                last_cubic = None;
                last_quad = None;
            }
            b'H' => {
                let x = sc.number()? + cx;
                cur = (x, cur.1);
                pb.line_to(cur.0, cur.1);
                last_cubic = None;
                last_quad = None;
            }
            b'V' => {
                let y = sc.number()? + cy;
                cur = (cur.0, y);
                pb.line_to(cur.0, cur.1);
                last_cubic = None;
                last_quad = None;
            }
            b'C' => {
                let x1 = sc.number()? + cx;
                let y1 = sc.number()? + cy;
                let x2 = sc.number()? + cx;
                let y2 = sc.number()? + cy;
                let x = sc.number()? + cx;
                let y = sc.number()? + cy;
                pb.cubic_to(x1, y1, x2, y2, x, y);
                cur = (x, y);
                last_cubic = Some((x2, y2));
                last_quad = None;
            }
            b'S' => {
                let (x1, y1) = match last_cubic {
                    Some((px, py)) => (2.0 * cur.0 - px, 2.0 * cur.1 - py),
                    None => cur,
                };
                let x2 = sc.number()? + cx;
                let y2 = sc.number()? + cy;
                let x = sc.number()? + cx;
                let y = sc.number()? + cy;
                pb.cubic_to(x1, y1, x2, y2, x, y);
                cur = (x, y);
                last_cubic = Some((x2, y2));
                last_quad = None;
            }
            b'Q' => {
                let x1 = sc.number()? + cx;
                let y1 = sc.number()? + cy;
                let x = sc.number()? + cx;
                let y = sc.number()? + cy;
                pb.quad_to(x1, y1, x, y);
                cur = (x, y);
                last_quad = Some((x1, y1));
                last_cubic = None;
            }
            b'T' => {
                let (x1, y1) = match last_quad {
                    Some((px, py)) => (2.0 * cur.0 - px, 2.0 * cur.1 - py),
                    None => cur,
                };
                let x = sc.number()? + cx;
                let y = sc.number()? + cy;
                pb.quad_to(x1, y1, x, y);
                cur = (x, y);
                last_quad = Some((x1, y1));
                last_cubic = None;
            }
            b'Z' => {
                pb.close();
                cur = start;
                last_cubic = None;
                last_quad = None;
            }
            _ => return None,
        }
    }

    pb.finish()
}
