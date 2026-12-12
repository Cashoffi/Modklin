use crate::jar::Loader;

// Compare numeric releases only. Unknown syntax must never imply a mismatch.
fn parts(s: &str) -> Option<Vec<u64>> {
    s.split('.').map(|n| n.parse().ok()).collect()
}
fn compare(a: &[u64], b: &[u64]) -> std::cmp::Ordering {
    let len = a.len().max(b.len());
    let padded = |v: &[u64], i: usize| v.get(i).copied().unwrap_or(0);
    (0..len)
        .map(|i| padded(a, i))
        .cmp((0..len).map(|i| padded(b, i)))
}
pub fn matches(loader: Loader, actual: &str, range: &str) -> Option<bool> {
    let range = range.trim();
    if range == "*" {
        return Some(true);
    }
    match loader {
        Loader::NeoForge => {
            let value = parts(actual)?;
            let inner = range.strip_prefix(['[', '('])?.strip_suffix([']', ')'])?;
            if let Some((lo, hi)) = inner.split_once(',') {
                let bound = |s: &str, lower: bool| -> Option<bool> {
                    if s.trim().is_empty() {
                        return Some(true);
                    }
                    let ord = compare(&value, &parts(s.trim())?);
                    Some(if lower {
                        ord.is_gt() || ord.is_eq() && range.starts_with('[')
                    } else {
                        ord.is_lt() || ord.is_eq() && range.ends_with(']')
                    })
                };
                Some(bound(lo, true)? && bound(hi, false)?)
            } else if range.starts_with('[') && range.ends_with(']') {
                Some(compare(&value, &parts(inner.trim())?).is_eq())
            } else {
                None
            }
        }
        Loader::Fabric => {
            let actual = actual.split('+').next()?;
            let mut result = Some(false);
            for group in range.split("||") {
                if group.trim().is_empty() {
                    return None;
                }
                let mut ok = true;
                for token in group.split_whitespace() {
                    match predicate(actual, token) {
                        Some(false) => {
                            ok = false;
                            break;
                        }
                        None => {
                            result = None;
                            ok = false;
                            break;
                        }
                        _ => {}
                    }
                }
                if ok {
                    return Some(true);
                }
            }
            result
        }
    }
}
fn predicate(actual: &str, token: &str) -> Option<bool> {
    if token == "*" || actual == token {
        return Some(true);
    }
    let value = parts(actual)?;
    let op = [">=", "<=", ">", "<", "=", "~", "^"]
        .into_iter()
        .find(|op| token.starts_with(op))
        .unwrap_or("");
    let target = token[op.len()..].split('+').next()?;
    if op.is_empty()
        && let Some((prefix, "*" | "x" | "X")) = target.rsplit_once('.')
    {
        let prefix = parts(prefix)?;
        return Some(compare(&value[..value.len().min(prefix.len())], &prefix).is_eq());
    }
    let want = parts(target)?;
    let ord = compare(&value, &want);
    Some(match op {
        ">=" => ord.is_ge(),
        "<=" => ord.is_le(),
        ">" => ord.is_gt(),
        "<" => ord.is_lt(),
        "^" => ord.is_ge() && value.first() == want.first(),
        "~" => {
            ord.is_ge()
                && value.first() == want.first()
                && value.get(1).unwrap_or(&0) == want.get(1).unwrap_or(&0)
        }
        _ => ord.is_eq(),
    })
}

// FancyModLoader 4.x VersionSupportMatrix retries these platform IDs
// on Minecraft 1.21.1 only. Ordinary mod ranges retain strict endpoints.
pub fn dependency_matches(
    loader: Loader,
    minecraft: Option<&str>,
    id: &str,
    actual: &str,
    range: &str,
) -> Option<bool> {
    let result = matches(loader, actual, range);
    if result != Some(false) || loader != Loader::NeoForge || minecraft != Some("1.21.1") {
        return result;
    }
    match id {
        "minecraft" => matches(loader, "1.21", range),
        "neoforge" => matches(loader, "21.0.166", range),
        _ => result,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn neoforge_platform_fallback_is_scoped() {
        let check = |id, v, r| dependency_matches(Loader::NeoForge, Some("1.21.1"), id, v, r);
        assert_eq!(check("minecraft", "1.21.1", "[1.21,1.21.1)"), Some(true));
        assert_eq!(check("minecraft", "1.21.1", "[1.21.1,1.22)"), Some(true));
        assert_eq!(check("neoforge", "21.1.233", "[21.0,21.1)"), Some(true));
        assert_eq!(check("other", "1.21.1", "[1.21,1.21.1)"), Some(false));
        assert_eq!(
            dependency_matches(
                Loader::NeoForge,
                Some("1.21.2"),
                "minecraft",
                "1.21.2",
                "[1.21,1.21.1)"
            ),
            Some(false)
        );
        assert_eq!(
            dependency_matches(
                Loader::Fabric,
                Some("1.21.1"),
                "minecraft",
                "1.21.1",
                "1.21"
            ),
            Some(false)
        );
    }
    #[test]
    fn numeric_ranges() {
        for (loader, v, r, expected) in [
            (Loader::NeoForge, "1.21.1", "[1.21,1.21.1)", Some(false)),
            (Loader::NeoForge, "2", "[2.0,)", Some(true)),
            (Loader::NeoForge, "2", "(,2]", Some(true)),
            (Loader::NeoForge, "1.21.1", "[1.21]", Some(false)),
            (Loader::NeoForge, "2-beta", "[1,2)", None),
            (
                Loader::Fabric,
                "1.21.1+build",
                "1.20.x || >=1.21 <1.22",
                Some(true),
            ),
            (Loader::Fabric, "1.21.1", "1.21", Some(false)),
            (Loader::Fabric, "0.10", "^0.9", Some(true)),
            (Loader::Fabric, "1.21", "~1.20", Some(false)),
            (Loader::Fabric, "2-rc", "<2", None),
        ] {
            assert_eq!(matches(loader, v, r), expected, "{v} {r}")
        }
    }
}
