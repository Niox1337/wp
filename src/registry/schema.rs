//! JSON Schema validation with the keywords that the schemas of Winc Registry use.

use fancy_regex::Regex;
use serde_json::Value;

use crate::lang::{t, tf};

/// The violations of `schema` by `value`. `root` holds the definitions and `at` names the value in
/// the messages.
pub fn violations(root: &Value, schema: &Value, value: &Value, at: &str) -> Vec<String> {
    let mut found = Vec::new();
    let Some(rules) = schema.as_object() else {
        if schema == false {
            found.push(tf!("{at} is not allowed", "不允许使用 {at}"));
        }
        return found;
    };
    let inside = |schema: &Value| violations(root, schema, value, at);
    let fits = |schema: &Value| inside(schema).is_empty();
    let member = |key: &str| {
        if at.is_empty() {
            key.to_owned()
        } else {
            format!("{at}.{key}")
        }
    };
    let place = if at.is_empty() {
        t!("the top level", "顶层")
    } else {
        at
    };
    let list = |rule: &Value| rule.as_array().cloned().unwrap_or_default();
    for (keyword, rule) in rules {
        let limit = rule.as_u64().and_then(|limit| usize::try_from(limit).ok());
        let below = |count: Option<usize>| count.zip(limit).is_some_and(|(n, limit)| n < limit);
        let above = |count: Option<usize>| count.zip(limit).is_some_and(|(n, limit)| n > limit);
        let length = value.as_str().map(|text| text.chars().count());
        let items = value.as_array().map(Vec::len);
        let members = value.as_object().map(serde_json::Map::len);
        let failed = match keyword.as_str() {
            "$ref" => {
                let target = (rule.as_str())
                    .and_then(|path| path.strip_prefix('#'))
                    .and_then(|path| root.pointer(path));
                found.extend(target.map(&inside).unwrap_or_default());
                false
            }
            "allOf" => {
                found.extend(list(rule).iter().flat_map(&inside));
                false
            }
            "anyOf" | "oneOf" => {
                let forms: Vec<_> = list(rule).iter().map(&inside).collect();
                let fitting = forms.iter().filter(|problems| problems.is_empty()).count();
                if fitting == 0 {
                    found.extend(forms.into_iter().min_by_key(Vec::len).unwrap_or_default());
                }
                keyword == "oneOf" && fitting > 1
            }
            "if" => {
                let branch = if fits(rule) { "then" } else { "else" };
                found.extend(rules.get(branch).map(&inside).unwrap_or_default());
                false
            }
            "not" => fits(rule),
            "type" => {
                let is = |name: &Value| match name.as_str() {
                    Some("object") => value.is_object(),
                    Some("array") => value.is_array(),
                    Some("string") => value.is_string(),
                    Some("boolean") => value.is_boolean(),
                    Some("null") => value.is_null(),
                    Some("number") => value.is_number(),
                    Some("integer") => value.as_f64().is_some_and(|number| number.fract() == 0.0),
                    _ => true,
                };
                !rule
                    .as_array()
                    .map_or_else(|| is(rule), |types| types.iter().any(is))
            }
            "enum" => !list(rule).contains(value),
            "const" => rule != value,
            "pattern" => value.as_str().is_some_and(|text| {
                (rule.as_str().and_then(|pattern| Regex::new(pattern).ok()))
                    .is_some_and(|pattern| !pattern.is_match(text).unwrap_or(true))
            }),
            "minLength" => below(length),
            "maxLength" => above(length),
            "minItems" => below(items),
            "maxItems" => above(items),
            "minProperties" => below(members),
            "maxProperties" => above(members),
            "minimum" => (value.as_f64().zip(rule.as_f64())).is_some_and(|(n, limit)| n < limit),
            "maximum" => (value.as_f64().zip(rule.as_f64())).is_some_and(|(n, limit)| n > limit),
            "uniqueItems" => {
                let items = list(value);
                rule == true && (1..items.len()).any(|at| items[..at].contains(&items[at]))
            }
            "items" => {
                for (index, item) in list(value).iter().enumerate() {
                    found.extend(violations(root, rule, item, &format!("{at}[{index}]")));
                }
                false
            }
            "required" => {
                for key in list(rule).iter().filter_map(Value::as_str) {
                    if value.as_object().is_some_and(|map| !map.contains_key(key)) {
                        found.push(tf!("{place} needs \"{key}\"", "{place}缺少 \"{key}\""));
                    }
                }
                false
            }
            "properties" => {
                for (key, schema) in rule.as_object().into_iter().flatten() {
                    if let Some(item) = value.get(key) {
                        found.extend(violations(root, schema, item, &member(key)));
                    }
                }
                false
            }
            "additionalProperties" => {
                for (key, item) in value.as_object().into_iter().flatten() {
                    if rules
                        .get("properties")
                        .and_then(|map| map.get(key))
                        .is_none()
                    {
                        found.extend(violations(root, rule, item, &member(key)));
                    }
                }
                false
            }
            "propertyNames" => {
                for key in value.as_object().into_iter().flat_map(|map| map.keys()) {
                    found.extend(violations(root, rule, &key.as_str().into(), &member(key)));
                }
                false
            }
            _ => false,
        };
        if failed {
            found.push(tf!(
                "{place} breaks the rule {keyword}: {rule}",
                "{place}不符合规则 {keyword}：{rule}"
            ));
        }
    }
    found
}

#[cfg(test)]
mod tests {
    use super::violations;
    use serde_json::json;

    #[test]
    fn reports_what_a_schema_forbids_and_nothing_else() {
        let schema = json!({
            "$defs": { "text": { "type": "string", "minLength": 1 } },
            "type": "object",
            "required": ["id"],
            "additionalProperties": false,
            "properties": {
                "id": { "$ref": "#/$defs/text", "pattern": "^[a-z]+$" },
                "size": { "type": "integer", "minimum": 1, "maximum": 9 },
                "icon": { "oneOf": [{ "type": "string" }, { "type": "object", "required": ["os"] }] },
                "tags": { "type": "array", "uniqueItems": true, "items": { "enum": ["a", "b"] } }
            },
            "if": { "required": ["size"] },
            "then": { "required": ["tags"] }
        });
        let count = |value| violations(&schema, &schema, &value, "").len();
        assert_eq!(
            count(json!({ "id": "x", "size": 9, "icon": { "os": 1 }, "tags": ["a", "b"] })),
            0
        );
        for wrong in [
            json!([]),
            json!({}),
            json!({ "id": "" }),
            json!({ "id": "X" }),
            json!({ "id": "x", "other": 1 }),
            json!({ "id": "x", "size": 1 }),
            json!({ "id": "x", "size": 10, "tags": [] }),
            json!({ "id": "x", "size": 1.5, "tags": [] }),
            json!({ "id": "x", "icon": 1 }),
            json!({ "id": "x", "icon": {} }),
            json!({ "id": "x", "tags": ["a", "a"] }),
            json!({ "id": "x", "tags": ["c"] }),
        ] {
            assert!(count(wrong.clone()) > 0, "{wrong}");
        }
    }
}
