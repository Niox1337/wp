//! `wp publish --status`: the registration of the plugin and the newest pull request on it.

use serde_json::{Value, json};

use crate::git::{Repo, gh};
use crate::steps::Steps;
use crate::style;

use super::register::field;
use super::{Context, REGISTRY, api, contents};

/// The GraphQL query for the review threads of a pull request, the only place where GitHub says
/// whether a thread is resolved.
const THREADS: &str = "query($owner: String!, $name: String!, $number: Int!) { \
    repository(owner: $owner, name: $name) { pullRequest(number: $number) { \
    reviewThreads(first: 100) { nodes { isResolved path line originalLine \
    comments(first: 1) { nodes { author { login } body } } } } } } }";

/// Shows the registration and the newest pull request that touches it. Changes nothing.
pub fn run(context: &Context, steps: &mut Steps) -> Result<Value, String> {
    let Context {
        project,
        repo,
        id,
        file,
    } = context;
    let local = project.version();
    let text = contents(repo, file)?;
    steps.section("Registration", &format!("{REGISTRY} {file}"));
    steps.say(&format!("  Local version       {}", style::accent(local)));
    let registration = text.as_deref().map(|text| {
        let get = |key: &str| field(text, key).unwrap_or_default();
        let status = field(text, "status").unwrap_or_else(|| "active".to_owned());
        (get("version"), get("commit"), status)
    });
    let registration = match registration {
        Some((version, commit, status)) => {
            steps.say(&format!(
                "  Registered version  {}",
                style::accent(&version)
            ));
            steps.say(&format!(
                "  Commit              {}",
                &commit[..7.min(commit.len())]
            ));
            steps.say(&format!("  Status              {status}"));
            json!({ "version": version, "commit": commit, "status": status })
        }
        None => {
            steps.say(&format!("  {}", style::dim("Not registered.")));
            Value::Null
        }
    };

    let pull = newest(repo, file)?;
    steps.section(
        "Newest pull request",
        "The latest one that changes the registration file.",
    );
    let pull = match pull {
        Some(pull) => {
            let detail = detail(repo, &pull)?;
            show(steps, &detail);
            detail
        }
        None => {
            steps.say(&format!("  {}", style::dim("None.")));
            Value::Null
        }
    };
    Ok(json!({
        "plugin": id,
        "localVersion": local,
        "registration": registration,
        "pullRequest": pull,
    }))
}

/// The newest of the latest fifty pull requests of the registry that changes `file`.
fn newest(repo: &Repo, file: &str) -> Result<Option<Value>, String> {
    let list = api(
        repo,
        &format!("repos/{REGISTRY}/pulls?state=all&sort=created&direction=desc&per_page=50"),
    )?;
    for pull in list.as_array().into_iter().flatten() {
        let number = &pull["number"];
        let files = api(
            repo,
            &format!("repos/{REGISTRY}/pulls/{number}/files?per_page=100"),
        )?;
        if files
            .as_array()
            .into_iter()
            .flatten()
            .any(|changed| changed["filename"] == file)
        {
            return Ok(Some(pull.clone()));
        }
    }
    Ok(None)
}

/// The state, checks, reviews and unresolved review comments of `pull`.
fn detail(repo: &Repo, pull: &Value) -> Result<Value, String> {
    let number = &pull["number"];
    let state = if pull["merged_at"].is_string() {
        "merged"
    } else if pull["draft"] == true {
        "draft"
    } else {
        pull["state"].as_str().unwrap_or("unknown")
    };
    let sha = pull["head"]["sha"].as_str().unwrap_or_default();
    let runs = api(
        repo,
        &format!("repos/{REGISTRY}/commits/{sha}/check-runs?per_page=100"),
    )?;
    let checks: Vec<Value> = (runs["check_runs"].as_array().into_iter().flatten())
        .map(|run| {
            json!({
                "name": run["name"],
                "result": if run["status"] == "completed" { &run["conclusion"] } else { &run["status"] },
            })
        })
        .collect();
    let reviews = api(
        repo,
        &format!("repos/{REGISTRY}/pulls/{number}/reviews?per_page=100"),
    )?;
    let mut latest: Vec<(&str, &str)> = Vec::new();
    for review in reviews.as_array().into_iter().flatten() {
        let (Some(user), Some(state)) =
            (review["user"]["login"].as_str(), review["state"].as_str())
        else {
            continue;
        };
        match latest.iter_mut().find(|(who, _)| *who == user) {
            Some(entry) => entry.1 = state,
            None => latest.push((user, state)),
        }
    }
    let (owner, name) = REGISTRY.split_once('/').unwrap_or_default();
    let threads = gh(
        &repo.top,
        &[
            "api",
            "graphql",
            "-f",
            &format!("query={THREADS}"),
            "-f",
            &format!("owner={owner}"),
            "-f",
            &format!("name={name}"),
            "-F",
            &format!("number={number}"),
        ],
        None,
    )?;
    let threads: Value =
        serde_json::from_str(&threads).map_err(|error| format!("review threads: {error}"))?;
    let unresolved: Vec<Value> = (threads["data"]["repository"]["pullRequest"]["reviewThreads"]["nodes"]
        .as_array()
        .into_iter()
        .flatten())
    .filter(|thread| thread["isResolved"] == false)
    .map(|thread| {
        let comment = &thread["comments"]["nodes"][0];
        json!({
            "path": thread["path"],
            "line": if thread["line"].is_null() { &thread["originalLine"] } else { &thread["line"] },
            "author": comment["author"]["login"],
            "body": comment["body"],
        })
    })
    .collect();
    Ok(json!({
        "number": number,
        "title": pull["title"],
        "url": pull["html_url"],
        "state": state,
        "checks": checks,
        "reviews": latest.iter().map(|(user, state)| json!({ "user": user, "state": state })).collect::<Vec<_>>(),
        "unresolved": unresolved,
    }))
}

fn show(steps: &Steps, pull: &Value) {
    let text = |value: &Value| value.as_str().unwrap_or("none").to_owned();
    steps.say(&format!(
        "  #{} {} ({})",
        pull["number"],
        text(&pull["title"]),
        style::accent(&text(&pull["state"]))
    ));
    steps.say(&format!("  {}", style::code(&text(&pull["url"]))));
    let rows = |key: &str, row: &dyn Fn(&Value) -> String| {
        let items = pull[key].as_array().map_or(&[][..], Vec::as_slice);
        if items.is_empty() {
            steps.say(&format!("    {}", style::dim("none")));
        }
        for item in items {
            steps.say(&format!("    {}", row(item)));
        }
    };
    steps.say("  Checks");
    rows("checks", &|check| {
        format!(
            "{}  {}",
            text(&check["name"]),
            style::accent(&text(&check["result"]))
        )
    });
    steps.say("  Reviews");
    rows("reviews", &|review| {
        format!(
            "{}  {}",
            text(&review["user"]),
            style::accent(&text(&review["state"]))
        )
    });
    steps.say("  Unresolved review comments");
    rows("unresolved", &|comment| {
        format!(
            "{}:{}  {}: {}",
            text(&comment["path"]),
            comment["line"],
            text(&comment["author"]),
            text(&comment["body"]).lines().next().unwrap_or_default()
        )
    });
}
