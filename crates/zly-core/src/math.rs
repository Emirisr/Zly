//! Zero-allocation-friendly recursive-descent math evaluator for Spotlight.
//! Supports `+`, `-`, `*`, `/`, `%`, `^`, parentheses, `sqrt(...)`, `sin`, `cos`, `abs`, `pi`, `e`.

/// Evaluates `input` if it looks like a real math expression (must contain an operator or function).
/// Returns formatted clean output string (e.g. `"36,864"` or `"177.7778"`).
pub fn eval_math(input: &str) -> Option<(f64, String)> {
    let trimmed = input.trim();
    if trimmed.len() < 2 {
        return None;
    }
    // Must contain at least one math operator or parenthesis so plain numbers/filenames don't trigger.
    let has_op = trimmed
        .bytes()
        .any(|b| matches!(b, b'+' | b'-' | b'*' | b'/' | b'^' | b'%' | b'('));
    if !has_op {
        return None;
    }

    let mut p = Parser {
        src: trimmed.as_bytes(),
        pos: 0,
    };
    let val = p.parse_expr()?;
    p.skip_ws();
    if p.pos != p.src.len() || !val.is_finite() {
        return None;
    }

    let formatted = format_number(val);
    Some((val, formatted))
}

fn format_number(v: f64) -> String {
    if (v - v.round()).abs() < 1e-9 && v.abs() < 1e15 {
        let n = v.round() as i64;
        let neg = n < 0;
        let digits = n.unsigned_abs().to_string();
        let mut out = String::with_capacity(digits.len() + digits.len() / 3 + 1);
        if neg {
            out.push('-');
        }
        for (i, ch) in digits.chars().enumerate() {
            if i > 0 && (digits.len() - i) % 3 == 0 {
                out.push(',');
            }
            out.push(ch);
        }
        out
    } else {
        let s = format!("{v:.6}");
        s.trim_end_matches('0').trim_end_matches('.').to_owned()
    }
}

struct Parser<'a> {
    src: &'a [u8],
    pos: usize,
}

impl<'a> Parser<'a> {
    fn skip_ws(&mut self) {
        while self.pos < self.src.len() && self.src[self.pos].is_ascii_whitespace() {
            self.pos += 1;
        }
    }

    fn peek(&mut self) -> Option<u8> {
        self.skip_ws();
        self.src.get(self.pos).copied()
    }

    fn parse_expr(&mut self) -> Option<f64> {
        let mut left = self.parse_term()?;
        loop {
            match self.peek() {
                Some(b'+') => {
                    self.pos += 1;
                    left += self.parse_term()?;
                }
                Some(b'-') => {
                    self.pos += 1;
                    left -= self.parse_term()?;
                }
                _ => break,
            }
        }
        Some(left)
    }

    fn parse_term(&mut self) -> Option<f64> {
        let mut left = self.parse_power()?;
        loop {
            match self.peek() {
                Some(b'*') => {
                    self.pos += 1;
                    left *= self.parse_power()?;
                }
                Some(b'/') => {
                    self.pos += 1;
                    let r = self.parse_power()?;
                    if r == 0.0 {
                        return None;
                    }
                    left /= r;
                }
                Some(b'%') => {
                    self.pos += 1;
                    let r = self.parse_power()?;
                    if r == 0.0 {
                        return None;
                    }
                    left %= r;
                }
                _ => break,
            }
        }
        Some(left)
    }

    fn parse_power(&mut self) -> Option<f64> {
        let base = self.parse_unary()?;
        if self.peek() == Some(b'^') {
            self.pos += 1;
            let exp = self.parse_power()?;
            Some(base.powf(exp))
        } else {
            Some(base)
        }
    }

    fn parse_unary(&mut self) -> Option<f64> {
        match self.peek() {
            Some(b'+') => {
                self.pos += 1;
                self.parse_unary()
            }
            Some(b'-') => {
                self.pos += 1;
                Some(-self.parse_unary()?)
            }
            _ => self.parse_primary(),
        }
    }

    fn parse_primary(&mut self) -> Option<f64> {
        match self.peek()? {
            b'(' => {
                self.pos += 1;
                let v = self.parse_expr()?;
                if self.peek() != Some(b')') {
                    return None;
                }
                self.pos += 1;
                Some(v)
            }
            b'0'..=b'9' | b'.' => {
                let start = self.pos;
                let mut seen_dot = false;
                while self.pos < self.src.len() {
                    let b = self.src[self.pos];
                    if b.is_ascii_digit() {
                        self.pos += 1;
                    } else if b == b'.' && !seen_dot {
                        seen_dot = true;
                        self.pos += 1;
                    } else {
                        break;
                    }
                }
                let s = std::str::from_utf8(&self.src[start..self.pos]).ok()?;
                s.parse::<f64>().ok()
            }
            b'a'..=b'z' | b'A'..=b'Z' => {
                let start = self.pos;
                while self.pos < self.src.len() && self.src[self.pos].is_ascii_alphabetic() {
                    self.pos += 1;
                }
                let ident = std::str::from_utf8(&self.src[start..self.pos])
                    .ok()?
                    .to_ascii_lowercase();
                match ident.as_str() {
                    "pi" => Some(std::f64::consts::PI),
                    "e" => Some(std::f64::consts::E),
                    "sqrt" | "abs" | "sin" | "cos" | "ln" | "log" => {
                        if self.peek() != Some(b'(') {
                            return None;
                        }
                        self.pos += 1;
                        let arg = self.parse_expr()?;
                        if self.peek() != Some(b')') {
                            return None;
                        }
                        self.pos += 1;
                        match ident.as_str() {
                            "sqrt" => (arg >= 0.0).then(|| arg.sqrt()),
                            "abs" => Some(arg.abs()),
                            "sin" => Some(arg.sin()),
                            "cos" => Some(arg.cos()),
                            "ln" => (arg > 0.0).then(|| arg.ln()),
                            "log" => (arg > 0.0).then(|| arg.log10()),
                            _ => None,
                        }
                    }
                    _ => None,
                }
            }
            _ => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn evaluates_common_expressions() {
        assert_eq!(eval_math("256 * 144").unwrap().1, "36,864");
        assert_eq!(eval_math("2^16").unwrap().1, "65,536");
        assert_eq!(eval_math("sqrt(144) + 8").unwrap().1, "20");
        assert!(eval_math("zly-core").is_none());
        assert!(eval_math("12345").is_none());
    }
}
