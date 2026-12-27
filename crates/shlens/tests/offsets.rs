//! Spans in the JSON for the bindings count in the units of the host language.

use shlens::Offsets;

const SRC: &str = "echo \"Grüße 🎉\" && rm -rf build/ä && sh -c 'ls ö | head -3'";

fn steps(offsets: Offsets) -> Vec<(String, usize, usize)> {
    let json = shlens::analyze_json(SRC, None, offsets);
    let v: serde_json::Value = serde_json::from_str(&json).unwrap();
    assert_eq!(v["flow"]["source"], SRC);
    for key in [
        "flow",
        "steps",
        "graph",
        "files",
        "change_targets",
        "summary",
        "render",
        "mermaid",
    ] {
        assert!(!v[key].is_null(), "missing {key}");
    }
    v["steps"]
        .as_array()
        .unwrap()
        .iter()
        .map(|s| {
            (
                s["text"].as_str().unwrap().to_string(),
                s["span"]["start"].as_u64().unwrap() as usize,
                s["span"]["end"].as_u64().unwrap() as usize,
            )
        })
        .collect()
}

#[test]
fn bytes_for_rust() {
    for (text, start, end) in steps(Offsets::Bytes) {
        assert_eq!(&SRC[start..end], text);
    }
}

#[test]
fn code_points_for_python() {
    let chars: Vec<char> = SRC.chars().collect();
    let all = steps(Offsets::Chars);
    assert_eq!(all.len(), 5);
    for (text, start, end) in all {
        assert_eq!(chars[start..end].iter().collect::<String>(), text);
    }
}

#[test]
fn utf16_units_for_javascript() {
    let units: Vec<u16> = SRC.encode_utf16().collect();
    for (text, start, end) in steps(Offsets::Utf16) {
        assert_eq!(String::from_utf16(&units[start..end]).unwrap(), text);
    }
}

#[test]
fn every_span_is_converted() {
    // Words, redirects, embedded code and blocks carry spans too: none may point past
    // the end of the string as the host language counts it.
    let src =
        "cat <<'EOF' > \"ü.txt\"\nä $(date)\nEOF\nfor f in ä ö; do python3 -c 'print(\"ü\")'; done";
    let json = shlens::analyze_json(src, None, Offsets::Chars);
    let v: serde_json::Value = serde_json::from_str(&json).unwrap();
    let len = src.chars().count() as u64;
    fn check(v: &serde_json::Value, len: u64, seen: &mut usize) {
        match v {
            serde_json::Value::Object(o) => {
                if let (Some(s), Some(e), 2) = (o.get("start"), o.get("end"), o.len()) {
                    let (s, e) = (s.as_u64().unwrap(), e.as_u64().unwrap());
                    assert!(s <= e && e <= len, "span {s}..{e} beyond {len}");
                    *seen += 1;
                }
                o.values().for_each(|x| check(x, len, seen));
            }
            serde_json::Value::Array(a) => a.iter().for_each(|x| check(x, len, seen)),
            _ => {}
        }
    }
    let mut seen = 0;
    check(&v, len, &mut seen);
    assert!(seen >= 15, "only {seen} spans");
    // The last word ends where the string ends.
    assert!(json.contains(&format!("\"end\":{len}")));
}
