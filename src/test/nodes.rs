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
    let counts = [
        ("the number of nodes", checker.count, "nodes"),
        ("the number of inputs", checker.inputs, "inputs"),
        (
            "the number of editable code boxes",
            checker.code_inputs,
            "codeInputs",
        ),
    ];
    for (what, count, key) in counts {
        if let Some(message) = over(what, count, key) {
            checker.problem("", message);
        }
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

/// The value of the limit `name` of `capabilities.limits`.
pub fn limit(name: &str) -> usize {
    capabilities()["limits"][name].as_u64().unwrap_or(u64::MAX) as usize
}

/// A problem that names the limit `key` when `count` is above it.
fn over(what: &str, count: usize, key: &str) -> Option<String> {
    let max = limit(key);
    (count > max).then(|| format!("{what} is {count}, over the limit {key} of {max}"))
}

#[derive(Default)]
struct Checker {
    ids: HashSet<String>,
    count: usize,
    inputs: usize,
    code_inputs: usize,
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
        if let Some(message) = over("the nesting depth", depth, "depth") {
            self.problem(at, message);
        }
        self.id(map, kind, at);
        for message in required(map, kind) {
            self.problem(at, format!("{kind} {message}"));
        }
        for message in self.bounds(map, kind) {
            self.problem(at, message);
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
                if length == 0 {
                    self.problem(at, "id is empty".to_owned());
                } else if let Some(message) = over("the id length", length, "id") {
                    self.problem(at, message);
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

impl Checker {
    /// The fields of a node of `kind` that are over a limit, and the inputs it adds to the page.
    fn bounds(&mut self, map: &Map<String, Value>, kind: &str) -> Vec<String> {
        let text = |key: &str| map.get(key).and_then(Value::as_str);
        let chars = |key: &str| text(key).map(|text| text.chars().count());
        let bytes = |key: &str| text(key).map(str::len);
        let items = |key: &str| map.get(key).and_then(Value::as_array).map(Vec::len);
        let mut found = Vec::new();
        let mut check = |what: &str, count: Option<usize>, key: &str| {
            found.extend(count.and_then(|count| over(what, count, key)));
        };
        let editable = map.get("editable") == Some(&Value::Bool(true));
        match kind {
            "heading" | "button" | "link" | "progress" => {
                check("the text length", chars("text"), "text");
            }
            "text" => {
                check("the text length", chars("text"), "richText");
                check("the number of spans", items("spans"), "spans");
            }
            "input" => {
                check("the value length", chars("value"), "fieldText");
                self.inputs += 1;
            }
            "code" => {
                let key = if editable { "codeText" } else { "text" };
                check("the text length", chars("text"), key);
                check("the language length", chars("language"), "language");
                self.code_inputs += usize::from(editable);
            }
            "markdown" => check("the source size in bytes", bytes("source"), "markdown"),
            "math" => check("the latex length", chars("latex"), "math"),
            "svg" => check("the source size in bytes", bytes("source"), "svg"),
            "image" => check(
                "the image size in bytes",
                bytes("data").map(|length| length / 4 * 3),
                "image",
            ),
            "list" => {
                check("the number of items", items("items"), "listItems");
                let lengths = (map
                    .get("items")
                    .and_then(Value::as_array)
                    .into_iter()
                    .flatten())
                .filter_map(|item| Some(item.as_str()?.chars().count()));
                for length in lengths {
                    check("the length of an item", Some(length), "text");
                }
            }
            "select" => {
                let key = if map.get("kind").is_none_or(|kind| kind == "dropdown") {
                    "dropdown"
                } else {
                    "options"
                };
                check("the number of options", items("options"), key);
            }
            "tabs" => check("the number of children", items("children"), "tabs"),
            "animation" => check("the number of frames", items("frames"), "frames"),
            "table" => {
                let rows: Vec<&Vec<Value>> = ["head", "body"]
                    .iter()
                    .filter_map(|key| map.get(*key)?.as_array())
                    .flatten()
                    .filter_map(Value::as_array)
                    .collect();
                let widest = rows.iter().map(|row| row.len()).max().unwrap_or(0);
                check("the number of columns", Some(widest), "tableColumns");
                check(
                    "the number of cells",
                    Some(widest * rows.len()),
                    "tableCells",
                );
                for cell in rows.iter().copied().flatten() {
                    let length = cell.as_str().or(cell["text"].as_str());
                    check(
                        "the length of a cell",
                        length.map(|t| t.chars().count()),
                        "cellText",
                    );
                }
            }
            _ => {}
        }
        check("the tooltip length", chars("tooltip"), "tooltip");
        for key in ["label", "placeholder", "alt", "caption"] {
            check(&format!("the {key} length"), chars(key), "text");
        }
        found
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
            array("items")
                .is_some_and(|items| !items.is_empty() && items.iter().all(Value::is_string)),
            "items that are strings",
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
