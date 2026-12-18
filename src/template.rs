//! Expansion of the entry file templates in `templates/`.
//!
//! A line `@@if a|b` keeps the lines up to the matching `@@end` only when one of the listed
//! features is on. A feature written as `!a` counts when `a` is off. Blocks can nest. `{{key}}` is replaced with the value of `key`.

/// Expands `template` with the features that are on and the values of the placeholders.
pub fn expand(template: &str, features: &[&str], vars: &[(&str, &str)]) -> String {
    let mut out = String::new();
    // One entry per open block: whether the block's lines are kept.
    let mut stack: Vec<bool> = Vec::new();
    for line in template.lines() {
        let trimmed = line.trim();
        if let Some(condition) = trimmed.strip_prefix("@@if ") {
            let on = condition.split('|').map(str::trim).any(|feature| {
                feature
                    .strip_prefix('!')
                    .map_or(features.contains(&feature), |off| !features.contains(&off))
            });
            stack.push(on);
            continue;
        }
        if trimmed == "@@end" {
            stack.pop();
            continue;
        }
        if stack.iter().all(|kept| *kept) {
            let mut line = line.to_owned();
            for (key, value) in vars {
                line = line.replace(&format!("{{{{{key}}}}}"), value);
            }
            out.push_str(&line);
            out.push('\n');
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::expand;

    #[test]
    fn keeps_only_blocks_of_features_that_are_on() {
        let template =
            "a\n@@if page\nb {{name}}\n@@if action\nc\n@@end\n@@end\n@@if x|action\nd\n@@end\n";
        assert_eq!(expand(template, &["page"], &[("name", "N")]), "a\nb N\n");
        assert_eq!(expand(template, &["action"], &[]), "a\nd\n");
        assert_eq!(expand("@@if !page\na\n@@end\n", &["page"], &[]), "");
        assert_eq!(expand("@@if !page\na\n@@end\n", &[], &[]), "a\n");
    }
}
