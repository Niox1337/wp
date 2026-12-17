//! Checks of the page nodes a process renders.

use std::collections::HashSet;

use serde_json::{Map, Value};

use super::capabilities;

/// The problems of the `params` of a `winc/render`.
pub fn check_render(params: &Value) -> Vec<String> {
    let mut checker = Checker::default();
    if !params.get("page").is_some_and(Value::is_string) {
        checker.problem("", "page is not a string".to_owned());
    }
    match params.get("nodes").and_then(Value::as_array) {
        Some(nodes) => {
            for (index, node) in nodes.iter().enumerate() {
                checker.node(node, &format!("nodes[{index}]"), 1);
            }
        }
        None => checker.problem("", "nodes is not an array".to_owned()),
    }
    let limit = limit("nodes");
    if checker.count > limit {
        checker.problem(
            "",
            format!("{} nodes are over the limit of {limit}", checker.count),
        );
    }
    checker.problems
}

/// The problems of the replacement node of a `winc/update`.
pub fn check_update(params: &Value) -> Vec<String> {
    let mut checker = Checker::default();
    match params.get("node") {
        Some(node) => checker.node(node, "node", 1),
        None => checker.problem("", "node is missing".to_owned()),
    }
    checker.problems
}

/// The ids of the buttons in `nodes`, in document order.
pub fn buttons(nodes: &[Value]) -> Vec<String> {
    let mut found = Vec::new();
    for node in nodes {
        if node["type"] == "button"
            && let Some(id) = node["id"].as_str()
        {
            found.push(id.to_owned());
        }
        if let Some(children) = node["children"].as_array() {
            found.extend(buttons(children));
        }
    }
    found
}

fn limit(name: &str) -> usize {
    capabilities()["limits"][name].as_u64().unwrap_or(u64::MAX) as usize
}

#[derive(Default)]
struct Checker {
    ids: HashSet<String>,
    count: usize,
    problems: Vec<String>,
}

impl Checker {
    fn problem(&mut self, at: &str, message: String) {
        self.problems.push(if at.is_empty() {
            message
        } else {
            format!("{at}: {message}")
        });
    }

    fn node(&mut self, node: &Value, at: &str, depth: usize) {
        self.count += 1;
        let Some(map) = node.as_object() else {
            return self.problem(at, "is not an object".to_owned());
        };
        let Some(kind) = map.get("type").and_then(Value::as_str) else {
            return self.problem(at, "has no type string".to_owned());
        };
        let known = capabilities()["nodes"]
            .as_array()
            .is_some_and(|types| types.iter().any(|known| known == kind));
        if !known {
            return self.problem(at, format!("type \"{kind}\" is not a node type"));
        }
        if depth > limit("depth") {
            self.problem(
                at,
                format!("is nested deeper than {} levels", limit("depth")),
            );
        }
        self.id(map, kind, at);
        for message in required(map, kind) {
            self.problem(at, format!("{kind} {message}"));
        }
        if let Some(children) = map.get("children").and_then(Value::as_array) {
            for (index, child) in children.iter().enumerate() {
                self.node(child, &format!("{at}.children[{index}]"), depth + 1);
            }
        }
    }

    fn id(&mut self, map: &Map<String, Value>, kind: &str, at: &str) {
        let flag = |key: &str| map.get(key) == Some(&Value::Bool(true));
        let needed = match kind {
            "button" | "checkbox" | "select" | "slider" | "play" | "input" | "documentView" => true,
            "code" => flag("editable"),
            "link" => !map.contains_key("url"),
            "box" => flag("click") || flag("activate") || flag("drop"),
            _ => false,
        };
        match map.get("id") {
            Some(Value::String(id)) => {
                let length = id.chars().count();
                if !(1..=limit("id")).contains(&length) {
                    self.problem(
                        at,
                        format!("id has {length} characters, it needs 1 to {}", limit("id")),
                    );
                } else if !self.ids.insert(id.clone()) {
                    self.problem(at, format!("id \"{id}\" is used twice"));
                }
            }
            Some(_) => self.problem(at, "id is not a string".to_owned()),
            None if needed => self.problem(at, format!("{kind} needs an id")),
            None => {}
        }
    }
}

/// What a node of `kind` lacks of the fields its type requires.
fn required(map: &Map<String, Value>, kind: &str) -> Vec<String> {
    let text = |key: &str| map.get(key).is_some_and(Value::is_string);
    let array = |key: &str| map.get(key).and_then(Value::as_array);
    let mut missing = Vec::new();
    let mut need = |ok: bool, what: &str| {
        if !ok {
            missing.push(format!("needs {what}"));
        }
    };
    match kind {
        "heading" | "code" => need(text("text"), "a text string"),
        "text" => need(
            text("text") || array("spans").is_some(),
            "a text string or spans",
        ),
        "list" => need(
            array("items").is_some_and(|items| {
                (1..=limit("listItems")).contains(&items.len())
                    && items.iter().all(Value::is_string)
            }),
            "1 to 100 items that are strings",
        ),
        "progress" => need(
            map.get("value").is_some_and(Value::is_number),
            "a number value",
        ),
        "select" => need(
            array("options")
                .is_some_and(|options| !options.is_empty() && options.iter().all(Value::is_string)),
            "options that are strings",
        ),
        "markdown" => need(text("source"), "a source string"),
        "math" => need(text("latex"), "a latex string"),
        "table" => need(
            ["head", "body"].iter().all(|key| {
                map.get(*key).is_none_or(|rows| {
                    rows.as_array()
                        .is_some_and(|rows| rows.iter().all(Value::is_array))
                })
            }) && ["head", "body"].iter().any(|key| {
                array(key).is_some_and(|rows| {
                    rows.iter()
                        .any(|row| row.as_array().is_some_and(|row| !row.is_empty()))
                })
            }),
            "head or body rows with cells",
        ),
        "image" => need(
            text("key") || (text("mime") && text("data")),
            "a key or mime and data",
        ),
        "svg" => need(text("key") || text("source"), "a key or a source"),
        "animation" => need(
            array("frames").is_some_and(|frames| !frames.is_empty()),
            "frames",
        ),
        "tabs" => need(array("children").is_some(), "a children array"),
        "box" => need(
            map.get("children").is_none_or(Value::is_array),
            "children to be an array",
        ),
        _ => {}
    }
    missing
}
