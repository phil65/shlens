//! `shlens hook`: PreToolUse / BeforeTool hook for agent CLIs.
//!
//! Reads a hook JSON payload from stdin, describes the shell command, and prints
//! `{"systemMessage": "..."}` so the agent CLI shows the flow to the user before
//! the command runs. Describes only: never emits allow / deny / ask decisions and
//! never blocks a session (fails open with exit code 0 on non-shell tools, empty
//! input, or malformed JSON).

use std::io::Read;

use clap::ValueEnum;
use serde::Serialize;
use serde_json::Value;

use crate::Direction;

#[derive(Clone, Copy, Debug, PartialEq, Eq, ValueEnum)]
pub(crate) enum HookFormat {
    /// Indented text tree.
    Tree,
    /// One line.
    Summary,
    /// A Mermaid flowchart.
    Mermaid,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, ValueEnum)]
pub(crate) enum HookClient {
    /// Claude Code (`~/.claude/settings.json`).
    Claude,
    /// Gemini CLI (`~/.gemini/settings.json`).
    Gemini,
    /// OpenAI Codex (`~/.codex/hooks.json`).
    Codex,
}

#[derive(Serialize)]
struct HookOutput {
    #[serde(rename = "systemMessage")]
    system_message: String,
}

/// Runs `shlens hook`; always exits 0 (fails open so a hook never breaks the session).
pub(crate) fn run(
    format: HookFormat,
    direction: Direction,
    print_config: Option<HookClient>,
) -> i32 {
    if let Some(client) = print_config {
        println!("{}", config_snippet(client, format, direction));
        return 0;
    }
    let mut input = String::new();
    if std::io::stdin().read_to_string(&mut input).is_err() {
        return 0;
    }
    if let Some(out) = process(&input, format, direction) {
        println!("{out}");
    }
    0
}

/// Processes a hook JSON payload and returns the compact hook JSON response,
/// or `None` when the payload should be ignored (no-op).
pub(crate) fn process(input: &str, format: HookFormat, direction: Direction) -> Option<String> {
    let value: Value = serde_json::from_str(input).ok()?;
    let obj = value.as_object()?;

    if let Some(tool_name) = obj.get("tool_name") {
        let name = tool_name.as_str()?;
        if !is_shell_tool(name) {
            return None;
        }
    }

    let command = obj
        .get("tool_input")?
        .as_object()?
        .get("command")?
        .as_str()?;
    if command.trim().is_empty() {
        return None;
    }

    let cwd = obj
        .get("cwd")
        .and_then(Value::as_str)
        .filter(|s| !s.is_empty());

    let flow = shlens::parse_with(command.trim_end_matches('\n'), cwd);
    let message = match format {
        HookFormat::Tree => flow.render().trim_end().to_string(),
        HookFormat::Summary => flow.summary(),
        HookFormat::Mermaid => {
            if flow.steps().is_empty() && flow.complete {
                String::new()
            } else {
                flow.mermaid_with(direction.into()).trim_end().to_string()
            }
        }
    };
    if message.is_empty() {
        return None;
    }

    let output = serde_json::to_string(&HookOutput {
        system_message: message,
    });
    Some(crate::escaped(&output.expect("serialisable")))
}

/// Returns a ready-to-paste hook configuration snippet for `client`.
pub(crate) fn config_snippet(
    client: HookClient,
    format: HookFormat,
    direction: Direction,
) -> String {
    #[derive(Serialize)]
    struct CommandHook {
        r#type: &'static str,
        command: String,
    }
    #[derive(Serialize)]
    struct MatcherEntry {
        matcher: &'static str,
        hooks: [CommandHook; 1],
    }
    #[derive(Serialize)]
    struct PreToolUseHooks {
        #[serde(rename = "PreToolUse")]
        pre_tool_use: [MatcherEntry; 1],
    }
    #[derive(Serialize)]
    struct BeforeToolHooks {
        #[serde(rename = "BeforeTool")]
        before_tool: [MatcherEntry; 1],
    }
    #[derive(Serialize)]
    struct Settings<T> {
        hooks: T,
    }

    let command = hook_command(format, direction);
    match client {
        HookClient::Claude | HookClient::Codex => {
            let config = Settings {
                hooks: PreToolUseHooks {
                    pre_tool_use: [MatcherEntry {
                        matcher: "Bash",
                        hooks: [CommandHook {
                            r#type: "command",
                            command,
                        }],
                    }],
                },
            };
            serde_json::to_string_pretty(&config).expect("serialisable")
        }
        HookClient::Gemini => {
            let config = Settings {
                hooks: BeforeToolHooks {
                    before_tool: [MatcherEntry {
                        matcher: "run_shell_command",
                        hooks: [CommandHook {
                            r#type: "command",
                            command,
                        }],
                    }],
                },
            };
            serde_json::to_string_pretty(&config).expect("serialisable")
        }
    }
}

fn hook_command(format: HookFormat, direction: Direction) -> String {
    match format {
        HookFormat::Tree => "shlens hook".to_string(),
        HookFormat::Summary => "shlens hook -f summary".to_string(),
        HookFormat::Mermaid => match direction {
            Direction::Td => "shlens hook -f mermaid".to_string(),
            Direction::Lr => "shlens hook -f mermaid --direction lr".to_string(),
        },
    }
}

fn is_shell_tool(name: &str) -> bool {
    matches!(name, "Bash" | "run_shell_command")
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn parse_system_message(out: Option<String>) -> String {
        let json_str = out.expect("expected hook JSON output");
        let v: Value = serde_json::from_str(&json_str).expect("valid JSON");
        let obj = v.as_object().expect("JSON object");
        assert_eq!(
            obj.len(),
            1,
            "only systemMessage should be emitted: {obj:?}"
        );
        assert!(
            !obj.contains_key("hookSpecificOutput") && !obj.contains_key("permissionDecision"),
            "hook must never emit permission decisions"
        );
        obj.get("systemMessage")
            .and_then(Value::as_str)
            .expect("systemMessage string")
            .to_string()
    }

    #[test]
    fn claude_code_bash_single_command() {
        let payload = r#"{
            "session_id": "sess_1",
            "transcript_path": "/tmp/transcript.jsonl",
            "cwd": "/repo",
            "permission_mode": "default",
            "hook_event_name": "PreToolUse",
            "tool_name": "Bash",
            "tool_input": {
                "command": "pytest tests/test_api.py",
                "description": "Run API tests"
            },
            "tool_use_id": "toolu_01"
        }"#;
        let msg = parse_system_message(process(payload, HookFormat::Tree, Direction::Td));
        assert_eq!(msg, "① run the tests in tests/test_api.py");
    }

    #[test]
    fn claude_code_bash_chained_and_piped() {
        let payload = json!({
            "hook_event_name": "PreToolUse",
            "tool_name": "Bash",
            "cwd": "/repo",
            "tool_input": {
                "command": "cd src && rg -l 'old_name' | xargs sed -i 's/old_name/new_name/g'"
            }
        })
        .to_string();
        let tree = parse_system_message(process(&payload, HookFormat::Tree, Direction::Td));
        assert_eq!(
            tree,
            concat!(
                "in src\n",
                "① search /repo/src for `old_name`, list matching files\n",
                "  → replace `old_name` with `new_name` in each listed file",
            )
        );
        let summary = parse_system_message(process(&payload, HookFormat::Summary, Direction::Td));
        assert_eq!(summary, "search for `old_name`, replace `old_name`");
    }

    #[test]
    fn multiline_heredoc_command() {
        let payload = json!({
            "hook_event_name": "PreToolUse",
            "tool_name": "Bash",
            "tool_input": {
                "command": "cat <<'EOF' > notes.txt\nhello\nworld\nEOF\n"
            }
        })
        .to_string();
        let msg = parse_system_message(process(&payload, HookFormat::Tree, Direction::Td));
        assert!(msg.contains("notes.txt"), "unexpected message: {msg}");
    }

    #[test]
    fn gemini_before_tool_shell_command() {
        let payload = json!({
            "hook_event_name": "BeforeTool",
            "tool_name": "run_shell_command",
            "cwd": "/repo",
            "tool_input": {
                "command": "git status"
            }
        })
        .to_string();
        let msg = parse_system_message(process(&payload, HookFormat::Summary, Direction::Td));
        assert_eq!(msg, "git status");
    }

    #[test]
    fn mermaid_formats() {
        let payload = json!({
            "tool_name": "Bash",
            "tool_input": {
                "command": "cat a.txt | wc -l"
            }
        })
        .to_string();
        let td = parse_system_message(process(&payload, HookFormat::Mermaid, Direction::Td));
        assert!(td.starts_with("flowchart TD\n"));
        let lr = parse_system_message(process(&payload, HookFormat::Mermaid, Direction::Lr));
        assert!(lr.starts_with("flowchart LR\n"));
    }

    #[test]
    fn non_bash_tools_are_ignored() {
        for tool in ["Read", "Edit", "Write", "Grep", "Glob", "mcp__lldb__exec"] {
            let payload = json!({
                "hook_event_name": "PreToolUse",
                "tool_name": tool,
                "tool_input": {
                    "command": "echo should not run",
                    "file_path": "/tmp/a.txt"
                }
            })
            .to_string();
            assert_eq!(
                process(&payload, HookFormat::Tree, Direction::Td),
                None,
                "tool {tool} should be ignored"
            );
        }
    }

    #[test]
    fn missing_or_invalid_inputs_fail_open() {
        let cases = [
            "",
            "   \n\t ",
            "{not valid json",
            "[]",
            "null",
            "\"hello\"",
            "42",
            "{}",
            r#"{"tool_name": "Bash"}"#,
            r#"{"tool_name": "Bash", "tool_input": null}"#,
            r#"{"tool_name": "Bash", "tool_input": {}}"#,
            r#"{"tool_name": "Bash", "tool_input": {"command": 123}}"#,
            r#"{"tool_name": "Bash", "tool_input": {"command": ""}}"#,
            r#"{"tool_name": "Bash", "tool_input": {"command": "   \n  "}}"#,
            r##"{"tool_name": "Bash", "tool_input": {"command": "# just a comment"}}"##,
            r#"{"tool_name": null, "tool_input": {"command": "ls"}}"#,
        ];
        for input in cases {
            for format in [HookFormat::Tree, HookFormat::Summary, HookFormat::Mermaid] {
                assert_eq!(
                    process(input, format, Direction::Td),
                    None,
                    "input {input:?} with {format:?} should be a no-op"
                );
            }
        }
    }

    #[test]
    fn missing_tool_name_with_command_still_works() {
        let payload = r#"{"tool_input": {"command": "ls -la"}}"#;
        let msg = parse_system_message(process(payload, HookFormat::Summary, Direction::Td));
        assert!(!msg.is_empty());
    }

    #[test]
    fn non_string_or_empty_cwd_is_tolerated() {
        for cwd in [json!(null), json!(""), json!(123)] {
            let payload = json!({
                "tool_name": "Bash",
                "cwd": cwd,
                "tool_input": {"command": "ls"}
            })
            .to_string();
            assert!(process(&payload, HookFormat::Tree, Direction::Td).is_some());
        }
    }

    #[test]
    fn incomplete_command_still_emits_valid_json() {
        let payload = json!({
            "tool_name": "Bash",
            "tool_input": {"command": "grep -rn foo src && echo \"unterminated"}
        })
        .to_string();
        let msg = parse_system_message(process(&payload, HookFormat::Tree, Direction::Td));
        assert!(msg.contains("(incomplete)"), "unexpected message: {msg}");
    }

    #[test]
    fn config_snippets_are_valid_json() {
        let claude: Value = serde_json::from_str(&config_snippet(
            HookClient::Claude,
            HookFormat::Tree,
            Direction::Td,
        ))
        .unwrap();
        assert_eq!(claude["hooks"]["PreToolUse"][0]["matcher"], "Bash");
        assert_eq!(
            claude["hooks"]["PreToolUse"][0]["hooks"][0]["command"],
            "shlens hook"
        );

        let claude_summary: Value = serde_json::from_str(&config_snippet(
            HookClient::Claude,
            HookFormat::Summary,
            Direction::Td,
        ))
        .unwrap();
        assert_eq!(
            claude_summary["hooks"]["PreToolUse"][0]["hooks"][0]["command"],
            "shlens hook -f summary"
        );

        let claude_mermaid_lr: Value = serde_json::from_str(&config_snippet(
            HookClient::Claude,
            HookFormat::Mermaid,
            Direction::Lr,
        ))
        .unwrap();
        assert_eq!(
            claude_mermaid_lr["hooks"]["PreToolUse"][0]["hooks"][0]["command"],
            "shlens hook -f mermaid --direction lr"
        );

        let gemini: Value = serde_json::from_str(&config_snippet(
            HookClient::Gemini,
            HookFormat::Tree,
            Direction::Td,
        ))
        .unwrap();
        assert_eq!(
            gemini["hooks"]["BeforeTool"][0]["matcher"],
            "run_shell_command"
        );
        assert_eq!(
            gemini["hooks"]["BeforeTool"][0]["hooks"][0]["command"],
            "shlens hook"
        );

        let codex: Value = serde_json::from_str(&config_snippet(
            HookClient::Codex,
            HookFormat::Tree,
            Direction::Td,
        ))
        .unwrap();
        assert_eq!(codex["hooks"]["PreToolUse"][0]["matcher"], "Bash");
    }
}
