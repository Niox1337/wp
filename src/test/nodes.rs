//! Checks of the page nodes a process renders.

use std::collections::HashSet;

use serde_json::{Map, Value};

use super::capabilities;
use crate::lang::{t, tf};

/// The most entries `selectionMenu` of a `winc/render` may have.
const SELECTION_ITEMS: usize = 8;

/// The problems of the `params` of a `winc/render`.
pub fn check_render(params: &Value) -> Vec<String> {
    let mut checker = Checker::default();
    if !params.get("page").is_some_and(Value::is_string) {
        checker.problem("", t!("page is not a string", "page 不是字符串").to_owned());
    }
    match params.get("nodes").and_then(Value::as_array) {
        Some(nodes) => {
            for (index, node) in nodes.iter().enumerate() {
                checker.node(node, &format!("nodes[{index}]"), 1);
            }
        }
        None => checker.problem("", t!("nodes is not an array", "nodes 不是数组").to_owned()),
    }
    for message in selection_menu(&params["selectionMenu"]) {
        checker.problem("", message);
    }
    let counts = [
        (
            t!("the number of nodes", "节点数量"),
            checker.count,
            "nodes",
        ),
        (
            t!("the number of inputs", "输入框数量"),
            checker.inputs,
            "inputs",
        ),
        (
            t!("the number of editable code boxes", "可编辑代码框的数量"),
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
        None => checker.problem("", t!("node is missing", "缺少 node").to_owned()),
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
    (count > max).then(|| {
        tf!(
            "{what} is {count}, over the limit {key} of {max}",
            "{what}为 {count}，超过了限制 {key} 的 {max}"
        )
    })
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
            tf!("{at}: {message}", "{at}：{message}")
        });
    }

    fn node(&mut self, node: &Value, at: &str, depth: usize) {
        self.count += 1;
        let Some(map) = node.as_object() else {
            return self.problem(at, t!("is not an object", "不是对象").to_owned());
        };
        let Some(kind) = map.get("type").and_then(Value::as_str) else {
            return self.problem(at, t!("has no type string", "没有 type 字符串").to_owned());
        };
        let known = capabilities()["nodes"]
            .as_array()
            .is_some_and(|types| types.iter().any(|known| known == kind));
        if !known {
            return self.problem(
                at,
                tf!(
                    "type \"{kind}\" is not a node type",
                    "type \"{kind}\" 不是节点类型"
                ),
            );
        }
        if let Some(message) = over(t!("the nesting depth", "嵌套深度"), depth, "depth") {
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
            "button" | "checkbox" | "select" | "slider" | "play" | "input" | "documentView"
            | "canvas" => true,
            "code" => flag("editable"),
            "link" => !map.contains_key("url"),
            "box" => {
                flag("click")
                    || flag("activate")
                    || flag("drop")
                    || (map.get("menu").and_then(Value::as_array))
                        .is_some_and(|menu| !menu.is_empty())
            }
            _ => false,
        };
        match map.get("id") {
            Some(Value::String(id)) => {
                let length = id.chars().count();
                if length == 0 {
                    self.problem(at, t!("id is empty", "id 为空").to_owned());
                } else if let Some(message) = over(t!("the id length", "id 的长度"), length, "id")
                {
                    self.problem(at, message);
                } else if !self.ids.insert(id.clone()) {
                    self.problem(
                        at,
                        tf!("id \"{id}\" is used twice", "id \"{id}\" 被使用了两次"),
                    );
                }
            }
            Some(_) => self.problem(at, t!("id is not a string", "id 不是字符串").to_owned()),
            None if needed => self.problem(at, tf!("{kind} needs an id", "{kind} 需要 id")),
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
                check(t!("the text length", "文本长度"), chars("text"), "text");
            }
            "text" => {
                check(t!("the text length", "文本长度"), chars("text"), "richText");
                check(
                    t!("the number of spans", "spans 的数量"),
                    items("spans"),
                    "spans",
                );
            }
            "input" => {
                check(
                    t!("the value length", "值的长度"),
                    chars("value"),
                    "fieldText",
                );
                self.inputs += 1;
            }
            "code" => {
                let key = if editable { "codeText" } else { "text" };
                check(t!("the text length", "文本长度"), chars("text"), key);
                check(
                    t!("the language length", "语言的长度"),
                    chars("language"),
                    "language",
                );
                self.code_inputs += usize::from(editable);
            }
            "markdown" => check(
                t!("the source size in bytes", "源文本的字节数"),
                bytes("source"),
                "markdown",
            ),
            "math" => check(
                t!("the latex length", "latex 的长度"),
                chars("latex"),
                "math",
            ),
            "svg" => check(
                t!("the source size in bytes", "源文本的字节数"),
                bytes("source"),
                "svg",
            ),
            "image" => check(
                t!("the image size in bytes", "图片的字节数"),
                bytes("data").map(|length| length / 4 * 3),
                "image",
            ),
            "list" => {
                check(
                    t!("the number of items", "列表项的数量"),
                    items("items"),
                    "listItems",
                );
                let lengths = (map
                    .get("items")
                    .and_then(Value::as_array)
                    .into_iter()
                    .flatten())
                .filter_map(|item| Some(item.as_str()?.chars().count()));
                for length in lengths {
                    check(
                        t!("the length of an item", "列表项的长度"),
                        Some(length),
                        "text",
                    );
                }
            }
            "select" => {
                let key = if map
                    .get("kind")
                    .is_none_or(|kind| kind == "dropdown" || kind == "menu")
                {
                    "dropdown"
                } else {
                    "options"
                };
                check(
                    t!("the number of options", "选项的数量"),
                    items("options"),
                    key,
                );
            }
            "tabs" => check(
                t!("the number of children", "子节点的数量"),
                items("children"),
                "tabs",
            ),
            "animation" => check(
                t!("the number of frames", "帧数"),
                items("frames"),
                "frames",
            ),
            "table" => {
                let rows: Vec<&Vec<Value>> = ["head", "body"]
                    .iter()
                    .filter_map(|key| map.get(*key)?.as_array())
                    .flatten()
                    .filter_map(Value::as_array)
                    .collect();
                let widest = rows.iter().map(|row| row.len()).max().unwrap_or(0);
                check(
                    t!("the number of columns", "列数"),
                    Some(widest),
                    "tableColumns",
                );
                check(
                    t!("the number of cells", "单元格数量"),
                    Some(widest * rows.len()),
                    "tableCells",
                );
                for cell in rows.iter().copied().flatten() {
                    let length = cell.as_str().or(cell["text"].as_str());
                    check(
                        t!("the length of a cell", "单元格的长度"),
                        length.map(|t| t.chars().count()),
                        "cellText",
                    );
                }
            }
            _ => {}
        }
        check(
            t!("the tooltip length", "tooltip 的长度"),
            chars("tooltip"),
            "tooltip",
        );
        for key in ["label", "placeholder", "alt", "caption"] {
            check(&tf!("the {key} length", "{key} 的长度"), chars(key), "text");
        }
        match kind {
            "tree" => {
                let list = map.get("items").and_then(Value::as_array);
                found.extend(tree_items(list.map_or(&[], Vec::as_slice)));
                found.extend(tree_menus(map.get("menus")));
            }
            "box" => found.extend(menu(map.get("menu"), "box menu")),
            _ => {}
        }
        found
    }
}

/// The problem of `id` as the identifier at `at`.
fn id_problem(id: &Value, at: &str) -> Option<String> {
    let length = id.as_str().map_or(0, |id| id.chars().count());
    if length == 0 {
        return Some(tf!("{at} has no id string", "{at} 没有 id 字符串"));
    }
    over(
        &tf!("the id length of {at}", "{at} 的 id 长度"),
        length,
        "id",
    )
}

/// The problems of `selectionMenu`, with any of which Winc refuses the whole render.
fn selection_menu(value: &Value) -> Vec<String> {
    if value.is_null() {
        return Vec::new();
    }
    let Some(items) = (value.as_array()).filter(|items| items.len() <= SELECTION_ITEMS) else {
        return vec![tf!(
            "selectionMenu is not an array of at most {SELECTION_ITEMS} entries",
            "selectionMenu 不是最多 {SELECTION_ITEMS} 项的数组"
        )];
    };
    let mut found = Vec::new();
    for (index, item) in items.iter().enumerate() {
        let at = format!("selectionMenu[{index}]");
        found.extend(id_problem(&item["id"], &at));
        if !item["text"].is_string() {
            found.push(tf!("{at} has no text string", "{at} 没有 text 字符串"));
        }
    }
    found
}

/// The problems of the context menu `value` at `at`, with any of which Winc leaves out the node.
fn menu(value: Option<&Value>, at: &str) -> Vec<String> {
    let Some(value) = value.filter(|value| !value.is_null()) else {
        return Vec::new();
    };
    let Some(items) = value.as_array() else {
        return vec![tf!("{at} is not an array", "{at} 不是数组")];
    };
    let count = tf!("the number of entries of {at}", "{at} 的项数");
    let mut found: Vec<String> = over(&count, items.len(), "nodeMenu").into_iter().collect();
    let mut ids = HashSet::new();
    for (index, item) in items.iter().enumerate() {
        let at = format!("{at}[{index}]");
        found.extend(id_problem(&item["id"], &at));
        if let Some(id) = item["id"].as_str()
            && !ids.insert(id)
        {
            found.push(tf!(
                "{at} repeats the id \"{id}\"",
                "{at} 重复了 id \"{id}\""
            ));
        }
        if item["title"]
            .as_str()
            .is_none_or(|title| title.trim().is_empty())
        {
            found.push(tf!("{at} has no title", "{at} 没有 title"));
        }
        if !(item["disabled"].is_null() || item["disabled"].is_boolean()) {
            found.push(tf!(
                "disabled of {at} is not true or false",
                "{at} 的 disabled 不是 true 或 false"
            ));
        }
    }
    found
}

/// The problems of the named context menus of a `tree` node.
fn tree_menus(value: Option<&Value>) -> Vec<String> {
    let Some(value) = value.filter(|value| !value.is_null()) else {
        return Vec::new();
    };
    let Some(menus) = value.as_object() else {
        return vec![t!("tree menus is not an object", "tree 的 menus 不是对象").to_owned()];
    };
    let count = t!("the number of tree menus", "tree 菜单的数量");
    let mut found: Vec<String> = over(count, menus.len(), "treeMenus").into_iter().collect();
    for (name, items) in menus {
        let at = format!("tree menus.{name}");
        if items.is_null() {
            found.push(tf!("{at} is not an array", "{at} 不是数组"));
        }
        found.extend(menu(Some(items), &at));
    }
    found
}

/// The problems of the items of a `tree` node, which Winc leaves out with their children: an id
/// that is missing, empty, too long or repeated, a missing or too long text, and items beyond the
/// limits on their number and depth.
fn tree_items(items: &[Value]) -> Vec<String> {
    let mut found = Vec::new();
    let mut ids = HashSet::new();
    let mut count = 0;
    let mut deepest = 0;
    let mut stack: Vec<(&Value, usize, String)> = (items.iter().enumerate().rev())
        .map(|(index, item)| (item, 1, format!("items[{index}]")))
        .collect();
    while let Some((item, depth, at)) = stack.pop() {
        count += 1;
        deepest = deepest.max(depth);
        let id = item["id"].as_str();
        let id_length = id.map(|id| id.chars().count());
        if id_length.is_none_or(|length| length == 0) {
            found.push(tf!(
                "tree {at} has no id string",
                "tree {at} 没有 id 字符串"
            ));
        } else if let Some(message) = over(
            &tf!("the id length of {at}", "{at} 的 id 长度"),
            id_length.unwrap_or(0),
            "treeItemId",
        ) {
            found.push(message);
        } else if let Some(id) = id
            && !ids.insert(id)
        {
            found.push(tf!(
                "tree {at} repeats the id \"{id}\"",
                "tree {at} 重复了 id \"{id}\""
            ));
        }
        let text = match &item["spans"] {
            Value::Array(spans) => Some(
                spans
                    .iter()
                    .filter_map(|span| span.as_str().or(span["text"].as_str()))
                    .collect(),
            ),
            _ => item["text"].as_str().map(str::to_owned),
        };
        match text {
            None => found.push(tf!(
                "tree {at} has no text string or spans",
                "tree {at} 没有 text 字符串或 spans"
            )),
            Some(text) => found.extend(over(
                &tf!("the text length of {at}", "{at} 的 text 长度"),
                text.chars().count(),
                "treeItemText",
            )),
        }
        let children = item["items"].as_array().map_or(&[][..], Vec::as_slice);
        for (index, child) in children.iter().enumerate().rev() {
            stack.push((child, depth + 1, format!("{at}.items[{index}]")));
        }
    }
    let items = t!("the number of tree items", "tree 项的数量");
    found.extend(over(items, count, "treeItems"));
    let depth = t!("the depth of the tree", "tree 的层数");
    found.extend(over(depth, deepest, "treeDepth"));
    found
}

/// What a node of `kind` lacks of the fields its type requires.
fn required(map: &Map<String, Value>, kind: &str) -> Vec<String> {
    let text = |key: &str| map.get(key).is_some_and(Value::is_string);
    let array = |key: &str| map.get(key).and_then(Value::as_array);
    let mut missing = Vec::new();
    let mut need = |ok: bool, what: &str| {
        if !ok {
            missing.push(tf!("needs {what}", "需要 {what}"));
        }
    };
    match kind {
        "heading" | "code" => need(text("text"), t!("a text string", "text 字符串")),
        "text" => need(
            text("text") || array("spans").is_some(),
            t!("a text string or spans", "text 字符串或 spans"),
        ),
        "list" => need(
            array("items")
                .is_some_and(|items| !items.is_empty() && items.iter().all(Value::is_string)),
            t!("items that are strings", "items 都是字符串"),
        ),
        "progress" => need(
            match map.get("value") {
                Some(value) => value.is_null() || value.is_number(),
                None => map.get("kind").is_some_and(|kind| kind == "spinner"),
            },
            t!("a value that is a number or null", "value 是数字或 null"),
        ),
        "select" => need(
            array("options").is_some_and(|options| {
                !options.is_empty()
                    && (options.iter())
                        .all(|option| option.is_string() || option["label"].is_string())
            }),
            t!(
                "options that are strings or objects with a label",
                "options 都是字符串或带有 label 的对象"
            ),
        ),
        "markdown" => need(text("source"), t!("a source string", "source 字符串")),
        "math" => need(text("latex"), t!("a latex string", "latex 字符串")),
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
            t!(
                "head or body rows with cells",
                "head 或 body 有带单元格的行"
            ),
        ),
        "image" => need(
            text("key") || (text("mime") && text("data")),
            t!("a key or mime and data", "key，或 mime 和 data"),
        ),
        "svg" => need(
            text("key") || text("source"),
            t!("a key or a source", "key 或 source"),
        ),
        "animation" => need(
            array("frames").is_some_and(|frames| !frames.is_empty()),
            "frames",
        ),
        "tabs" => need(
            array("children").is_some(),
            t!("a children array", "children 数组"),
        ),
        "canvas" => need(
            map.get("version").and_then(Value::as_u64) == Some(1)
                && array("formats").is_some_and(|formats| {
                    formats.iter().all(Value::is_string)
                        && (formats.iter()).any(|name| name == "rgbaFile" || name == "rgbaBase64")
                }),
            t!(
                "version 1 and formats with rgbaFile or rgbaBase64",
                "version 为 1，且 formats 包含 rgbaFile 或 rgbaBase64"
            ),
        ),
        "tree" => {
            need(array("items").is_some(), t!("an items array", "items 数组"));
            need(
                match map.get("selected") {
                    Some(Value::Array(ids)) => ids.iter().all(tree_id),
                    Some(Value::Null) | None => true,
                    Some(id) => tree_id(id),
                },
                t!(
                    "selected to be an item id or an array of them",
                    "selected 是项的 id 或由其组成的数组"
                ),
            );
        }
        "box" => need(
            map.get("children").is_none_or(Value::is_array),
            t!("children to be an array", "children 是数组"),
        ),
        _ => {}
    }
    missing
}

/// Whether `value` can be the id of a tree item.
fn tree_id(value: &Value) -> bool {
    (value.as_str()).is_some_and(|id| !id.is_empty() && id.chars().count() <= limit("treeItemId"))
}
