//! Lexical path handling (no file system access).

/// Joins `path` onto `cwd` and normalises `.` and `..` where that is possible lexically.
/// `None` as cwd means "the directory the command starts in": relative paths stay relative.
pub fn join(cwd: Option<&str>, path: &str) -> String {
    if path.starts_with('/') || path.starts_with('~') || path.starts_with('$') {
        return normalize(path);
    }
    match cwd {
        None | Some("" | ".") => normalize(path),
        Some(c) => normalize(&format!("{}/{}", c.trim_end_matches('/'), path)),
    }
}

/// Removes `.` segments and resolves `..` against preceding segments.
pub fn normalize(path: &str) -> String {
    let absolute = path.starts_with('/');
    let trailing = path.len() > 1 && path.ends_with('/');
    let mut parts: Vec<&str> = Vec::new();
    for seg in path.split('/') {
        match seg {
            "" | "." => {}
            ".." => match parts.last() {
                Some(&p) if p != ".." && p != "~" && !p.starts_with('$') => {
                    parts.pop();
                }
                _ if absolute => {}
                _ => parts.push(".."),
            },
            s => parts.push(s),
        }
    }
    let mut out = parts.join("/");
    if absolute {
        out.insert(0, '/');
    }
    if out.is_empty() {
        return if absolute { "/".into() } else { ".".into() };
    }
    if trailing && !out.ends_with('/') {
        out.push('/');
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn joins() {
        assert_eq!(join(None, "src/a.py"), "src/a.py");
        assert_eq!(join(Some("src"), "a.py"), "src/a.py");
        assert_eq!(join(Some("src"), "../b"), "b");
        assert_eq!(join(Some("src"), "../.."), "..");
        assert_eq!(join(Some("/x/y"), "../z"), "/x/z");
        assert_eq!(join(Some("src"), "/etc/x"), "/etc/x");
        assert_eq!(join(Some("src"), "."), "src");
        assert_eq!(join(None, "./a/./b/"), "a/b/");
        assert_eq!(join(Some("~/dev"), "x"), "~/dev/x");
    }
}
