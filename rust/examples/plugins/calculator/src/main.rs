#![windows_subsystem = "windows"]

use lp_plugin_sdk::{PluginResult, Request, Response, run};

struct Parser<'a> {
    bytes: &'a [u8],
    pos: usize,
}

impl<'a> Parser<'a> {
    fn new(s: &'a str) -> Self {
        Self {
            bytes: s.as_bytes(),
            pos: 0,
        }
    }

    fn skip_ws(&mut self) {
        while self.pos < self.bytes.len() && self.bytes[self.pos] == b' ' {
            self.pos += 1;
        }
    }

    fn parse_expr(&mut self) -> Option<f64> {
        let mut value = self.parse_term()?;
        loop {
            self.skip_ws();
            match self.bytes.get(self.pos) {
                Some(b'+') => {
                    self.pos += 1;
                    value += self.parse_term()?;
                }
                Some(b'-') => {
                    self.pos += 1;
                    value -= self.parse_term()?;
                }
                _ => return Some(value),
            }
        }
    }

    fn parse_term(&mut self) -> Option<f64> {
        let mut value = self.parse_factor()?;
        loop {
            self.skip_ws();
            match self.bytes.get(self.pos) {
                Some(b'*') => {
                    self.pos += 1;
                    value *= self.parse_factor()?;
                }
                Some(b'/') => {
                    self.pos += 1;
                    let rhs = self.parse_factor()?;
                    if rhs == 0.0 {
                        return None;
                    }
                    value /= rhs;
                }
                _ => return Some(value),
            }
        }
    }

    fn parse_factor(&mut self) -> Option<f64> {
        self.skip_ws();
        match self.bytes.get(self.pos) {
            Some(b'+') => {
                self.pos += 1;
                self.parse_factor()
            }
            Some(b'-') => {
                self.pos += 1;
                self.parse_factor().map(|v| -v)
            }
            Some(b'(') => {
                self.pos += 1;
                let value = self.parse_expr()?;
                self.skip_ws();
                if self.bytes.get(self.pos) == Some(&b')') {
                    self.pos += 1;
                    Some(value)
                } else {
                    None
                }
            }
            Some(b) if b.is_ascii_digit() || *b == b'.' => self.parse_number(),
            _ => None,
        }
    }

    fn parse_number(&mut self) -> Option<f64> {
        let start = self.pos;
        let mut seen_digit = false;
        while let Some(b) = self.bytes.get(self.pos) {
            if b.is_ascii_digit() {
                seen_digit = true;
                self.pos += 1;
            } else if *b == b'.' {
                self.pos += 1;
            } else {
                break;
            }
        }
        if !seen_digit {
            return None;
        }
        let text = std::str::from_utf8(&self.bytes[start..self.pos]).ok()?;
        if text.matches('.').count() > 1 {
            return None;
        }
        let value: f64 = text.parse().ok()?;
        value.is_finite().then_some(value)
    }
}

fn evaluate(expression: &str) -> Option<f64> {
    let mut parser = Parser::new(expression);
    let value = parser.parse_expr()?;
    parser.skip_ws();
    if parser.pos != parser.bytes.len() || !value.is_finite() {
        return None;
    }
    Some(value)
}

fn main() {
    run(|request: Request| match request.method.as_str() {
        "search" => {
            let expression = request.query.unwrap_or_default();
            if expression.is_empty()
                || expression.len() > 120
                || !expression
                    .bytes()
                    .all(|b| b.is_ascii_digit() || matches!(b, b'.' | b' ' | b'+' | b'-' | b'*' | b'/' | b'(' | b')'))
            {
                return Response::default();
            }
            let Some(result) = evaluate(&expression) else {
                return Response::default();
            };
            let digits = request
                .settings
                .get("digits")
                .and_then(|d| d.parse::<i32>().ok())
                .map(|d| d.clamp(0, 10) as usize)
                .unwrap_or(4);
            let result = if result == 0.0 { 0.0 } else { result };
            let formatted = format!("{result:.digits$}");
            Response::results(vec![PluginResult::new(
                formatted.clone(),
                format!("{expression} · Click to copy / 点击复制"),
                "copy",
                formatted,
            )])
        }
        "execute" => match request.command.as_deref() {
            Some("copy") => match request.value {
                Some(value) => Response::clipboard(value, "Copied / 已复制"),
                None => Response::message("Type = followed by an expression / 输入 = 后跟算式"),
            },
            _ => Response::message("Type = followed by an expression / 输入 = 后跟算式"),
        },
        _ => Response::default(),
    });
}

#[cfg(test)]
mod tests {
    use super::evaluate;

    #[test]
    fn arithmetic_precedence_and_errors() {
        assert_eq!(evaluate("12 * 3"), Some(36.0));
        assert_eq!(evaluate("2 + 3 * (4 - 1)"), Some(11.0));
        assert_eq!(evaluate("10 / 4"), Some(2.5));
        assert_eq!(evaluate("1 / 0"), None);
        assert_eq!(evaluate("2..3"), None);
        assert_eq!(evaluate("abc"), None);
    }
}
