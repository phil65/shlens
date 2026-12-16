//! What the tests of long and deeply nested commands share.
#![allow(dead_code)]

/// Every view and the JSON of a flow (all of them walk the tree).
pub fn exercise(flow: &shlens::Flow) {
    let _ = (
        flow.steps(),
        flow.render(),
        flow.summary(),
        flow.files(),
        flow.graph(),
        flow.mermaid(),
    );
    serde_json::to_string(flow).expect("serialisable");
}

pub fn chain(n: usize, op: &str) -> String {
    (1..=n)
        .map(|i| format!("c{i}"))
        .collect::<Vec<_>>()
        .join(op)
}

/// `open` n times, `x`, `close` n times.
pub fn nest(open: &str, close: &str, n: usize) -> String {
    format!("{}x{}", open.repeat(n), close.repeat(n))
}

/// `wrap` around `x`, n times, each level quoted for the one outside it (the length grows
/// ninefold per level).
pub fn requote(n: usize, wrap: impl Fn(&str) -> String) -> String {
    let mut code = "x".to_string();
    for _ in 0..n {
        code = wrap(&format!("'{}'", code.replace('\'', "'\\''")));
    }
    code
}

/// Far deeper than any limit, in every way a command can nest.
pub fn deep_shapes() -> Vec<String> {
    let n = 3000;
    vec![
        // Chains and lists.
        chain(n, " && "),
        chain(n, " || "),
        chain(n, " && true || "),
        chain(n, " | "),
        chain(n, "; "),
        format!("({}) && ({})", chain(200, " && "), chain(200, " || ")),
        nest("( a && ", " )", n),
        nest("( a | ", " )", n),
        nest("{ a; b | ", "; }", n),
        // Blocks, with one statement and with several.
        nest("( ", " )", n),
        nest("(", ")", n),
        nest("( a; ", " )", n),
        nest("{ ", "; }", n),
        nest("{ a; ", "; }", n),
        nest("{ ", " & }", n),
        nest("{ ", "; } > f", n),
        // Blocks whose redirects open several files, where the block starts.
        nest("{ cd a; ", "; } > f > g", n),
        nest("while cd a; do ", "; done < i > f 2> g", n),
        format!("{{ {}; }} > f > g", chain(n, " && ")),
        format!("{{ a; }}{}", " > f".repeat(n)),
        format!(
            "{{ {}}}{}",
            "true; ".repeat(n),
            (0..n).map(|i| format!(" > f{i}")).collect::<String>()
        ),
        format!("while f() {{ :; }}; do a; done{}", " > f".repeat(n)),
        requote(7, |code| format!("{{ cd a; sh -c {code} > f; }} > g")),
        // A `<(…)` on a block is a background job in front of it.
        nest("{ ", "; } < <(a)", n),
        nest("while read l; do ", "; done < <(a; b)", n),
        nest("{ a; } < <(", ")", n),
        nest("f() { a; } < <(", ")", n),
        nest("f() { ", "; } < <(a)", n),
        nest("a && b < <(", ")", n),
        nest("(( ", " + $(( 1 )) ))", n),
        nest("! ( ", " )", n),
        nest("( a; ", " ) 2>&1 | tee f", n),
        nest("f() { a; ", "; }", n),
        nest("if a; then ", "; fi", n),
        nest("if a; then b; ", "; fi", n),
        nest("if ", "; then b; fi", n),
        nest("if a; then b; elif ", "; then c; fi", n),
        nest("if a; then b; else c; ", "; fi", n),
        nest("for i in 1; do a; ", "; done", n),
        nest("while ", "; do b; done", n),
        nest("while a; do b; ", "; done", n),
        nest("case x in a) ", ";; esac", n),
        nest("case x in a) b; ", ";; esac", n),
        // `P=x > f; a` is one command in the grammar, two in the flow.
        nest("{ P=x > f; ", "; }", n),
        nest("( P=x > f\n", " )", n),
        format!("echo {}", nest("$(a; P=x > f; echo ", ")", n)),
        requote(7, |code| format!("sh -c {code}; P=x > f")),
        // Descriptors read from the syntax tree (`cat 0< f`), in nested code too.
        format!("{}x", "cat 0< f && ".repeat(n)),
        format!("sh -c \"{}\"", "cat 0< \\\"f\\\"; ".repeat(n)),
        nest("( cat 0", "< f )", n),
        // Words with a `~` in front, quoted and not, as arguments and redirect targets.
        format!(
            "cat {}",
            (0..n * 4)
                .map(|i| format!("'~/a{i}' ~/b{i} "))
                .collect::<String>()
        ),
        format!("cd '~' && rm {}", "\\~/x/*.log ".repeat(n * 4)),
        "echo > '~/f' ".repeat(n),
        // Words tree-sitter-bash can't parse, after and among the words of commands.
        format!("{} ${{x#{{}}{{b,c}}", chain(n, " && ")),
        "cp a ${x#{}{b,c}; ".repeat(n),
        "cat > out${x#{}{b,c} ".repeat(n),
        nest("( cp a ", " ${x#{}{b,c} )", n),
        format!("echo {}", nest("$(cp a ${x#{} ", ")", n)),
        format!("sh -c '{}'", "P=x > f; ".repeat(n)),
        // Substitutions, wherever a word can stand.
        format!("echo {}", nest("$(echo ", ")", n)),
        format!("echo {}", nest("$(a; echo ", ")", n)),
        format!("echo {}", nest("\"$(echo ", ")\"", n)),
        format!("cat {}", nest("<(cat ", ")", n)),
        nest("A=$(", ")", n),
        format!("{} cmd", nest("A=$(B=1 ", ")", n)),
        nest("echo > $(echo ", ")", n),
        nest("cat <<< $(cat ", ")", n),
        nest("for i in $(", "); do a; done", n),
        nest("case $(", ") in a) b;; esac", n),
        nest("[[ -n $(", ") ]]", n),
        nest("echo $(( 1 + $(", ") ))", n),
        nest("echo ${a:-$(", ")}", n),
        nest("a=($(", "))", n),
        format!("cat <<EOF\n{}\nEOF", nest("$(echo ", ")", n)),
        // Heredocs: in substitutions in bodies, many on one line, bodies of `${…}`.
        nest("cat <<EOF\n$(", ")\nEOF", n),
        nest("$(cat <<E\n", "\nE\n)", n),
        format!("{}\n{}", "cat <<A; ".repeat(n), "x\nA\n".repeat(n)),
        format!("cat <<EOF\n{}\nEOF", nest("${a:-", "}", n)),
        format!("cat <<EOF\n{}\nEOF", nest("$(( ", " ))", n)),
        nest("bash <<'E'\n", "\nE", n),
        nest("if a && b; then c; echo $(d && ", "); fi", n),
        nest("a | echo $(b; c | echo ", ")", n),
        // Words and expressions.
        format!("echo {}", nest("${a:-", "}", n)),
        format!("echo $(( {} ))", nest("(", ")", n)),
        format!("[[ {} ]]", nest("( ", " )", n)),
        format!("[[ {}x ]]", "! ".repeat(n)),
        format!("echo {}", nest("{a,", "}", n)),
        // Braces that make no list: a word is read in one pass, however many it holds.
        format!("echo {}", "{".repeat(n * 16)),
        format!("echo {}", nest("{a", "}", n * 8)),
        // Nested code whose words don't map onto the source: braces without a list.
        format!("sh -c 'echo {}'", nest("{", "}", n * 16)),
        format!("echo {}", "\"a\"'b'".repeat(n)),
        // Variables: values that double, a value used n times, values in nested blocks.
        format!("A=aaaaaaaa; {}echo $A", "A=$A$A; ".repeat(n)),
        format!("A={}; echo {}", "x".repeat(4000), "$A".repeat(n)),
        format!("A={}; {}", "x".repeat(4000), "echo \"$A/$A\"; ".repeat(n)),
        format!("{}echo $P", "P=x$P && ".repeat(n)),
        nest("P=x; while a; do echo $P; ", "; P=y; done", n),
        nest("P=x; if a; then echo $P; ", "; else P=y; fi", n),
        nest("P=x; f() { echo $P; ", "; }; f", n),
        format!("{}cmd $a", "a=$a ".repeat(n * 8)),
        format!("{}cmd", "a=1 b=$a ".repeat(n * 4)),
        // Calls of the flow's functions: each runs the body again.
        "f() { f; f; }; f".to_string(),
        "f() { f \"$@\" \"$@\"; }; f a b c".to_string(),
        "f() { cd a; f; cd ..; }; f; f".to_string(),
        format!(
            "{}f0",
            (0..n)
                .map(|i| format!("f{i}() {{ f{}; }}; ", i + 1))
                .collect::<String>()
        ),
        format!(
            "{}f{}",
            (1..n)
                .map(|i| format!("f{i}() {{ f{0}; f{0}; }}; ", i - 1))
                .collect::<String>(),
            n - 1
        ),
        nest("f() { a; ", "; }; f", n),
        nest("f() { f; ", "; }; f", n),
        format!("f() {{ {} }}; f", nest("( a; ", " )", n)),
        format!("f() {{ a; }}; {}", nest("( f; ", " )", n)),
        format!("f() {{ a; }}; {}", nest("$(f; ", ")", n)),
        format!("f() {{ a; }}; echo {}", nest("$(f; echo ", ")", n)),
        requote(7, |code| format!("f() {{ sh -c {code}; }}; f; f")),
        // A definition that doesn't parse alone (its heredoc's body comes after it),
        // called many times: each call costs its parse, charged to the call budget.
        format!(
            "f() {{ {}cat <<E; }}\nx\nE\n{}",
            "echo x; ".repeat(600),
            "( f ); ".repeat(n)
        ),
        // Code handed to another command.
        requote(7, |code| format!("sh -c {code}")),
        requote(7, |code| format!("eval {code}")),
        requote(7, |code| format!("a | xargs -I{{}} sh -c {code}")),
        requote(7, |code| format!("find . -exec sh -c {code} \\;")),
        format!("{}x", "find . -exec ".repeat(n)),
        format!(
            "{}x",
            "find . -execdir sh -c 'find . -ok x {} \\;' \\; -exec ".repeat(n)
        ),
        requote(7, |code| format!("ssh host {code}")),
        requote(7, |code| format!("echo $(sh -c {code}; b)")),
        // Commands the modern tools run: directly (`fd -x`, `just -c`, `watchexec -n`,
        // `hyperfine -N`) or by a shell (`hyperfine`, `watchexec`).
        format!("{}x", "fd -x ".repeat(n)),
        format!("{}x", "fd -x rm {} \\; -x ".repeat(n)),
        format!("{}x", "just -c ".repeat(n)),
        format!("{}x", "watchexec ".repeat(n)),
        format!("{}x", "watchexec -n ".repeat(n)),
        format!("{}x", "watchexec -- fd -x just -c ".repeat(n)),
        format!("hyperfine {}", "'rm x' ".repeat(n)),
        format!("hyperfine -N {}", "'rm x' ".repeat(n)),
        format!("{}x", "hyperfine -N ".repeat(n)),
        requote(7, |code| format!("hyperfine {code}")),
        requote(7, |code| format!("hyperfine {code} {code}")),
        requote(7, |code| format!("hyperfine -p {code} -c {code} x")),
        requote(7, |code| format!("watchexec {code}")),
        requote(7, |code| format!("fd -x sh -c {code}")),
        requote(7, |code| format!("just -c sh -c {code}")),
        format!("{}x", "sudo env timeout 5 nice ".repeat(n)),
        format!("{}a", "time ".repeat(n)),
        format!("{}x", "eval ".repeat(n)),
        format!("{}x", "ssh host ".repeat(n)),
        // ssh runs its words as code on the host, with heredocs as its input.
        requote(7, |code| format!("ssh -o BatchMode=yes deploy@host {code}")),
        requote(7, |code| format!("ssh host \"sudo sh -c {code}\"")),
        format!("{}x", "ssh -t -p 22 host -- ".repeat(n)),
        format!("{}x", "sshpass -p pw ssh host ".repeat(n)),
        format!("ssh host 'bash -s' <<'EOF'\n{}\nEOF", nest("( ", " )", n)),
        format!("ssh host <<'EOF'\n{}\nEOF", chain(n, " && ")),
        format!(
            "ssh host <<'EOF'\n{}\nEOF",
            nest("ssh h2 'bash -s' <<'X'\n", "\nX", 40)
        ),
        format!(
            "{} && ssh host 'bash -s' <<'EOF'\n{}\nEOF",
            chain(100, " && "),
            nest("{ ", "; }", n)
        ),
        format!("ssh host {}", nest("\"$(echo ", ")\"", n)),
        format!("{}x", "bash -c ".repeat(n)),
        format!("{} && sh -c '{}'", chain(100, " && "), chain(200, " && ")),
        format!(
            "{} && eval $(sh -c '{}')",
            chain(100, " || "),
            chain(200, " | ")
        ),
        format!("{}a", "! ".repeat(n)),
        // Unfinished input.
        format!("{}x", "(".repeat(n)),
        format!("{}x", "( ".repeat(n)),
        format!("echo {}x", "$(echo ".repeat(n)),
        format!("echo {}x", "\"$(echo ".repeat(n)),
        format!("{}x", "if a; then ".repeat(n)),
        format!("{} (", chain(n, " && ")),
        format!("( {}", chain(n, " && ")),
    ]
}
