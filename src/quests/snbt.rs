use std::{
    collections::HashSet,
    fmt,
    hash::{BuildHasher, RandomState},
};
#[derive(Clone, Debug, PartialEq)]
pub enum SnbtValue {
    Bool(bool),
    Byte(i8),
    Short(i16),
    Int(i32),
    Long(i64),
    Float(f32),
    Double(f64),
    String(String),
    ByteArray(Vec<i8>),
    IntArray(Vec<i32>),
    LongArray(Vec<i64>),
    List(Vec<Self>),
    Compound(Vec<(String, Self)>),
}
use SnbtValue as V;
pub fn hex_id(n: i64) -> Option<String> {
    (n > 0).then(|| format!("{n:016X}"))
}
pub fn parse_id(s: &str) -> Option<i64> {
    if s.len() != 16 || !s.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    i64::from_str_radix(s, 16).ok().filter(|n| *n > 0)
}
pub fn new_id(used: &mut HashSet<String>) -> String {
    let seed = RandomState::new();
    for i in 0u64.. {
        if let Some(id) = hex_id(seed.hash_one(i) as i64 & i64::MAX)
            && used.insert(id.clone())
        {
            return id;
        }
    }
    unreachable!()
}
fn bare(c: char) -> bool {
    c.is_ascii_alphanumeric() || "._-+∞".contains(c)
}
pub fn parse(s: &str) -> Result<V, String> {
    let mut p = Parser(s.trim_start_matches('\u{feff}'));
    p.value(0)
        .and_then(|v| {
            p.space();
            if p.0.is_empty() {
                Ok(v)
            } else {
                Err("trailing input")
            }
        })
        .map_err(|e| format!("{e} at byte {}", s.len() - p.0.len()))
}
struct Parser<'a>(&'a str);
type R<T> = Result<T, &'static str>;
impl<'a> Parser<'a> {
    fn eat(&mut self, c: char) -> bool {
        if let Some(s) = self.0.strip_prefix(c) {
            self.0 = s;
            true
        } else {
            false
        }
    }
    fn next(&mut self) -> R<char> {
        let c = self.0.chars().next().ok_or("unexpected end")?;
        self.0 = &self.0[c.len_utf8()..];
        Ok(c)
    }
    fn space(&mut self) {
        loop {
            self.0 = self.0.trim_start();
            if !self.0.starts_with('#') && !self.0.starts_with("//") {
                break;
            }
            self.0 = self.0.split_once('\n').map_or("", |(_, s)| s);
        }
    }
    fn token(&mut self) -> R<&'a str> {
        let n = self.0.find(|c| !bare(c)).unwrap_or(self.0.len());
        if n == 0 {
            return Err("expected token");
        }
        let (s, rest) = self.0.split_at(n);
        self.0 = rest;
        Ok(s)
    }
    fn quoted(&mut self) -> R<String> {
        let quote = self.next()?;
        let mut json = String::from("\"");
        loop {
            match self.next()? {
                c if c == quote => break,
                '\\' => {
                    let c = self.next()?;
                    if c != '\'' {
                        json.push('\\')
                    }
                    json.push(c)
                }
                '"' => json.push_str("\\\""),
                c if c.is_control() => json.push_str(&format!("\\u{:04x}", c as u32)),
                c => json.push(c),
            }
        }
        json.push('"');
        serde_json::from_str(&json).map_err(|_| "invalid escape")
    }
    fn value(&mut self, d: usize) -> R<V> {
        if d > 128 {
            return Err("nesting limit");
        }
        self.space();
        let obj = self.eat('{');
        if !obj && !self.eat('[') {
            if self.0.starts_with(['"', '\'']) {
                return self.quoted().map(V::String);
            }
            return scalar(self.token()?);
        }
        self.space();
        let mut array = None;
        if !obj && self.0.starts_with(['B', 'b', 'L', 'l', 'I', 'i']) {
            let saved = self.0;
            let kind = self.next()?.to_ascii_uppercase();
            self.space();
            if self.eat(';') {
                array = Some(kind);
                self.space()
            } else {
                self.0 = saved
            }
        }
        let end = if obj { '}' } else { ']' };
        let mut fields = Vec::new();
        let mut values = Vec::new();
        while !self.eat(end) {
            if obj {
                let key = if self.0.starts_with(['"', '\'']) {
                    self.quoted()?
                } else {
                    self.token()?.into()
                };
                self.space();
                if !self.eat(':') && !self.eat('=') {
                    return Err("missing separator");
                }
                fields.push((key, self.value(d + 1)?))
            } else {
                values.push(self.value(d + 1)?)
            }
            let n = self.0.len();
            self.space();
            if self.eat(',') {
                self.space()
            } else if n == self.0.len() && !self.0.starts_with(end) {
                return Err("missing separator");
            }
        }
        if obj {
            return Ok(V::Compound(fields));
        }
        macro_rules! typed {
            ($t:ident,$a:ident) => {
                V::$a(
                    values
                        .into_iter()
                        .map(|v| match v {
                            V::$t(x) => Ok(x),
                            _ => Err("wrong array element"),
                        })
                        .collect::<R<_>>()?,
                )
            };
        }
        Ok(match array {
            Some('B') => typed!(Byte, ByteArray),
            Some('I') => typed!(Int, IntArray),
            Some('L') => typed!(Long, LongArray),
            _ => V::List(values),
        })
    }
}
fn scalar(s: &str) -> R<V> {
    match s {
        "true" => return Ok(V::Bool(true)),
        "false" => return Ok(V::Bool(false)),
        _ => {}
    }
    let last = s.chars().last().unwrap().to_ascii_lowercase();
    let body = if "bslfd".contains(last) {
        &s[..s.len() - 1]
    } else {
        s
    };
    if body.parse::<f64>().is_err() {
        return Ok(V::String(s.into()));
    }
    macro_rules! num {
        ($t:ident) => {
            body.parse()
                .map(V::$t)
                .map_err(|_| "invalid number or overflow")
        };
    }
    match last {
        'b' => num!(Byte),
        's' => num!(Short),
        'l' => num!(Long),
        'f' => num!(Float),
        'd' => num!(Double),
        _ if s.contains(['.', 'e', 'E']) => num!(Double),
        _ => num!(Int),
    }
}
fn quote(s: &str) -> String {
    serde_json::to_string(s).unwrap()
}
impl V {
    pub fn compact(&self) -> String {
        self.render(None)
    }
    fn render(&self, depth: Option<usize>) -> String {
        macro_rules! array {
            ($a:expr,$prefix:literal,$suffix:literal) => {
                format!(
                    "[{}; {}]",
                    $prefix,
                    $a.iter()
                        .map(|n| format!("{}{}", n, $suffix))
                        .collect::<Vec<_>>()
                        .join(", ")
                )
            };
        }
        let next = depth.map(|d| d + 1);
        let block = |open: char, items: Vec<String>, close: char| {
            if let Some(d) = depth
                && !items.is_empty()
            {
                let pad = "\t".repeat(d);
                let sep = format!("\n{pad}\t");
                format!("{open}{sep}{}\n{pad}{close}", items.join(&sep))
            } else {
                format!("{open}{}{close}", items.join(", "))
            }
        };
        match self {
            V::Bool(v) => v.to_string(),
            V::Byte(v) => format!("{v}b"),
            V::Short(v) => format!("{v}s"),
            V::Int(v) => v.to_string(),
            V::Long(v) => format!("{v}L"),
            V::Float(v) => format!("{v:?}f"),
            V::Double(v) => format!("{v:?}d"),
            V::String(v) => quote(v),
            V::ByteArray(a) => array!(a, "B", "b"),
            V::IntArray(a) => array!(a, "I", ""),
            V::LongArray(a) => array!(a, "L", "L"),
            V::List(a) => block('[', a.iter().map(|v| v.render(next)).collect(), ']'),
            V::Compound(a) => block(
                '{',
                a.iter()
                    .map(|(k, v)| {
                        let key = if !k.is_empty() && k.chars().all(bare) {
                            k.clone()
                        } else {
                            quote(k)
                        };
                        format!("{key}: {}", v.render(next))
                    })
                    .collect(),
                '}',
            ),
        }
    }
}
impl fmt::Display for V {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.render(Some(0)))
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn ftb() {
        let v = parse(
            r#"# header
 {
 // comment
 ∞+a.b-1 = [true,false,1B,0b,-2S,3,4l,5F,6D,7.25,]
 'a:b': [I; 1, -2, 3]
 "текст": 'a\'b\"c\\d\n\uD83D\uDE00'
 arrays: [[B; -1b], [L; 9223372036854775807L]]
 }"#,
        )
        .unwrap();
        let V::Compound(a) = &v else { panic!() };
        assert_eq!(
            a[0].1,
            V::List(vec![
                V::Bool(true),
                V::Bool(false),
                V::Byte(1),
                V::Byte(0),
                V::Short(-2),
                V::Int(3),
                V::Long(4),
                V::Float(5.),
                V::Double(6.),
                V::Double(7.25)
            ])
        );
        assert_eq!(a[1].1, V::IntArray(vec![1, -2, 3]));
        assert_eq!(a[2].1, V::String("a'b\"c\\d\n😀".into()));
        assert!(v.to_string().contains("\n\t\ttrue\n\t\tfalse"));
        assert!(v.compact().contains("[true, false, 1b, 0b"));
        for s in [v.to_string(), v.compact()] {
            assert_eq!(parse(&s).unwrap(), v)
        }
        for bad in [
            "[I; 1b]",
            "128b",
            "{x:",
            "[1,,2]",
            "'abc",
            "{}x",
            &"[".repeat(200),
        ] {
            assert!(parse(bad).is_err())
        }
    }
    #[test]
    fn ids() {
        let mut used = HashSet::new();
        for _ in 0..1000 {
            let s = new_id(&mut used);
            assert_eq!(hex_id(parse_id(&s).unwrap()), Some(s))
        }
        assert_eq!(used.len(), 1000);
        assert_eq!(parse_id("00000000000000A1"), Some(161));
        assert_eq!(parse_id("8000000000000000"), None);
        assert_eq!(hex_id(0), None);
    }
}
