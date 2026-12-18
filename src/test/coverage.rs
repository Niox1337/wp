//! What no test exercised: buttons never clicked, commands, and tools and patterns without files
//! in `tests/<plugin folder>/`.

use std::collections::{BTreeMap, BTreeSet};

use serde_json::Value;

use super::declared::{applies, contributions};
use super::nodes;
use crate::lang::tf;
use crate::project::Project;

/// The buttons the process drew, as page and button id, and whether one was clicked.
#[derive(Default)]
pub struct Coverage {
    buttons: BTreeMap<(String, String), bool>,
}

impl Coverage {
    /// Notes the buttons of a message of the process.
    pub fn received(&mut self, message: &Value) {
        let params = &message["params"];
        let nodes = match message["method"].as_str() {
            Some("winc/render") => params["nodes"].as_array().map_or(&[][..], Vec::as_slice),
            Some("winc/update") => std::slice::from_ref(&params["node"]),
            _ => return,
        };
        let page = params["page"].as_str().unwrap_or_default();
        for button in nodes::buttons(nodes) {
            self.buttons
                .entry((page.to_owned(), button))
                .or_insert(false);
        }
    }

    /// Notes the click a message to the process stands for.
    pub fn sent(&mut self, message: &Value) {
        let params = &message["params"];
        if message["method"] == "winc/click"
            && let (Some(page), Some(id)) = (params["page"].as_str(), params["id"].as_str())
        {
            self.buttons.insert((page.to_owned(), id.to_owned()), true);
        }
    }

    /// One line for each thing of `project` that no test exercised.
    pub fn missing(&self, project: &Project) -> Vec<String> {
        let mut lines: Vec<String> = (self.buttons.iter())
            .filter(|(_, clicked)| !**clicked)
            .map(|((page, id), _)| {
                tf!(
                    "button {id} on page {page}, click it in a scenario",
                    "页面 {page} 上的按钮 {id}，请在场景中点击它"
                )
            })
            .collect();
        for entry in contributions(project, "commands") {
            if !entry["command"].is_null() && applies(project, entry) {
                let id = entry["id"].as_str().unwrap_or_default();
                lines.push(tf!(
                    "command {id}, run it with wp dev",
                    "命令 {id}，请用 wp dev 运行它"
                ));
            }
        }
        let tests = project.tests_dir();
        let languages: BTreeSet<&str> = ["fixers", "formatters"]
            .iter()
            .flat_map(|key| contributions(project, key))
            .filter(|entry| applies(project, entry))
            .filter_map(|entry| entry["language"].as_str())
            .collect();
        for language in languages {
            if !tests.join("formatters").join(language).is_dir() {
                lines.push(tf!(
                    "formatting of {language}, add files to formatters/{language}/",
                    "{language} 的格式化，请在 formatters/{language}/ 中添加文件"
                ));
            }
        }
        for id in (project.manifest()["problemPatterns"].as_object())
            .into_iter()
            .flat_map(|patterns| patterns.keys())
        {
            if !tests.join(format!("patterns/{id}.txt")).is_file() {
                lines.push(tf!(
                    "problem pattern {id}, add patterns/{id}.txt",
                    "问题模式 {id}，请添加 patterns/{id}.txt"
                ));
            }
        }
        lines
    }
}
