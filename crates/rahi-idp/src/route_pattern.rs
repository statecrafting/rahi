//! One route written as a pattern in which one segment is an id (spec 077).
//!
//! axum's own `{id}` is wider than an id: it also matches an empty segment,
//! `..` and a percent-encoded slash. So the path is compared here by the
//! narrower rule of B-3, and [`RoutePattern::names`] then asks whether the
//! route axum chose is this one, because a path alone cannot tell a fixed
//! route beside the pattern from the pattern.

/// A valid pattern: fixed segments and exactly one id.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct RoutePattern {
    segments: Vec<Segment>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum Segment {
    Fixed(String),
    /// Its name is not kept: two patterns that differ only in it are one.
    Id,
}

impl RoutePattern {
    /// Read `pattern`, or say what is wrong with it (B-5).
    pub(crate) fn parse(pattern: &str) -> Result<Self, String> {
        let rest = pattern
            .strip_prefix('/')
            .ok_or_else(|| "it does not start with '/'".to_owned())?;
        let segments = rest
            .split('/')
            .map(|segment| {
                if segment.is_empty() {
                    Err("it has an empty segment".to_owned())
                } else if is_id_name(segment) {
                    Ok(Segment::Id)
                } else if is_plain(segment) {
                    Ok(Segment::Fixed(segment.to_owned()))
                } else {
                    Err(format!(
                        "the segment {segment:?} is neither an id such as {{id}} nor plain text \
                         of letters, digits, '-', '.', '_' and '~'"
                    ))
                }
            })
            .collect::<Result<Vec<_>, _>>()?;
        match segments.iter().filter(|s| **s == Segment::Id).count() {
            1 => Ok(Self { segments }),
            0 => Err("it has no id; service_route_exact declares a fixed path".to_owned()),
            _ => Err("it has more than one id".to_owned()),
        }
    }

    /// Whether `path`, exactly as it arrived, has this pattern's form (B-3).
    pub(crate) fn covers(&self, path: &str) -> bool {
        self.agrees(path, is_plain)
    }

    /// Whether `matched`, the route axum chose, is the declared one (B-2).
    pub(crate) fn names(&self, matched: &str) -> bool {
        self.agrees(matched, is_id_name)
    }

    fn agrees(&self, path: &str, id: fn(&str) -> bool) -> bool {
        let Some(rest) = path.strip_prefix('/') else {
            return false;
        };
        let mut given = rest.split('/');
        self.segments.iter().all(|segment| {
            given.next().is_some_and(|given| match segment {
                Segment::Fixed(text) => given == text,
                Segment::Id => id(given),
            })
        }) && given.next().is_none()
    }
}

/// A non-empty segment of RFC 3986 unreserved characters that is no dot
/// segment.
fn is_plain(segment: &str) -> bool {
    !matches!(segment, "" | "." | "..")
        && segment
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'.' | b'_' | b'~'))
}

/// `{name}`, the whole segment.
fn is_id_name(segment: &str) -> bool {
    segment
        .strip_prefix('{')
        .and_then(|rest| rest.strip_suffix('}'))
        .is_some_and(|name| {
            !name.is_empty() && name.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_')
        })
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    #[test]
    fn an_id_is_one_whole_plain_segment() {
        let parts = RoutePattern::parse("/api/things/{id}/parts").unwrap();
        for id in ["7", "a", "0190e1c4-7b3a-7c11", "a.b", "...", "~x_y"] {
            assert!(parts.covers(&format!("/api/things/{id}/parts")), "{id}");
        }
        for path in [
            "/api/things//parts",
            "/api/things/./parts",
            "/api/things/../parts",
            "/api/things/%2e%2e/parts",
            "/api/things/a%2Fb/parts",
            "/api/things/a%62/parts",
            "/api/things/a;b/parts",
            "/api/things/a b/parts",
            "/api/things/\u{e9}/parts",
            "/api/things/{id}/parts",
            "/api/things/a/b/parts",
            "/api/things/a/parts/",
            "/api/things/a/parts/1",
            "/api/things/a/Parts",
            "/api/things/a/%70arts",
            "/api/things/a",
            "//api/things/a/parts",
            "/api//things/a/parts",
            "api/things/a/parts",
            "/",
            "",
        ] {
            assert!(!parts.covers(path), "{path}");
        }
    }

    #[test]
    fn the_matched_route_is_the_same_shape_whatever_the_id_is_called() {
        let parts = RoutePattern::parse("/api/things/{id}/parts").unwrap();
        assert!(parts.names("/api/things/{id}/parts"));
        assert!(parts.names("/api/things/{thing_id}/parts"));
        for other in [
            "/api/things/special/parts",
            "/api/{kind}/things/parts",
            "/api/things/{*rest}",
            "/api/things/{id}",
            "/api/things/{id}/parts/",
            "/api/things/{id}/parts/{part}",
        ] {
            assert!(!parts.names(other), "{other}");
        }
    }

    #[test]
    fn an_invalid_pattern_says_what_is_wrong() {
        for (pattern, reason) in [
            ("", "does not start with"),
            ("api/{id}", "does not start with"),
            ("/api//{id}", "empty segment"),
            ("/api/{id}/", "empty segment"),
            ("/api/things", "no id"),
            ("/api/{a}/{b}", "more than one id"),
            ("/api/{*rest}", "\"{*rest}\""),
            ("/api/{}", "\"{}\""),
            ("/api/{{id}}", "\"{{id}}\""),
            ("/api/x{id}", "\"x{id}\""),
            ("/api/{id}.json", "\"{id}.json\""),
            ("/api/:id", "\":id\""),
            ("/api/../{id}", "\"..\""),
            ("/api/./{id}", "\".\""),
            ("/api/a%20b/{id}", "\"a%20b\""),
            ("/api/{id}?x=1", "\"{id}?x=1\""),
        ] {
            let said = RoutePattern::parse(pattern).unwrap_err();
            assert!(said.contains(reason), "{pattern}: {said}");
        }
    }
}
