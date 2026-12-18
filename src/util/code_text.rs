use crate::resources::script_engine::Language;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Place {
    Code,
    Text { quote: char, escaped: bool },
    LineComment,
    BlockComment { depth: usize },
}

struct Scanner {
    language: Language,
    place: Place,
    skip_next: bool,
}

impl Scanner {
    fn new(language: Language) -> Self {
        Self {
            language,
            place: Place::Code,
            skip_next: false,
        }
    }

    fn in_code(&self) -> bool {
        self.place == Place::Code
    }

    fn in_text(&self) -> bool {
        matches!(self.place, Place::Text { .. })
    }

    fn feed(&mut self, c: char, next: Option<char>) {
        if std::mem::take(&mut self.skip_next) {
            return;
        }
        let rhai = self.language == Language::Rhai;
        self.place = match self.place {
            Place::Code => match (c, next) {
                ('"', _) => Place::Text {
                    quote: '"',
                    escaped: false,
                },
                ('`', _) if rhai => Place::Text {
                    quote: '`',
                    escaped: false,
                },
                ('/', Some('/')) if rhai => {
                    self.skip_next = true;
                    Place::LineComment
                }
                ('/', Some('*')) if rhai => {
                    self.skip_next = true;
                    Place::BlockComment { depth: 1 }
                }
                _ => Place::Code,
            },
            Place::Text { quote, escaped } => {
                if escaped {
                    Place::Text {
                        quote,
                        escaped: false,
                    }
                } else if c == '\\' && rhai {
                    Place::Text {
                        quote,
                        escaped: true,
                    }
                } else if c == quote {
                    Place::Code
                } else {
                    Place::Text { quote, escaped }
                }
            }
            Place::LineComment if c == '\n' => Place::Code,
            Place::LineComment => Place::LineComment,
            Place::BlockComment { depth } => match (c, next) {
                ('*', Some('/')) => {
                    self.skip_next = true;
                    if depth == 1 {
                        Place::Code
                    } else {
                        Place::BlockComment { depth: depth - 1 }
                    }
                }
                ('/', Some('*')) => {
                    self.skip_next = true;
                    Place::BlockComment { depth: depth + 1 }
                }
                _ => Place::BlockComment { depth },
            },
        };
    }
}

fn is_quote(c: char) -> bool {
    matches!(c, '\u{201C}' | '\u{201D}' | '\u{FF02}')
}

fn half_width(c: char) -> Option<char> {
    match c {
        '\u{3000}' => Some(' '),
        '\u{FF01}'..='\u{FF5E}' => char::from_u32(c as u32 - 0xFEE0),
        _ => None,
    }
}

pub fn tidy_typed_code(before: &str, after: &mut String, language: Language) {
    let old: Vec<char> = before.chars().collect();
    let new: Vec<char> = after.chars().collect();
    let prefix = old.iter().zip(&new).take_while(|(a, b)| a == b).count();
    let max_suffix = old.len().min(new.len()) - prefix;
    let suffix = old
        .iter()
        .rev()
        .zip(new.iter().rev())
        .take(max_suffix)
        .take_while(|(a, b)| a == b)
        .count();
    let typed = prefix..new.len() - suffix;
    if !new[typed.clone()]
        .iter()
        .any(|c| is_quote(*c) || half_width(*c).is_some())
    {
        return;
    }

    let mut chars = new;
    let mut scanner = Scanner::new(language);
    for i in 0..chars.len() {
        if typed.contains(&i) {
            let c = chars[i];
            if is_quote(c) && (scanner.in_code() || scanner.in_text()) {
                chars[i] = '"';
            } else if scanner.in_code()
                && let Some(ascii) = half_width(c)
            {
                chars[i] = ascii;
            }
        }
        scanner.feed(chars[i], chars.get(i + 1).copied());
    }
    *after = chars.into_iter().collect();
}

pub fn first_non_ascii_outside_text(code: &str, language: Language) -> Option<(usize, char)> {
    let chars: Vec<char> = code.chars().collect();
    let mut scanner = Scanner::new(language);
    let mut line = 1;
    for (i, &c) in chars.iter().enumerate() {
        if scanner.in_code() && !scanner.skip_next && !c.is_ascii() {
            return Some((line, c));
        }
        if c == '\n' {
            line += 1;
        }
        scanner.feed(c, chars.get(i + 1).copied());
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    fn typed(before: &str, after: &str, language: Language) -> String {
        let mut text = after.to_string();
        tidy_typed_code(before, &mut text, language);
        text
    }

    fn keystone(before: &str, after: &str) -> String {
        typed(before, after, Language::Keystone)
    }

    #[test]
    fn full_width_code_becomes_ascii() {
        assert_eq!(keystone("", "ｍｏｖｅ　ｕｐ"), "move up");
        assert_eq!(keystone("x = 1", "x = 1＋２"), "x = 1+2");
        assert_eq!(keystone("", "（）＜＞＝！～"), "()<>=!~");
    }

    #[test]
    fn text_keeps_what_was_typed() {
        assert_eq!(
            keystone("print \"\"", "print \"ＡＢ　ねこ\""),
            "print \"ＡＢ　ねこ\""
        );
        assert_eq!(keystone("", "print \"ＡＢ\" ＋ １"), "print \"ＡＢ\" + 1");
    }

    #[test]
    fn curly_quotes_open_and_close_text() {
        assert_eq!(keystone("", "print “ねこ”"), "print \"ねこ\"");
        assert_eq!(keystone("", "print ＂ＡＢ＂"), "print \"ＡＢ\"");
        assert_eq!(keystone("print \"ねこ", "print \"ねこ”"), "print \"ねこ\"");
    }

    #[test]
    fn only_the_typed_part_changes() {
        let before = "print \"ＡＢ\"";
        assert_eq!(keystone(before, "\"print \"ＡＢ\""), "\"print \"ＡＢ\"");
        assert_eq!(keystone(before, "x　print \"ＡＢ\""), "x print \"ＡＢ\"");
    }

    #[test]
    fn japanese_characters_are_left_for_the_error_message() {
        assert_eq!(keystone("", "ねこ = 1"), "ねこ = 1");
        assert_eq!(keystone("", "print 「a」、"), "print 「a」、");
    }

    #[test]
    fn rhai_comments_keep_what_was_typed() {
        let rhai = |before, after| typed(before, after, Language::Rhai);

        assert_eq!(
            rhai("", "// ＡＢ　“ねこ”\nｍｏｖｅ();"),
            "// ＡＢ　“ねこ”\nmove();"
        );
        assert_eq!(rhai("", "/* ＡＢ /* “ */ */ ｘ"), "/* ＡＢ /* “ */ */ x");
        assert_eq!(rhai("", "print(\"\\\"ＡＢ\");"), "print(\"\\\"ＡＢ\");");
        assert_eq!(rhai("", "print(“ねこ”)；"), "print(\"ねこ\");");
    }

    #[test]
    fn the_first_character_outside_text_is_found_with_its_line() {
        let keystone = |code| first_non_ascii_outside_text(code, Language::Keystone);
        let rhai = |code| first_non_ascii_outside_text(code, Language::Rhai);

        assert_eq!(keystone("print \"ねこ\""), None);
        assert_eq!(keystone("print 1\nねこ = 1"), Some((2, 'ね')));
        assert_eq!(keystone("// ねこ"), Some((1, 'ね')));
        assert_eq!(rhai("// ねこ\n/* いぬ\n */ print(\"とり\");"), None);
        assert_eq!(rhai("let x = 1;\nmove\u{3000}();"), Some((2, '\u{3000}')));
        assert_eq!(rhai("print(\"a\\\"ね\") ね"), Some((1, 'ね')));
    }
}
