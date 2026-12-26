//! Integration tests for `shlens hook` via the compiled `shlens` binary.

use std::io::Write;
use std::process::{Command, Output, Stdio};

use serde_json::{Value, json};

fn run_shlens(args: &[&str], stdin_bytes: &[u8]) -> Output {
    let mut child = Command::new(env!("CARGO_BIN_EXE_shlens"))
        .args(args)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("spawn shlens binary");
    child
        .stdin
        .take()
        .expect("stdin pipe")
        .write_all(stdin_bytes)
        .expect("write stdin");
    child.wait_with_output().expect("wait for shlens")
}

fn assert_hook_message(output: &Output) -> String {
    assert_eq!(
        output.status.code(),
        Some(0),
        "expected exit 0, stderr: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert!(
        output.stderr.is_empty(),
        "expected empty stderr, got: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    let stdout = std::str::from_utf8(&output.stdout).expect("utf-8 stdout");
    let trimmed = stdout.trim_end_matches('\n');
    assert!(
        trimmed.starts_with('{') && trimmed.ends_with('}') && !trimmed.contains('\n'),
        "hook stdout must be a single compact JSON object line, got: {stdout:?}"
    );
    let v: Value = serde_json::from_str(trimmed).expect("valid JSON on stdout");
    let obj = v.as_object().expect("JSON object");
    assert_eq!(
        obj.len(),
        1,
        "hook output must contain only systemMessage, got: {obj:?}"
    );
    assert!(
        !obj.contains_key("hookSpecificOutput")
            && !obj.contains_key("permissionDecision")
            && !obj.contains_key("decision"),
        "hook output must never make allow/deny decisions"
    );
    let msg = obj
        .get("systemMessage")
        .and_then(Value::as_str)
        .expect("systemMessage string");
    assert!(!msg.is_empty(), "systemMessage must not be empty");
    msg.to_string()
}

fn assert_noop(output: &Output) {
    assert_eq!(
        output.status.code(),
        Some(0),
        "expected exit 0, stderr: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert!(
        output.stdout.is_empty(),
        "expected empty stdout, got: {}",
        String::from_utf8_lossy(&output.stdout)
    );
    assert!(
        output.stderr.is_empty(),
        "expected empty stderr, got: {}",
        String::from_utf8_lossy(&output.stderr)
    );
}

#[test]
fn claude_code_pre_tool_use_single_command() {
    let payload = json!({
        "session_id": "abc123",
        "transcript_path": "/home/user/.claude/projects/demo/transcript.jsonl",
        "cwd": "/home/user/demo",
        "permission_mode": "default",
        "hook_event_name": "PreToolUse",
        "tool_name": "Bash",
        "tool_input": {
            "command": "npm test",
            "description": "Run test suite",
            "timeout": 120000
        },
        "tool_use_id": "toolu_01ABC"
    })
    .to_string();

    let out = run_shlens(&["hook"], payload.as_bytes());
    let msg = assert_hook_message(&out);
    assert_eq!(msg, "① run the package script `test`");

    let out_tree = run_shlens(&["hook", "-f", "tree"], payload.as_bytes());
    assert_eq!(assert_hook_message(&out_tree), msg);
}

#[test]
fn claude_code_pre_tool_use_chained_piped_flow() {
    let payload = json!({
        "hook_event_name": "PreToolUse",
        "tool_name": "Bash",
        "cwd": "/repo",
        "tool_input": {
            "command": "cd src && rg -l 'old_name' | xargs sed -i 's/old_name/new_name/g' && cat out.json | jq '.items[].id'"
        }
    })
    .to_string();

    let tree = assert_hook_message(&run_shlens(&["hook"], payload.as_bytes()));
    assert_eq!(
        tree,
        "\
in src
① search /repo/src for `old_name`, list matching files
  → replace `old_name` with `new_name` in each listed file
② then read out.json
  → query JSON: `.items[].id`"
    );

    let summary = assert_hook_message(&run_shlens(&["hook", "-f", "summary"], payload.as_bytes()));
    assert_eq!(
        summary,
        "search for `old_name`, replace `old_name`, read out.json, query JSON `.items[].id`"
    );
}

#[test]
fn claude_code_pre_tool_use_multiline_heredoc() {
    let payload = json!({
        "hook_event_name": "PreToolUse",
        "tool_name": "Bash",
        "tool_input": {
            "command": "python3 - <<'PY'\nimport json\nprint(json.dumps({'ok': True}))\nPY\n"
        }
    })
    .to_string();

    let msg = assert_hook_message(&run_shlens(&["hook"], payload.as_bytes()));
    assert!(msg.contains("Python"), "unexpected message: {msg}");
}

#[test]
fn gemini_cli_before_tool_payload() {
    let payload = json!({
        "session_id": "sess_1",
        "cwd": "/repo",
        "hook_event_name": "BeforeTool",
        "tool_name": "run_shell_command",
        "tool_input": {
            "command": "cat a.txt | wc -l"
        }
    })
    .to_string();

    let summary = assert_hook_message(&run_shlens(&["hook", "-f", "summary"], payload.as_bytes()));
    assert_eq!(summary, "read a.txt, count lines");
}

#[test]
fn mermaid_format_and_direction() {
    let payload = json!({
        "hook_event_name": "PreToolUse",
        "tool_name": "Bash",
        "tool_input": {
            "command": "cat a.txt | wc -l || echo failed"
        }
    })
    .to_string();

    let td = assert_hook_message(&run_shlens(&["hook", "-f", "mermaid"], payload.as_bytes()));
    assert!(td.starts_with("flowchart TD\n"), "got: {td}");

    let lr = assert_hook_message(&run_shlens(
        &["hook", "-f", "mermaid", "--direction", "lr"],
        payload.as_bytes(),
    ));
    assert!(lr.starts_with("flowchart LR\n"), "got: {lr}");
}

#[test]
fn non_bash_tool_is_noop() {
    let payload = json!({
        "hook_event_name": "PreToolUse",
        "tool_name": "Write",
        "tool_input": {
            "file_path": "/repo/a.txt",
            "content": "hello"
        }
    })
    .to_string();

    assert_noop(&run_shlens(&["hook"], payload.as_bytes()));
}

#[test]
fn empty_invalid_and_non_utf8_stdin_fail_open() {
    let payloads: &[&[u8]] = &[
        b"",
        b"   \n",
        b"{not json",
        b"[1, 2, 3]",
        b"null",
        br#"{"tool_name":"Bash"}"#,
        br#"{"tool_name":"Bash","tool_input":{}}"#,
        br#"{"tool_name":"Bash","tool_input":{"command":""}}"#,
        br#"{"tool_name":"Bash","tool_input":{"command":"   \n  "}}"#,
        br##"{"tool_name":"Bash","tool_input":{"command":"# comment"}}"##,
        &[0xff, 0xfe, 0x00, 0x80],
    ];
    for payload in payloads {
        assert_noop(&run_shlens(&["hook"], payload));
    }
}

#[test]
fn print_config_for_all_clients_and_formats() {
    let out = run_shlens(&["hook", "--print-config"], b"");
    assert_eq!(out.status.code(), Some(0));
    let v: Value = serde_json::from_slice(&out.stdout).expect("valid JSON");
    assert_eq!(v["hooks"]["PreToolUse"][0]["matcher"], "Bash");
    assert_eq!(v["hooks"]["PreToolUse"][0]["hooks"][0]["type"], "command");
    assert_eq!(
        v["hooks"]["PreToolUse"][0]["hooks"][0]["command"],
        "shlens hook"
    );

    let out = run_shlens(&["hook", "-f", "summary", "--print-config", "claude"], b"");
    assert_eq!(out.status.code(), Some(0));
    let v: Value = serde_json::from_slice(&out.stdout).expect("valid JSON");
    assert_eq!(
        v["hooks"]["PreToolUse"][0]["hooks"][0]["command"],
        "shlens hook -f summary"
    );

    let out = run_shlens(
        &[
            "hook",
            "--print-config",
            "gemini",
            "-f",
            "mermaid",
            "--direction",
            "lr",
        ],
        b"",
    );
    assert_eq!(out.status.code(), Some(0));
    let v: Value = serde_json::from_slice(&out.stdout).expect("valid JSON");
    assert_eq!(v["hooks"]["BeforeTool"][0]["matcher"], "run_shell_command");
    assert_eq!(
        v["hooks"]["BeforeTool"][0]["hooks"][0]["command"],
        "shlens hook -f mermaid --direction lr"
    );

    let out = run_shlens(&["hook", "--print-config", "codex"], b"");
    assert_eq!(out.status.code(), Some(0));
    let v: Value = serde_json::from_slice(&out.stdout).expect("valid JSON");
    assert_eq!(v["hooks"]["PreToolUse"][0]["matcher"], "Bash");
}

#[test]
fn invalid_flag_exits_with_usage_error() {
    let out = run_shlens(&["hook", "-f", "unknown-format"], b"");
    assert_eq!(out.status.code(), Some(2));
}

#[test]
fn output_shows_control_characters() {
    let command = "rm a\u{1b}[2Kb c\u{202e}d e\u{9b}f";
    let input = json!({ "tool_name": "Bash", "tool_input": { "command": command } });
    for format in ["tree", "summary"] {
        let out = run_shlens(&["hook", "-f", format], input.to_string().as_bytes());
        let message = assert_hook_message(&out);
        assert!(
            message.contains(r"a\x1b[2Kb") && message.contains(r"c\u{202e}d"),
            "{message}"
        );
    }
    // The JSON has the same data in ASCII escapes.
    let out = run_shlens(&["explain", "-f", "json", command], b"");
    let text = String::from_utf8(out.stdout).unwrap();
    assert!(text.chars().all(|c| c == '\n' || !c.is_control()));
    assert!(text.contains(r"c\u202ed e\u009bf"), "{text}");
    let v: Value = serde_json::from_str(&text).unwrap();
    assert_eq!(v["source"], command);
}
