//! The workflow questions of `gary init` and `gary config --edit` in a terminal.

use crate::cli::ui::{
    self, Asker, Choice, Count, Item, Look, MultiSelect, Question, Reply, Select, Text,
};
use crate::core::config::WorkflowConfig;
use crate::provision::CliTarget;
use crate::store::paths::gary_home_dir;

const TOOLS: [(&str, CliTarget); 4] = [
    ("Claude Code", CliTarget::Claude),
    ("Codex", CliTarget::Codex),
    ("OpenCode", CliTarget::OpenCode),
    ("Antigravity", CliTarget::Antigravity),
];
const OTHER: &str = "Something else";

#[derive(Clone, Copy, PartialEq, Eq)]
enum Page {
    Tools,
    OtherTools,
    Workers,
    Review,
    Merge,
    Test,
    Notes,
}

impl Page {
    const COUNT: usize = 6;

    fn number(self) -> usize {
        match self {
            Page::Tools | Page::OtherTools => 1,
            Page::Workers => 2,
            Page::Review => 3,
            Page::Merge => 4,
            Page::Test => 5,
            Page::Notes => 6,
        }
    }

    fn next(self, other_tools: bool) -> Option<Page> {
        match self {
            Page::Tools if other_tools => Some(Page::OtherTools),
            Page::Tools | Page::OtherTools => Some(Page::Workers),
            Page::Workers => Some(Page::Review),
            Page::Review => Some(Page::Merge),
            Page::Merge => Some(Page::Test),
            Page::Test => Some(Page::Notes),
            Page::Notes => None,
        }
    }
}

/// Ask every question, starting from the values in `cfg`. Nothing is saved here.
pub fn run(mut cfg: WorkflowConfig) -> anyhow::Result<WorkflowConfig> {
    let look = Look::from_env();
    ui::heading(look, "How should your AI tools work together?", "Enter keeps what is shown");

    let mut tools = tool_list(&cfg.preferred_llms, |target| {
        gary_home_dir().is_ok_and(|home| target.is_detected(&home))
    });
    let mut other = String::new();
    let mut asker = Asker::start(look)?;
    let mut before: Vec<Page> = Vec::new();
    let mut page = Page::Tools;
    loop {
        match ask(&mut asker, page, !before.is_empty(), &mut cfg, &mut tools, &mut other)? {
            Reply::Back => page = before.pop().unwrap_or(Page::Tools),
            Reply::Answered => {
                before.push(page);
                match page.next(wants_other(&tools)) {
                    Some(next) => page = next,
                    None => break,
                }
            }
        }
    }
    cfg.preferred_llms = chosen_tools(&cfg.preferred_llms, &tools, &other);
    Ok(cfg)
}

fn ask(
    asker: &mut Asker,
    page: Page,
    can_go_back: bool,
    cfg: &mut WorkflowConfig,
    tools: &mut MultiSelect,
    other: &mut String,
) -> anyhow::Result<Reply> {
    let question = |label, text| Question {
        label,
        text,
        progress: format!("{} of {}", page.number(), Page::COUNT),
        can_go_back,
    };
    match page {
        Page::Tools => {
            asker.ask(&question("AI tools", "Which AI tools will write code here?"), tools)
        }
        Page::OtherTools => {
            let mut prompt = Text::new(other, "names, separated by commas");
            let reply = asker.ask(&question("Other tools", "Which other tools?"), &mut prompt)?;
            *other = prompt.value();
            Ok(reply)
        }
        Page::Workers => {
            let mut prompt = Count::new(cfg.max_parallel_workers);
            let reply = asker.ask(
                &question("Workers", "How many workers may run at the same time?"),
                &mut prompt,
            )?;
            cfg.max_parallel_workers = prompt.value;
            Ok(reply)
        }
        Page::Review => {
            let mut prompt = Select {
                options: vec![
                    Choice {
                        label: "When I ask (default)",
                        note: "You tell the mastermind when to look.",
                    },
                    Choice {
                        label: "As soon as a task is finished",
                        note: "The mastermind keeps watching in the background.",
                    },
                ],
                selected: usize::from(cfg.review_mode == "auto_watch"),
            };
            let reply = asker.ask(
                &question("Review", "When should the mastermind check finished work?"),
                &mut prompt,
            )?;
            cfg.review_mode = ["human_triggered", "auto_watch"][prompt.selected].to_string();
            Ok(reply)
        }
        Page::Merge => {
            let mut prompt = Select {
                options: vec![
                    Choice {
                        label: "Only me (default)",
                        note: "You look at the changes and merge them in Review.",
                    },
                    Choice {
                        label: "The mastermind",
                        note: "It can merge without asking you. You confirm this once at the end.",
                    },
                ],
                selected: usize::from(cfg.merge_policy == "mastermind_approve"),
            };
            let reply = asker.ask(
                &question("Merging", "Who may merge approved work into your branch?"),
                &mut prompt,
            )?;
            cfg.merge_policy = ["tui_gate", "mastermind_approve"][prompt.selected].to_string();
            Ok(reply)
        }
        Page::Test => {
            let mut prompt = Text::new(&cfg.test_command, "none");
            let reply = asker.ask(
                &question("Test command", "Which command runs your tests? (optional)"),
                &mut prompt,
            )?;
            cfg.test_command = prompt.value();
            Ok(reply)
        }
        Page::Notes => {
            let mut prompt = Text::new(&cfg.project_notes, "none");
            let reply = asker.ask(
                &question("Project rules", "Any rules every AI tool should follow? (optional)"),
                &mut prompt,
            )?;
            cfg.project_notes = prompt.value();
            Ok(reply)
        }
    }
}

/// The known tools, then other names that are already stored. With nothing stored, the tools
/// found on this computer are checked.
fn tool_list(stored: &[String], found: impl Fn(CliTarget) -> bool) -> MultiSelect {
    let mut items: Vec<Item> = TOOLS
        .iter()
        .map(|(name, target)| {
            let found = found(*target);
            let saved = stored.iter().find(|s| s.eq_ignore_ascii_case(name));
            Item {
                label: saved.map_or(*name, |s| s.as_str()).to_string(),
                note: if found { "found on this computer" } else { "" },
                checked: saved.is_some() || (stored.is_empty() && found),
            }
        })
        .collect();
    for name in stored {
        if !items.iter().any(|i| i.label == *name) {
            items.push(Item { label: name.clone(), note: "", checked: true });
        }
    }
    items.push(Item { label: OTHER.to_string(), note: "type the name", checked: false });
    MultiSelect { items, cursor: 0, none: "Any" }
}

fn wants_other(tools: &MultiSelect) -> bool {
    tools.items.last().is_some_and(|i| i.checked)
}

/// Checked tools: those stored before keep their order, new ones follow.
fn chosen_tools(stored: &[String], tools: &MultiSelect, other: &str) -> Vec<String> {
    let listed = &tools.items[..tools.items.len() - 1];
    let checked = |name: &str| listed.iter().any(|i| i.checked && i.label == name);
    let mut chosen: Vec<String> = stored.iter().filter(|s| checked(s)).cloned().collect();
    let typed = if wants_other(tools) { other } else { "" };
    let new = listed.iter().filter(|i| i.checked).map(|i| i.label.as_str());
    for name in new.chain(typed.split(',').map(str::trim)) {
        if !name.is_empty() && !chosen.iter().any(|c| c.eq_ignore_ascii_case(name)) {
            chosen.push(name.to_string());
        }
    }
    chosen
}

#[cfg(test)]
mod tests {
    use super::*;

    fn strings(names: &[&str]) -> Vec<String> {
        names.iter().map(ToString::to_string).collect()
    }

    #[test]
    fn found_tools_are_checked_only_when_nothing_is_stored() {
        let found = |t| t == CliTarget::Codex;
        assert_eq!(chosen_tools(&[], &tool_list(&[], found), ""), ["Codex"]);
        let stored = strings(&["OpenCode"]);
        assert_eq!(chosen_tools(&stored, &tool_list(&stored, found), ""), stored);
        assert!(chosen_tools(&[], &tool_list(&[], |_| false), "").is_empty());
    }

    #[test]
    fn stored_names_keep_their_order_and_spelling() {
        let stored = strings(&["My tool", "codex", "Claude Code"]);
        let mut tools = tool_list(&stored, |_| true);
        assert_eq!(chosen_tools(&stored, &tools, "ignored"), stored);

        tools.items[0].checked = false;
        tools.items[2].checked = true;
        tools.items.last_mut().unwrap().checked = true;
        assert_eq!(
            chosen_tools(&stored, &tools, " New one, CODEX,, "),
            ["My tool", "codex", "OpenCode", "New one"]
        );
    }
}
