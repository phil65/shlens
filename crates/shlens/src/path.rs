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

/// Removes `.` segments and resolves `..` against preceding segments. A `~` that ends up
/// in front without having been there is a folder of that name (bash expands one only at
/// the start of a word): it keeps a `./` (`./~/x`).
pub fn normalize(path: &str) -> String {
    let absolute = path.starts_with('/');
    let home = path.starts_with('~');
    let trailing = path.len() > 1 && path.ends_with('/');
    let mut parts: Vec<&str> = Vec::new();
    for seg in path.split('/') {
        match seg {
            "" | "." => {}
            ".." => match parts.last() {
                Some(&p) if p != ".." && !(home && parts.len() == 1) && !p.starts_with('$') => {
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
    if !absolute && !home && out.starts_with('~') {
        out.insert_str(0, "./");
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
        // A folder named `~`, not the home folder.
        assert_eq!(join(None, "./~/x"), "./~/x");
        assert_eq!(join(Some("./~"), "x"), "./~/x");
        assert_eq!(join(Some("a"), "../~"), "./~");
        assert_eq!(join(Some("/w"), "./~"), "/w/~");
        assert_eq!(join(Some("~"), "./~"), "~/~");
        // Home prefixes (`~` and `~user`) are never popped by `..`, while a literal `./~`
        // or a subfolder named `~` inside `$HOME` is.
        assert_eq!(normalize("~/.."), "~/..");
        assert_eq!(normalize("~alice/.."), "~alice/..");
        assert_eq!(normalize("~alice/../secrets"), "~alice/../secrets");
        assert_eq!(normalize("~alice/sub/.."), "~alice");
        assert_eq!(normalize("~alice/sub/../.."), "~alice/..");
        assert_eq!(join(Some("~alice"), "../foo"), "~alice/../foo");
        assert_eq!(normalize("./~/.."), ".");
        assert_eq!(normalize("~/~/.."), "~");
    }
}
