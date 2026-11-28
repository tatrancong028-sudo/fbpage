pub fn fold(input: &str) -> String {
    let mut out = String::new();
    for ch in input.to_lowercase().chars() {
        if is_combining(ch) {
            continue;
        }
        match base_char(ch) {
            Some(mapped) => out.push(mapped),
            None => out.push(' '),
        }
    }
    collapse_spaces(&out)
}

fn is_combining(ch: char) -> bool {
    ('\u{0300}'..='\u{036f}').contains(&ch)
}

fn base_char(ch: char) -> Option<char> {
    let mapped = match ch {
        'à' | 'á' | 'ạ' | 'ả' | 'ã' | 'â' | 'ầ' | 'ấ' | 'ậ' | 'ẩ' | 'ẫ' | 'ă' | 'ằ' | 'ắ' | 'ặ'
        | 'ẳ' | 'ẵ' => 'a',
        'è' | 'é' | 'ẹ' | 'ẻ' | 'ẽ' | 'ê' | 'ề' | 'ế' | 'ệ' | 'ể' | 'ễ' => 'e',
        'ì' | 'í' | 'ị' | 'ỉ' | 'ĩ' => 'i',
        'ò' | 'ó' | 'ọ' | 'ỏ' | 'õ' | 'ô' | 'ồ' | 'ố' | 'ộ' | 'ổ' | 'ỗ' | 'ơ' | 'ờ' | 'ớ' | 'ợ'
        | 'ở' | 'ỡ' => 'o',
        'ù' | 'ú' | 'ụ' | 'ủ' | 'ũ' | 'ư' | 'ừ' | 'ứ' | 'ự' | 'ử' | 'ữ' => 'u',
        'ỳ' | 'ý' | 'ỵ' | 'ỷ' | 'ỹ' => 'y',
        'đ' => 'd',
        other if other.is_ascii_alphanumeric() => other,
        _ => return None,
    };
    Some(mapped)
}

fn collapse_spaces(input: &str) -> String {
    let mut out = String::new();
    let mut pending = false;
    for ch in input.chars() {
        if ch == ' ' {
            pending = !out.is_empty();
        } else {
            if pending {
                out.push(' ');
                pending = false;
            }
            out.push(ch);
        }
    }
    out
}

pub fn contains_phrase(folded: &str, phrase: &str) -> bool {
    let text: Vec<&str> = folded.split_whitespace().collect();
    let want: Vec<&str> = phrase.split_whitespace().collect();
    if want.is_empty() || want.len() > text.len() {
        return false;
    }
    text.windows(want.len())
        .any(|window| window == want.as_slice())
}

pub fn has_phone(text: &str) -> bool {
    let chars: Vec<char> = text.chars().collect();
    let mut index = 0;
    while index < chars.len() {
        if chars[index].is_ascii_digit() || chars[index] == '+' {
            let mut digits = String::new();
            let mut cursor = index;
            while cursor < chars.len() {
                let ch = chars[cursor];
                if ch.is_ascii_digit() {
                    digits.push(ch);
                    cursor += 1;
                } else if digits.is_empty() && ch == '+' {
                    cursor += 1;
                } else if !digits.is_empty()
                    && matches!(ch, ' ' | '.' | '-' | '\u{00a0}')
                    && cursor + 1 < chars.len()
                    && chars[cursor + 1].is_ascii_digit()
                {
                    cursor += 1;
                } else {
                    break;
                }
            }
            if looks_like_phone(&digits) {
                return true;
            }
            index += 1;
        } else {
            index += 1;
        }
    }
    false
}

fn looks_like_phone(digits: &str) -> bool {
    (digits.len() == 10 && digits.starts_with('0'))
        || (digits.len() == 11 && digits.starts_with("84"))
}

pub fn has_foreign_url(text: &str) -> bool {
    let lower = text.to_lowercase();
    let markers = ["http://", "https://", "www."];
    let mut search_from = 0;
    while search_from < lower.len() {
        let Some(found) = markers
            .iter()
            .filter_map(|marker| lower[search_from..].find(marker).map(|pos| (pos, *marker)))
            .min_by_key(|(pos, _)| *pos)
        else {
            break;
        };
        let start = search_from + found.0;
        let rest = &lower[start..];
        let end = rest
            .find(|ch: char| ch.is_whitespace())
            .unwrap_or(rest.len());
        let token = rest[..end].trim_matches(|ch: char| {
            matches!(ch, ')' | '(' | ',' | '.' | ';' | '"' | '\'' | ']' | '[')
        });
        if !token.is_empty() && !is_allowed_url(token) {
            return true;
        }
        search_from = start + found.1.len();
    }
    false
}

fn is_allowed_url(token: &str) -> bool {
    let host = host_of(token);
    host == "facebook.com"
        || host == "fb.com"
        || host == "fb.me"
        || host == "fb.watch"
        || host.ends_with(".facebook.com")
        || host.ends_with(".fb.com")
}

fn host_of(token: &str) -> String {
    let without_scheme = token
        .strip_prefix("https://")
        .or_else(|| token.strip_prefix("http://"))
        .unwrap_or(token);
    let host = without_scheme.split(['/', '?', '#']).next().unwrap_or("");
    host.trim_end_matches('.').to_string()
}

pub fn mostly_non_latin(text: &str) -> bool {
    let mut latin = 0;
    let mut other = 0;
    for ch in text.chars() {
        if is_latin_letter(ch) {
            latin += 1;
        } else if ch.is_alphabetic() {
            other += 1;
        }
    }
    other >= 4 && other > latin
}

fn is_latin_letter(ch: char) -> bool {
    if ch.is_ascii_alphabetic() {
        return true;
    }
    base_char(ch.to_lowercase().next().unwrap_or(ch))
        .is_some_and(|mapped| mapped.is_ascii_alphabetic())
        && !ch.is_ascii_digit()
}

pub fn clip(input: &str, max_chars: usize) -> String {
    let mut out = String::new();
    for (index, ch) in input.chars().enumerate() {
        if index >= max_chars {
            break;
        }
        out.push(ch);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn folds_vietnamese_with_and_without_marks() {
        assert_eq!(fold("Hàng lỗi"), "hang loi");
        assert_eq!(fold("Đừng mua"), "dung mua");
        assert_eq!(fold("Ở ưu"), "o uu");
        assert_eq!(fold("a\u{0301}"), "a");
        assert_eq!(fold("NGƯỜI tốt"), "nguoi tot");
    }

    #[test]
    fn phrase_matches_whole_words() {
        assert!(contains_phrase("do ngu vl", "ngu"));
        assert!(!contains_phrase("nguoi tot", "ngu"));
        assert!(contains_phrase("cho minh ib gia nhe", "ib gia"));
    }

    #[test]
    fn phone_and_url_signals() {
        assert!(has_phone("goi 0901 234 567 nhe"));
        assert!(has_phone("+84 901.234.567"));
        assert!(!has_phone("nam 2026"));
        assert!(has_foreign_url("xem http://evil.example/a"));
        assert!(has_foreign_url("www.evil.example"));
        assert!(!has_foreign_url("https://www.facebook.com/mypage"));
        assert!(!has_foreign_url("https://m.facebook.com/story"));
    }

    #[test]
    fn detects_non_latin_text() {
        assert!(mostly_non_latin("这个产品不好"));
        assert!(!mostly_non_latin("hàng lỗi quá"));
        assert!(!mostly_non_latin("ok"));
    }
}
