//! Maven 3.8 version ordering and restrictions as used by NeoForge.
//! https://maven.apache.org/pom.html#version-order-specification
use std::cmp::Ordering::{self, Equal, Greater, Less};

#[derive(PartialEq, Eq)]
enum Item<'a> {
    Qualifier(u8, &'a str),
    Group(Vec<Item<'a>>),
    Number(&'a str),
}

const RELEASE: Item<'static> = Item::Qualifier(5, "");

fn token(value: &str, digit: bool, followed_by_digit: bool) -> Item<'_> {
    if digit || value.is_empty() {
        return Item::Number(value.trim_start_matches('0'));
    }
    let rank = match value {
        "alpha" => 0,
        "a" if followed_by_digit => 0,
        "beta" => 1,
        "b" if followed_by_digit => 1,
        "milestone" => 2,
        "m" if followed_by_digit => 2,
        "rc" | "cr" => 3,
        "snapshot" => 4,
        "ga" | "final" | "release" => 5,
        "sp" => 6,
        _ => return Item::Qualifier(7, value),
    };
    Item::Qualifier(rank, "")
}

fn parse(version: &str) -> Item<'_> {
    let mut groups = vec![Vec::new()];
    let mut start = 0;
    let mut numeric = false;
    for (index, byte) in version.bytes().enumerate() {
        if matches!(byte, b'.' | b'-') {
            groups
                .last_mut()
                .unwrap()
                .push(token(&version[start..index], numeric, false));
            start = index + 1;
            if byte == b'-' {
                groups.push(Vec::new());
            }
        } else {
            let digit = byte.is_ascii_digit();
            if digit != numeric && index > start {
                groups
                    .last_mut()
                    .unwrap()
                    .push(token(&version[start..index], numeric, digit));
                groups.push(Vec::new());
                start = index;
            }
            numeric = digit;
        }
    }
    if start < version.len() {
        groups
            .last_mut()
            .unwrap()
            .push(token(&version[start..], numeric, false));
    }
    let mut nested = None;
    for mut group in groups.into_iter().rev() {
        if let Some(item) = nested {
            group.push(item);
        }
        for index in (0..group.len()).rev() {
            match &group[index] {
                Item::Number("") => {
                    group.remove(index);
                }
                item if *item == RELEASE => {
                    group.remove(index);
                }
                Item::Group(inner) if inner.is_empty() => {
                    group.remove(index);
                }
                Item::Group(_) => {}
                _ => break,
            }
        }
        nested = Some(Item::Group(group));
    }
    nested.unwrap()
}

impl Item<'_> {
    fn cmp_missing(&self) -> Ordering {
        match self {
            Self::Number(value) => (!value.is_empty()).cmp(&false),
            Self::Qualifier(rank, _) => rank.cmp(&5),
            Self::Group(items) => items
                .iter()
                .map(Self::cmp_missing)
                .find(|ord| *ord != Equal)
                .unwrap_or(Equal),
        }
    }

    fn compare(&self, other: &Self) -> Ordering {
        use Item::*;
        match (self, other) {
            (Number(a), Number(b)) => a.len().cmp(&b.len()).then_with(|| a.cmp(b)),
            (Qualifier(a, text_a), Qualifier(b, text_b)) => (a, text_a).cmp(&(b, text_b)),
            (Group(a), Group(b)) => (0..a.len().max(b.len()))
                .map(|index| match (a.get(index), b.get(index)) {
                    (Some(left), Some(right)) => left.compare(right),
                    (Some(left), None) => left.cmp_missing(),
                    (None, Some(right)) => right.cmp_missing().reverse(),
                    (None, None) => Equal,
                })
                .find(|ord| *ord != Equal)
                .unwrap_or(Equal),
            (Number(_), _) | (Group(_), Qualifier(..)) => Greater,
            _ => Less,
        }
    }
}

fn valid_version(value: &str) -> bool {
    !value.is_empty()
        && value.len() <= 256
        && value
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'-' | b'+' | b'_' | b'*'))
}

pub fn matches(actual: &str, range: &str) -> Option<bool> {
    if !range.starts_with(['[', '(']) {
        // Maven interprets a bare version as a recommendation with no bounds.
        return valid_version(range.strip_prefix('=').unwrap_or(range)).then_some(true);
    }
    if !valid_version(actual) {
        return None;
    }
    let actual = actual.to_ascii_lowercase();
    let actual = parse(&actual);
    let mut remaining = range;
    let mut matched = false;
    while !remaining.is_empty() {
        if !remaining.starts_with(['[', '(']) {
            return None;
        }
        let end = remaining.find([']', ')'])?;
        let body = &remaining[1..end];
        let lower_inclusive = remaining.starts_with('[');
        let upper_inclusive = remaining.as_bytes()[end] == b']';
        let compare = |bound: &str| {
            let bound = bound.trim();
            valid_version(bound).then(|| actual.compare(&parse(&bound.to_ascii_lowercase())))
        };
        let within = if let Some((lower, upper)) = body.split_once(',') {
            let lower_ok = if lower.trim().is_empty() {
                true
            } else {
                let order = compare(lower)?;
                order.is_gt() || lower_inclusive && order.is_eq()
            };
            let upper_ok = if upper.trim().is_empty() {
                true
            } else {
                let order = compare(upper)?;
                order.is_lt() || upper_inclusive && order.is_eq()
            };
            lower_ok && upper_ok
        } else if lower_inclusive && upper_inclusive {
            compare(body)?.is_eq()
        } else {
            return None;
        };
        matched |= within;
        remaining = remaining[end + 1..].trim_start();
        if !remaining.is_empty() {
            remaining = remaining.strip_prefix(',')?.trim_start();
            if remaining.is_empty() {
                return None;
            }
        }
    }
    Some(matched)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn supports_versions_and_ranges_used_in_create() {
        for (actual, range, expected) in [
            ("21.1.233", "[21.0.110-beta,)", true),
            ("21.1.233", "[21.0.0-beta,21.1.227)", false),
            ("1.21.1-NeoForge-5.1.6", "[1.21.1-NeoForge-5.1.4,)", true),
            (
                "0.8.12-beta.1+mc1.21.1",
                "(,0.8.12-alpha.2+mc1.21.1)",
                false,
            ),
            ("1.0.82+mc1.21.1", "[1.0.82,)", true),
            ("1.0-final", "[1]", true),
            ("1.0-a1", "(,1-alpha2]", true),
            ("1.1", "(,1.0],[1.2,)", false),
            ("1.2", "(,1.0],[1.2,)", true),
            ("2", "1.21", true),
            ("2", "=1.21", true),
            ("2", "any", true),
        ] {
            assert_eq!(matches(actual, range), Some(expected), "{actual} {range}");
        }
        assert_eq!(matches("1", "[1,2),bad"), None);
    }
}
