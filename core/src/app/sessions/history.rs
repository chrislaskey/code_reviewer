//! A session's history, saved in the worktree under
//! `history/<date>-<branch>/` so a commit carries a record of how the
//! work was done. It is a point-in-time record: it can be cleaned out or
//! ignored later, unlike the docs.

use std::path::{Path, PathBuf};

use chrono::NaiveDate;
use serde::{Deserialize, Serialize};

use crate::services::agents::chat::{ChatHistory, ChatMessage, ChatPart, ChatRole};
use crate::services::git_worktree::Worktree;

/// The folder in a worktree that holds every session's history.
const HISTORY_FOLDER: &str = "history";
const PROMPTS_FILE: &str = "prompts.md";
const CONVERSATION_FILE: &str = "conversation.md";
const TRANSCRIPT_FILE_NAME: &str = "transcript";

/// What of a session's chat is saved with a commit.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum HistoryOption {
    #[default]
    None,
    /// What the user typed.
    Prompts,
    /// What the user typed and the agent's replies, without its tool calls.
    PromptsAndReplies,
    /// Also the agent's own transcript file, as it wrote it.
    Full,
}

/// The folder's name: the date, sortable, then the branch, `2026-12-03-cr-Artifacts`.
/// A `/` in a branch name becomes `-`.
pub fn folder_name(date: NaiveDate, branch: &str) -> String {
    format!("{}-{}", date.format("%Y-%m-%d"), branch.replace('/', "-"))
}

/// The prompts as Markdown, one section each.
fn prompts_markdown(messages: &[ChatMessage]) -> String {
    let sections: Vec<String> = messages
        .iter()
        .filter(|message| message.is_prompt())
        .map(|message| message_section("Prompt", message))
        .collect();
    format!("# Prompts\n\n{}", sections.join("\n\n"))
}

/// The prompts and the agent's replies as Markdown, in order.
fn conversation_markdown(messages: &[ChatMessage]) -> String {
    let sections: Vec<String> = messages
        .iter()
        .filter_map(|message| match message.role {
            ChatRole::User if message.is_prompt() => Some(message_section("Prompt", message)),
            ChatRole::Assistant => Some(message_section("Reply", message)),
            _ => None,
        })
        .filter(|section| !section.is_empty())
        .collect();
    format!("# Conversation\n\n{}", sections.join("\n\n"))
}

/// `## Prompt · 2026-12-03T19:50:08.854Z`, then the text. Empty when the
/// message has no text, like a reply that only calls tools.
fn message_section(label: &str, message: &ChatMessage) -> String {
    let text: Vec<&str> = message
        .parts
        .iter()
        .filter_map(|part| match part {
            ChatPart::Text { markdown, .. } => Some(markdown.as_str()),
            _ => None,
        })
        .collect();
    if text.is_empty() {
        return String::new();
    }
    let heading = match &message.timestamp {
        Some(timestamp) => format!("## {label} · {timestamp}"),
        None => format!("## {label}"),
    };
    format!("{heading}\n\n{}\n", text.join("\n\n"))
}

/// Saves the chat in `history/<date>-<branch>/` of the worktree as
/// `option` says, and answers the files' paths below the worktree. Saving
/// again on the same day replaces the files, as the chat has only grown.
pub async fn save(
    worktree: &Worktree,
    chat: &ChatHistory,
    option: HistoryOption,
    date: NaiveDate,
) -> Result<Vec<String>, String> {
    if option == HistoryOption::None {
        return Ok(Vec::new());
    }
    let branch = worktree.branch.as_deref().unwrap_or(&worktree.name);
    let relative = PathBuf::from(HISTORY_FOLDER).join(folder_name(date, branch));
    let directory = Path::new(&worktree.path).join(&relative);
    tokio::fs::create_dir_all(&directory)
        .await
        .map_err(|error| format!("Could not make {}: {error}", directory.display()))?;

    let mut files = Vec::new();
    let (file_name, markdown) = match option {
        HistoryOption::Prompts => (PROMPTS_FILE, prompts_markdown(&chat.messages)),
        _ => (CONVERSATION_FILE, conversation_markdown(&chat.messages)),
    };
    write_file(&directory.join(file_name), markdown.as_bytes()).await?;
    files.push(relative.join(file_name));

    if option == HistoryOption::Full {
        let source = Path::new(&chat.path);
        let extension = source
            .extension()
            .and_then(|extension| extension.to_str())
            .unwrap_or("jsonl");
        let file_name = format!("{TRANSCRIPT_FILE_NAME}.{extension}");
        let contents = tokio::fs::read(source)
            .await
            .map_err(|error| format!("Could not read {}: {error}", source.display()))?;
        write_file(&directory.join(&file_name), &contents).await?;
        files.push(relative.join(file_name));
    }
    Ok(files
        .into_iter()
        .map(|path| path.display().to_string())
        .collect())
}

async fn write_file(path: &Path, contents: &[u8]) -> Result<(), String> {
    tokio::fs::write(path, contents)
        .await
        .map_err(|error| format!("Could not write {}: {error}", path.display()))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn message(role: ChatRole, text: &str) -> ChatMessage {
        ChatMessage {
            id: "m".to_string(),
            role,
            timestamp: None,
            note: None,
            parts: vec![ChatPart::Text {
                html: String::new(),
                markdown: text.to_string(),
            }],
        }
    }

    #[test]
    fn names_the_folder_by_date_then_branch() {
        let date = NaiveDate::from_ymd_opt(2026, 12, 3).unwrap();
        assert_eq!(folder_name(date, "cr-Artifacts"), "2026-12-03-cr-Artifacts");
        assert_eq!(folder_name(date, "feature/x"), "2026-12-03-feature-x");
    }

    #[test]
    fn prompts_leave_out_replies() {
        let messages = [
            message(ChatRole::User, "Add a commit action"),
            message(ChatRole::Assistant, "Done"),
        ];
        let markdown = prompts_markdown(&messages);
        assert!(markdown.contains("Add a commit action"));
        assert!(!markdown.contains("Done"));
    }

    #[test]
    fn the_conversation_has_prompts_and_replies_in_order() {
        let messages = [
            message(ChatRole::User, "First"),
            message(ChatRole::Assistant, "Second"),
        ];
        let markdown = conversation_markdown(&messages);
        assert!(markdown.find("First") < markdown.find("Second"));
    }
}
