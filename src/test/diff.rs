//! Short readable descriptions of how two values or two texts differ.

use serde_json::Value;

use super::smoke::compact;
use crate::lang::{t, tf};

/// The most differences that are written out.
const SHOWN: usize = 5;

/// How `actual` differs from `expected`, one line for each difference below `root`, or `None`
/// when they are equal.
pub fn values(root: &str, expected: &Value, actual: &Value) -> Option<String> {
    let mut found = Vec::new();
    walk(root, expected, actual, &mut found);
    if found.is_empty() {
        return None;
    }
    let more = found.len().saturating_sub(SHOWN);
    found.truncate(SHOWN);
    if more > 0 {
        found.push(tf!("and {more} more", "还有 {more} 处"));
    }
    Some(found.join("\n"))
}

fn walk(at: &str, expected: &Value, actual: &Value, found: &mut Vec<String>) {
    match (expected, actual) {
        (Value::Object(expected), Value::Object(actual)) => {
            for (key, value) in expected {
                let at = format!("{at}.{key}");
                match actual.get(key) {
                    Some(other) => walk(&at, value, other, found),
                    None => found.push(tf!(
                        "{at}: expected {}, found nothing",
                        "{at}：期望 {}，但没有找到",
                        compact(value)
                    )),
                }
            }
            for (key, value) in actual {
                if !expected.contains_key(key) {
                    found.push(tf!(
                        "{at}.{key}: unexpected {}",
                        "{at}.{key}：多出了 {}",
                        compact(value)
                    ));
                }
            }
        }
        (Value::Array(expected), Value::Array(actual)) => {
            if expected.len() != actual.len() {
                found.push(tf!(
                    "{at}: expected {} items, found {}",
                    "{at}：期望 {} 项，实际有 {} 项",
                    expected.len(),
                    actual.len()
                ));
            }
            for (index, (expected, actual)) in expected.iter().zip(actual).enumerate() {
                walk(&format!("{at}[{index}]"), expected, actual, found);
            }
        }
        _ if expected != actual => found.push(tf!(
            "{at}: expected {}, found {}",
            "{at}：期望 {}，实际是 {}",
            compact(expected),
            compact(actual)
        )),
        _ => {}
    }
}

/// The first line where `actual` differs from `expected`, or `None` when the texts are equal.
pub fn lines(expected: &str, actual: &str) -> Option<String> {
    let want: Vec<&str> = expected.lines().collect();
    let got: Vec<&str> = actual.lines().collect();
    let show = |lines: &[&str], at: usize| {
        lines
            .get(at)
            .map_or(t!("nothing", "没有内容").to_owned(), |line| {
                format!("{line:?}")
            })
    };
    match (0..want.len().max(got.len())).find(|&at| want.get(at) != got.get(at)) {
        Some(at) => Some(tf!(
            "line {}: expected {}, found {}",
            "第 {} 行：期望 {}，实际是 {}",
            at + 1,
            show(&want, at),
            show(&got, at)
        )),
        None => (expected != actual)
            .then(|| t!("the final line break differs", "末尾的换行不一致").to_owned()),
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::values;

    #[test]
    fn every_kind_of_difference_is_reported() {
        let saved = json!([{ "type": "text", "text": "a", "children": [1, 2] }]);
        assert_eq!(values("nodes", &saved, &saved), None);
        for changed in [
            json!([{ "type": "text", "text": "b", "children": [1, 2] }]),
            json!([{ "type": "text", "text": "a", "children": [1, 2], "id": "x" }]),
            json!([{ "type": "text", "children": [1, 2] }]),
            json!([{ "type": "text", "text": "a", "children": [1] }]),
            json!([]),
        ] {
            assert!(values("nodes", &saved, &changed).is_some(), "{changed}");
        }
    }
}
