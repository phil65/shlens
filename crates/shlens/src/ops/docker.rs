//! `docker` and `podman` subcommands and Compose (`docker compose`, `docker-compose`),
//! with the option tables of `docker <command> --help`. The command a container runs
//! (`docker exec C cmd`, `docker run IMAGE cmd`) is quoted, not parsed: its paths are
//! inside the container, not files of this machine. Local files are the build context
//! and Dockerfile, bind mounts, env files, Compose files and the local side of `docker cp`.

use super::system::{help_op, shown, signal, split_known, version_op};
use super::{Args, Cx, OpExt, Stdin, file_name, list, op, q};
use crate::ir::{Category, Operation, Target, Word};

pub(super) fn describe(cx: &Cx) -> Option<Operation> {
    let tool = match cx.name {
        "docker" | "docker-compose" => "docker",
        "podman" | "podman-compose" => "podman",
        _ => return None,
    };
    let remote = cx.cmd.env.iter().any(|a| {
        matches!(
            a.name.as_str(),
            "DOCKER_HOST" | "DOCKER_CONTEXT" | "CONTAINER_HOST"
        )
    });
    let d = D {
        cx,
        tool,
        remote,
        inputs: Vec::new(),
    };
    if cx.name.ends_with("-compose") {
        return compose(d, cx.args);
    }
    docker(d)
}

/// What every handler needs: the command, the tool, and whether the daemon may be on
/// another machine (bind mounts are then its paths, not ours).
struct D<'a> {
    cx: &'a Cx<'a>,
    tool: &'static str,
    remote: bool,
    /// Files read before the subcommand (Compose's `-f` and `--env-file`).
    inputs: Vec<Target>,
}

const GLOBAL_VALUE: &[&str] = &[
    "--config",
    "-c",
    "--context",
    "-H",
    "--host",
    "-l",
    "--log-level",
    "--tlscacert",
    "--tlscert",
    "--tlskey",
];

const GLOBAL_SWITCHES: &[&str] = &[
    "-D",
    "--debug",
    "--tls",
    "--tlsverify",
    "-v",
    "--version",
    "-h",
    "--help",
];

const COMPOSE_SWITCHES: &[&str] = &[
    "--all-resources",
    "--compatibility",
    "--dry-run",
    "-v",
    "--version",
    "-h",
    "--help",
];

/// The switches of `run`, `create` and `exec` (`docker run --help`).
fn docker_switches(sub: &str) -> &'static [&'static str] {
    match sub {
        "run" | "create" => &[
            "-d",
            "--detach",
            "--disable-content-trust",
            "--help",
            "--init",
            "-i",
            "--interactive",
            "--no-healthcheck",
            "--oom-kill-disable",
            "--privileged",
            "-P",
            "--publish-all",
            "-q",
            "--quiet",
            "--read-only",
            "--rm",
            "--sig-proxy",
            "-t",
            "--tty",
            "--use-api-socket",
        ],
        _ => &[
            "-d",
            "--detach",
            "-i",
            "--interactive",
            "--privileged",
            "-t",
            "--tty",
            "-h",
            "--help",
        ],
    }
}

const COMPOSE_RUN_SWITCHES: &[&str] = &[
    "--build",
    "-d",
    "--detach",
    "--dry-run",
    "-i",
    "--interactive",
    "-T",
    "--no-TTY",
    "--no-deps",
    "-q",
    "--quiet",
    "--quiet-build",
    "--quiet-pull",
    "--remove-orphans",
    "--rm",
    "-P",
    "--service-ports",
    "--use-aliases",
    "-h",
    "--help",
];

const COMPOSE_EXEC_SWITCHES: &[&str] = &[
    "-d",
    "--detach",
    "--dry-run",
    "-T",
    "--no-tty",
    "--privileged",
    "-h",
    "--help",
];

const COMPOSE_VALUE: &[&str] = &[
    "--ansi",
    "--env-file",
    "-f",
    "--file",
    "--parallel",
    "--profile",
    "--progress",
    "--project-directory",
    "-p",
    "--project-name",
];

const RUN_VALUE: &[&str] = &[
    "--add-host",
    "--annotation",
    "-a",
    "--attach",
    "--blkio-weight",
    "--blkio-weight-device",
    "--cap-add",
    "--cap-drop",
    "--cgroup-parent",
    "--cgroupns",
    "--cidfile",
    "--cpu-period",
    "--cpu-quota",
    "--cpu-rt-period",
    "--cpu-rt-runtime",
    "-c",
    "--cpu-shares",
    "--cpus",
    "--cpuset-cpus",
    "--cpuset-mems",
    "--detach-keys",
    "--device",
    "--device-cgroup-rule",
    "--device-read-bps",
    "--device-read-iops",
    "--device-write-bps",
    "--device-write-iops",
    "--dns",
    "--dns-option",
    "--dns-search",
    "--domainname",
    "--entrypoint",
    "-e",
    "--env",
    "--env-file",
    "--expose",
    "--gpus",
    "--group-add",
    "--health-cmd",
    "--health-interval",
    "--health-retries",
    "--health-start-interval",
    "--health-start-period",
    "--health-timeout",
    "-h",
    "--hostname",
    "--ip",
    "--ip6",
    "--ipc",
    "--isolation",
    "--kernel-memory",
    "-l",
    "--label",
    "--label-file",
    "--link",
    "--link-local-ip",
    "--log-driver",
    "--log-opt",
    "--mac-address",
    "-m",
    "--memory",
    "--memory-reservation",
    "--memory-swap",
    "--memory-swappiness",
    "--mount",
    "--name",
    "--network",
    "--network-alias",
    "--oom-score-adj",
    "--pid",
    "--pids-limit",
    "--platform",
    "-p",
    "--publish",
    "--pull",
    "--restart",
    "--runtime",
    "--security-opt",
    "--shm-size",
    "--stop-signal",
    "--stop-timeout",
    "--storage-opt",
    "--sysctl",
    "--tmpfs",
    "--ulimit",
    "-u",
    "--user",
    "--userns",
    "--uts",
    "-v",
    "--volume",
    "--volume-driver",
    "--volumes-from",
    "-w",
    "--workdir",
    // Hidden aliases and Windows-only options (docker/cli `opts.go`).
    "--net",
    "--net-alias",
    "--dns-opt",
    "--cpu-count",
    "--cpu-percent",
    "--io-maxbandwidth",
    "--io-maxiops",
];

const EXEC_VALUE: &[&str] = &[
    "--detach-keys",
    "-e",
    "--env",
    "--env-file",
    "-u",
    "--user",
    "-w",
    "--workdir",
];

const BUILD_VALUE: &[&str] = &[
    "--add-host",
    "--allow",
    "--annotation",
    "--attest",
    "--build-arg",
    "--build-context",
    "--builder",
    "--cache-from",
    "--cache-to",
    "--call",
    "--cgroup-parent",
    "-f",
    "--file",
    "--iidfile",
    "--label",
    "--metadata-file",
    "--network",
    "--no-cache-filter",
    "-o",
    "--output",
    "--platform",
    "--progress",
    "--provenance",
    "--sbom",
    "--secret",
    "--shm-size",
    "--ssh",
    "-t",
    "--tag",
    "--target",
    "--ulimit",
];

const COMPOSE_RUN_VALUE: &[&str] = &[
    "--cap-add",
    "--cap-drop",
    "--entrypoint",
    "-e",
    "--env",
    "--env-from-file",
    "-l",
    "--label",
    "--name",
    "-p",
    "--publish",
    "--pull",
    "-u",
    "--user",
    "-v",
    "--volume",
    "-w",
    "--workdir",
];

const COMPOSE_EXEC_VALUE: &[&str] = &["-e", "--env", "--index", "-u", "--user", "-w", "--workdir"];

/// The value options of a docker subcommand (by its canonical name).
fn docker_table(sub: &str) -> &'static [&'static str] {
    match sub {
        "run" | "create" => RUN_VALUE,
        "exec" => EXEC_VALUE,
        "build" => BUILD_VALUE,
        "ps" => &["-f", "--filter", "--format", "-n", "--last"],
        "images" | "network ls" | "volume ls" | "context ls" => &["-f", "--filter", "--format"],
        "logs" => &["--since", "-n", "--tail", "--until"],
        "inspect" => &["-f", "--format", "--type"],
        "image inspect" | "container inspect" | "network inspect" | "volume inspect" | "info"
        | "version" | "context inspect" => &["-f", "--format"],
        "stats" | "system df" => &["--format"],
        "manifest inspect" => &["--builder", "--format"],
        "events" => &["-f", "--filter", "--format", "--since", "--until"],
        "history" => &["--format", "--platform"],
        "kill" => &["-s", "--signal"],
        "stop" | "restart" => &["-s", "--signal", "-t", "--timeout"],
        "start" | "attach" => &["--detach-keys"],
        "rmi" | "pull" | "push" => &["--platform"],
        "save" => &["-o", "--output", "--platform"],
        "load" => &["-i", "--input", "--platform"],
        "export" => &["-o", "--output"],
        "commit" => &["-a", "--author", "-c", "--change", "-m", "--message"],
        "login" => &["-p", "--password", "-u", "--username"],
        "search" => &["-f", "--filter", "--format", "--limit"],
        "network create" => &[
            "--aux-address",
            "--config-from",
            "-d",
            "--driver",
            "--gateway",
            "--ip-range",
            "--ipam-driver",
            "--ipam-opt",
            "--label",
            "-o",
            "--opt",
            "--scope",
            "--subnet",
        ],
        "network connect" => &[
            "--alias",
            "--driver-opt",
            "--gw-priority",
            "--ip",
            "--ip6",
            "--link",
            "--link-local-ip",
        ],
        "volume create" => &["-d", "--driver", "--label", "-o", "--opt"],
        "system prune" | "image prune" | "container prune" | "network prune" | "volume prune" => {
            &["--filter"]
        }
        "builder prune" => &[
            "--builder",
            "--filter",
            "--max-used-space",
            "--min-free-space",
            "--reserved-space",
            "--keep-storage",
        ],
        _ => &[],
    }
}

/// `docker container ls` → `ps`, `docker image rm` → `rmi`: the canonical subcommand and
/// the words it consumed.
fn resolve(words: &[Word]) -> Option<(&'static str, usize)> {
    let first = words.first()?.text.as_str();
    let second = words.get(1).map(|w| w.text.as_str());
    let two = |name: &'static str| Some((name, 2));
    match (first, second) {
        ("container", Some("ls" | "list" | "ps")) => two("ps"),
        ("container", Some("rm" | "remove")) => two("rm"),
        ("container", Some("prune")) => two("container prune"),
        ("container", Some("inspect")) => two("container inspect"),
        ("container", Some(s)) => Some((top_level(s).filter(|t| CONTAINER.contains(t))?, 2)),
        ("image", Some("ls" | "list")) => two("images"),
        ("image", Some("rm" | "remove")) => two("rmi"),
        ("image", Some("prune")) => two("image prune"),
        ("image", Some("inspect")) => two("image inspect"),
        ("image", Some(s)) => Some((top_level(s).filter(|t| IMAGE.contains(t))?, 2)),
        ("network", Some("ls" | "list")) => two("network ls"),
        ("network", Some("rm" | "remove")) => two("network rm"),
        ("network", Some("create")) => two("network create"),
        ("network", Some("inspect")) => two("network inspect"),
        ("network", Some("prune")) => two("network prune"),
        ("network", Some("connect")) => two("network connect"),
        ("network", Some("disconnect")) => two("network disconnect"),
        ("volume", Some("ls" | "list")) => two("volume ls"),
        ("volume", Some("rm" | "remove")) => two("volume rm"),
        ("volume", Some("create")) => two("volume create"),
        ("volume", Some("inspect")) => two("volume inspect"),
        ("volume", Some("prune")) => two("volume prune"),
        ("system", Some("df")) => two("system df"),
        ("system", Some("events")) => two("events"),
        ("system", Some("info")) => two("info"),
        ("system", Some("prune")) => two("system prune"),
        ("builder", Some("build")) | ("buildx", Some("build" | "b")) => two("build"),
        ("builder" | "buildx", Some("prune")) => two("builder prune"),
        ("buildx", Some("version")) => two("buildx version"),
        ("buildx", Some("ls")) => two("buildx ls"),
        ("buildx", Some("du")) => two("buildx du"),
        ("manifest", Some("inspect")) => two("manifest inspect"),
        ("buildx", Some("imagetools")) if words.get(2).is_some_and(|w| w.text == "inspect") => {
            Some(("manifest inspect", 3))
        }
        ("context", Some("ls" | "list")) => two("context ls"),
        ("context", Some("show")) => two("context show"),
        ("context", Some("use")) => two("context use"),
        ("context", Some("inspect")) => two("context inspect"),
        (s, _) => Some((top_level(s)?, 1)),
    }
}

const CONTAINER: &[&str] = &[
    "attach", "commit", "cp", "create", "diff", "exec", "export", "kill", "logs", "pause", "port",
    "rename", "restart", "run", "start", "stats", "stop", "top", "unpause", "wait",
];

const IMAGE: &[&str] = &["build", "history", "load", "pull", "push", "save", "tag"];

fn top_level(s: &str) -> Option<&'static str> {
    const TOP: &[&str] = &[
        "ps", "images", "logs", "inspect", "stats", "version", "info", "build", "run", "exec",
        "start", "stop", "restart", "rm", "rmi", "kill", "cp", "tag", "pull", "push", "login",
        "logout", "create", "top", "port", "diff", "events", "history", "save", "load", "export",
        "pause", "unpause", "rename", "wait", "attach", "commit", "search",
    ];
    TOP.iter().copied().find(|t| *t == s)
}

/// `--help`, or `-h` where it isn't an option of the subcommand.
fn asks_help(a: &Args, table: &[&str]) -> bool {
    a.flags
        .iter()
        .any(|(f, _)| f == "--help" || (f == "-h" && !table.contains(&"-h")))
}

/// "the container `web`", "the containers `web` and `db`".
fn named(noun: &str, words: &[&Word]) -> String {
    let noun = if words.len() == 1 {
        noun.to_string()
    } else {
        format!("{noun}s")
    };
    format!(
        "the {noun} {}",
        list(words.iter().map(|w| q(&w.text)).collect())
    )
}

/// A part of a word (the source of a mount) as a word of its own.
fn part(w: &Word, text: &str) -> Word {
    Word {
        text: text.to_string(),
        dynamic: w.dynamic,
        glob: false,
        span: w.span,
    }
}

/// A host path in a mount: absolute, relative with `.`, from home or a variable. Other
/// names are named volumes.
fn is_host_path(s: &str) -> bool {
    s.starts_with(['/', '.', '~', '$'])
}

/// The host side of a bind mount and whether it is read-only: `-v SRC:DST[:ro]`,
/// `--mount type=bind,source=SRC,target=DST,readonly`.
fn bind_mounts(a: &Args) -> Vec<(Word, bool)> {
    let mut out = Vec::new();
    for w in a.values(&["-v", "--volume"]) {
        let parts: Vec<&str> = w.text.split(':').collect();
        if parts.len() < 2 || !is_host_path(parts[0]) {
            continue;
        }
        let ro = parts
            .get(2)
            .is_some_and(|o| o.split(',').any(|o| o == "ro" || o == "readonly"));
        out.push((part(w, parts[0]), ro));
    }
    for w in a.values(&["--mount"]) {
        let mut bind = false;
        let mut source = None;
        let mut ro = false;
        for field in w.text.split(',') {
            let (k, v) = field.split_once('=').unwrap_or((field, ""));
            match k {
                "type" => bind = v == "bind",
                "source" | "src" => source = Some(v),
                "readonly" | "ro" => ro = matches!(v, "" | "true" | "1"),
                _ => {}
            }
        }
        if let Some(s) = source.filter(|s| bind && !s.is_empty()) {
            out.push((part(w, s), ro));
        }
    }
    out
}

/// `", input from dump.sql"` and its target, when the command passes a `< file` on to
/// the container.
fn stdin_file(cx: &Cx, passes_stdin: bool) -> Option<(String, Target)> {
    match &cx.io.stdin {
        Stdin::File(f) if passes_stdin && !super::is_device(f) => Some((
            format!(", input from {}", file_name(f)),
            cx.redirect_target(f),
        )),
        _ => None,
    }
}

fn joined(words: &[Word]) -> String {
    words
        .iter()
        .map(|w| w.text.as_str())
        .collect::<Vec<_>>()
        .join(" ")
}

fn docker(mut d: D) -> Option<Operation> {
    let cx = d.cx;
    let (globals, rest) = split_known(cx.args, GLOBAL_VALUE, GLOBAL_SWITCHES)?;
    let g = Args::parse(globals, GLOBAL_VALUE);
    if asks_help(&g, &[]) {
        return Some(help_op(d.tool));
    }
    if rest.is_empty() {
        return g.has(&["-v", "--version"]).then(|| version_op(d.tool));
    }
    d.remote |= g.has(&["-H", "--host", "-c", "--context"]);
    if rest[0].text == "compose" {
        return compose(d, &rest[1..]);
    }
    let (sub, used) = resolve(rest)?;
    let args = &rest[used..];
    let typed: Vec<&str> = std::iter::once(d.tool)
        .chain(rest[..used].iter().map(|w| w.text.as_str()))
        .collect();
    let typed = typed.join(" ");
    let table = docker_table(sub);
    // run/create/exec: options end at the image or container (the rest is the command's).
    let interspersed = !matches!(sub, "run" | "create" | "exec");
    // Their options must all be known: one with a value missing from the table would
    // make that value the image.
    let (opts, after) = if interspersed {
        (args, &[][..])
    } else {
        split_known(args, table, docker_switches(sub))?
    };
    let a = Args::parse(opts, table);
    if asks_help(&a, table) {
        return Some(help_op(&typed));
    }
    let short = format!("{} {sub}", d.tool);
    match sub {
        "run" | "create" => run(&d, sub, &a, after, &short),
        "exec" => exec(&d, &a, after, &short, "the container"),
        "build" => build(&d, &a, &short),
        "cp" => cp(&d, &a, "the container", &short),
        _ => simple(&d, sub, &a, &short),
    }
}

/// The subcommands whose options may come anywhere.
fn simple(d: &D, sub: &str, a: &Args, short: &str) -> Option<Operation> {
    let cx = d.cx;
    let ops = &a.operands;
    let brand = if d.tool == "podman" {
        "Podman"
    } else {
        "Docker"
    };
    let find = |phrase: String| Some(shown(Category::Find, phrase, short));
    let read = |phrase: String| Some(shown(Category::Read, phrase, short));
    let other = |phrase: String| Some(op(Category::Other, &phrase, short));
    let delete = |phrase: String| Some(op(Category::Delete, &phrase, short));
    let matching = || -> String {
        let filters = a.values(&["-f", "--filter"]);
        if filters.is_empty() {
            String::new()
        } else {
            format!(
                " matching {}",
                list(filters.iter().map(|w| q(&w.text)).collect())
            )
        }
    };
    let ids = |what: String| -> String {
        if a.has(&["-q", "--quiet"]) {
            format!("the IDs of {what}")
        } else {
            what
        }
    };
    let containers = || named("container", ops);
    let first = || ops.first().map(|w| q(&w.text));
    match sub {
        "ps" => {
            let what = if let Some(n) = a.value(&["-n", "--last"]) {
                format!("the last {} created containers", n.text)
            } else if a.has(&["-l", "--latest"]) {
                "the latest created container".to_string()
            } else if a.has(&["-a", "--all"]) {
                "all containers".to_string()
            } else {
                "the running containers".to_string()
            };
            find(format!("list {}{}", ids(what), matching()))
        }
        "images" => {
            let mut what = "the images".to_string();
            if let Some(repo) = first() {
                what.push_str(&format!(" of {repo}"));
            }
            find(format!("list {}{}", ids(what), matching()))
        }
        "network ls" => find(format!(
            "list {}{}",
            ids(format!("the {brand} networks")),
            matching()
        )),
        "volume ls" => {
            // `-q` prints the names.
            let what = format!("the {brand} volumes");
            let what = if a.has(&["-q", "--quiet"]) {
                format!("the names of {what}")
            } else {
                what
            };
            find(format!("list {what}{}", matching()))
        }
        "context ls" => find(format!("list the {brand} contexts")),
        "buildx ls" => find("list the builders".into()),
        "top" if !ops.is_empty() => find(format!(
            "list the processes of {}",
            named("container", &ops[..1])
        )),
        "logs" if ops.len() == 1 => read(logs(a, &containers())),
        "inspect" | "image inspect" | "container inspect" | "network inspect"
        | "volume inspect" | "context inspect"
            if !ops.is_empty() =>
        {
            let noun = match (sub, a.value(&["--type"]).map(|w| w.text.as_str())) {
                ("image inspect", _) | (_, Some("image")) => Some("image"),
                ("container inspect", _) | (_, Some("container")) => Some("container"),
                ("network inspect", _) | (_, Some("network")) => Some("network"),
                ("volume inspect", _) | (_, Some("volume")) => Some("volume"),
                ("context inspect", _) => Some("context"),
                _ => None,
            };
            let of = match noun {
                Some(n @ ("network" | "volume" | "context")) => named(&format!("{brand} {n}"), ops),
                Some(n) => named(n, ops),
                None => list(ops.iter().map(|w| q(&w.text)).collect()),
            };
            let what = a
                .value(&["-f", "--format"])
                .map_or("the details".to_string(), |f| q(&f.text));
            read(format!("show {what} of {of}"))
        }
        "stats" => {
            let of = if !ops.is_empty() {
                containers()
            } else if a.has(&["-a", "--all"]) {
                "all containers".to_string()
            } else {
                "the running containers".to_string()
            };
            read(format!("show the resource usage of {of}"))
        }
        "info" => read(format!("show the {brand} system information")),
        "system df" => read(format!("show the disk usage of {brand}")),
        "buildx du" => read("show the disk usage of the build cache".into()),
        "events" => read(format!("show the {brand} events")),
        "port" if !ops.is_empty() => read(format!(
            "show the port mappings of {}",
            named("container", &ops[..1])
        )),
        "diff" if ops.len() == 1 => read(format!("show the changed files of {}", containers())),
        "history" if ops.len() == 1 => read(format!("show the layers of {}", named("image", ops))),
        "version" => Some(version_op(d.tool)),
        "buildx version" => Some(version_op(&format!("{} buildx", d.tool))),
        "context show" => Some(shown(
            Category::Print,
            format!("print the current {brand} context"),
            short,
        )),
        "context use" if ops.len() == 1 => {
            other(format!("switch to the {brand} context {}", first()?))
        }
        "start" | "stop" | "restart" | "pause" | "unpause" if !ops.is_empty() => {
            other(format!("{sub} {}", containers()))
        }
        "kill" if !ops.is_empty() => {
            let verb = signal_verb(a);
            other(format!("{verb} {}", containers()))
        }
        "wait" if !ops.is_empty() => other(format!("wait for {} to stop", containers())),
        "attach" if ops.len() == 1 => other(format!("attach to {}", containers())),
        "rename" if ops.len() == 2 => other(format!(
            "rename the container {} to {}",
            q(&ops[0].text),
            q(&ops[1].text)
        )),
        "commit" if !ops.is_empty() && ops.len() <= 2 => {
            let image = ops.get(1).map_or("an image".to_string(), |w| {
                format!("the image {}", q(&w.text))
            });
            other(format!("save {} as {image}", named("container", &ops[..1])))
        }
        "tag" if ops.len() == 2 => other(format!(
            "tag the image {} as {}",
            q(&ops[0].text),
            q(&ops[1].text)
        )),
        "login" | "logout" => {
            let place = match ops.first() {
                Some(server) => server.text.clone(),
                None if d.tool == "docker" => "Docker Hub".to_string(),
                None => "the default registry".to_string(),
            };
            let verb = if sub == "login" {
                "log in to"
            } else {
                "log out of"
            };
            other(format!("{verb} {place}"))
        }
        "network create" | "volume create" if ops.len() == 1 => {
            let noun = sub.split(' ').next().unwrap_or(sub);
            other(format!("create the {brand} {noun} {}", first()?))
        }
        "network connect" | "network disconnect" if ops.len() == 2 => {
            let (verb, prep) = if sub == "network connect" {
                ("connect", "to")
            } else {
                ("disconnect", "from")
            };
            other(format!(
                "{verb} the container {} {prep} the {brand} network {}",
                q(&ops[1].text),
                q(&ops[0].text)
            ))
        }
        "rm" if !ops.is_empty() => {
            let mut phrase = format!("delete {}", containers());
            if a.has(&["-v", "--volumes"]) {
                let its = if ops.len() == 1 { "its" } else { "their" };
                phrase.push_str(&format!(" and {its} anonymous volumes"));
            }
            if a.has(&["-f", "--force"]) {
                phrase.push_str(" (even if running)");
            }
            delete(phrase)
        }
        "rmi" if !ops.is_empty() => delete(format!("delete {}", named("image", ops))),
        "network rm" | "volume rm" if !ops.is_empty() => {
            let noun = sub.split(' ').next().unwrap_or(sub);
            delete(format!("delete {}", named(&format!("{brand} {noun}"), ops)))
        }
        "system prune" => {
            let images = if a.has(&["-a", "--all"]) {
                "unused images"
            } else {
                "dangling images"
            };
            let volumes = if a.has(&["--volumes"]) {
                ", unused volumes"
            } else {
                ""
            };
            delete(format!(
                "delete unused {brand} data (stopped containers, unused networks, {images}, build cache{volumes})"
            ))
        }
        "image prune" => delete(if a.has(&["-a", "--all"]) {
            "delete all unused images".to_string()
        } else {
            "delete the dangling images".to_string()
        }),
        "container prune" => delete("delete the stopped containers".into()),
        "network prune" => delete("delete the unused networks".into()),
        "volume prune" => delete(if a.has(&["-a", "--all"]) {
            "delete all unused volumes".to_string()
        } else {
            "delete the unused volumes".to_string()
        }),
        "builder prune" => delete("delete the build cache".into()),
        "pull" | "push" if ops.len() == 1 => {
            let what = if a.has(&["-a", "--all-tags"]) {
                format!("all tags of {}", named("image", ops))
            } else {
                named("image", ops)
            };
            let category = if sub == "pull" {
                Category::Fetch
            } else {
                Category::Send
            };
            Some(op(category, &format!("{sub} {what}"), short))
        }
        "manifest inspect" if ops.len() == 1 => Some(shown(
            Category::Fetch,
            format!(
                "show the manifest of {} from its registry",
                named("image", ops)
            ),
            short,
        )),
        "search" if ops.len() == 1 => Some(shown(
            Category::Fetch,
            format!("search Docker Hub for {}", first()?),
            short,
        )),
        "save" if !ops.is_empty() => {
            let images = named("image", ops);
            match a.value(&["-o", "--output"]) {
                Some(f) => Some(
                    op(
                        Category::Archive,
                        &format!("save {images} to {}", cx.show(f)),
                        short,
                    )
                    .outputs(vec![cx.target(f)]),
                ),
                None => Some(shown(Category::Archive, format!("save {images}"), short)),
            }
        }
        "load" => {
            let (from, input) = match a.value(&["-i", "--input"]) {
                Some(f) => (cx.show(f), cx.target(f)),
                None => match &cx.io.stdin {
                    Stdin::File(f) => (file_name(f), cx.redirect_target(f)),
                    Stdin::Pipe => ("the input".to_string(), Target::Stdin),
                    _ => ("stdin".to_string(), Target::Stdin),
                },
            };
            Some(
                op(
                    Category::Archive,
                    &format!("load the images from {from}"),
                    short,
                )
                .inputs(vec![input]),
            )
        }
        "export" if ops.len() == 1 => {
            let what = format!("the file system of {}", containers());
            match a.value(&["-o", "--output"]) {
                Some(f) => Some(
                    op(
                        Category::Archive,
                        &format!("export {what} to {}", cx.show(f)),
                        short,
                    )
                    .outputs(vec![cx.target(f)]),
                ),
                None => Some(shown(Category::Archive, format!("export {what}"), short)),
            }
        }
        _ => None,
    }
}

/// "kill", or "send the signal `HUP` to" with `-s` / `--signal`.
fn signal_verb(a: &Args) -> String {
    match a.value(&["-s", "--signal"]) {
        None => "kill".to_string(),
        Some(w) => match signal(&w.text).as_deref() {
            Some("KILL" | "9") => "kill".to_string(),
            Some(s) => format!("send the signal {} to", q(s)),
            None => format!("send the signal {} to", q(&w.text)),
        },
    }
}

/// "show the last 50 log lines of the container `web` since `10m`".
fn logs(a: &Args, of: &str) -> String {
    let verb = if a.has(&["-f", "--follow"]) {
        "follow"
    } else {
        "show"
    };
    let mut phrase = match a.value(&["-n", "--tail"]).map(|w| w.text.as_str()) {
        Some("1") => format!("{verb} the last log line of {of}"),
        Some(n) if n != "all" => format!("{verb} the last {n} log lines of {of}"),
        _ => format!("{verb} the logs of {of}"),
    };
    if let Some(s) = a.value(&["--since"]) {
        phrase.push_str(&format!(" since {}", q(&s.text)));
    }
    if let Some(u) = a.value(&["--until"]) {
        phrase.push_str(&format!(" until {}", q(&u.text)));
    }
    phrase
}

/// The local files a new container uses: bind mounts (read, and written unless
/// read-only; not with a remote daemon) and env and label files.
fn container_files(
    d: &D,
    a: &Args,
    file_options: &[&str],
) -> (Vec<Target>, Vec<Target>, Vec<Word>) {
    let cx = d.cx;
    let mut inputs: Vec<Target> = a
        .values(file_options)
        .into_iter()
        .map(|w| cx.target(w))
        .collect();
    let mut outputs = Vec::new();
    let mut shown_mounts = Vec::new();
    if !d.remote {
        for (w, ro) in bind_mounts(a) {
            let t = cx.target(&w);
            inputs.push(t.clone());
            if !ro {
                outputs.push(t);
            }
            shown_mounts.push(w);
        }
    }
    (inputs, outputs, shown_mounts)
}

fn run(d: &D, sub: &str, a: &Args, after: &[Word], short: &str) -> Option<Operation> {
    let cx = d.cx;
    let image = after.first()?;
    let mut command: Vec<Word> = Vec::new();
    if let Some(e) = a.value(&["--entrypoint"]) {
        command.push(e.clone());
    }
    command.extend(after[1..].iter().cloned());
    let (mut inputs, mut outputs, mounts) = container_files(d, a, &["--env-file", "--label-file"]);
    if let Some(f) = a.value(&["--cidfile"]) {
        outputs.push(cx.target(f));
    }
    let container = match a.value(&["--name"]) {
        Some(n) => format!("the container {}", q(&n.text)),
        None => "a container".to_string(),
    };
    let image = q(&image.text);
    let mut phrase = if sub == "create" {
        format!("create {container} from {image}")
    } else if command.is_empty() {
        format!("start {container} from {image}")
    } else {
        let named = a
            .value(&["--name"])
            .map(|n| format!(" {}", q(&n.text)))
            .unwrap_or_default();
        format!(
            "run {} in a new container{named} from {image}",
            q(&joined(&command))
        )
    };
    if sub == "run" && a.has(&["-d", "--detach"]) {
        phrase.push_str(" in the background");
    }
    if !mounts.is_empty() {
        phrase.push_str(&format!(
            ", with {} mounted",
            list(mounts.iter().map(|w| cx.show(w)).collect())
        ));
    }
    if sub == "run"
        && let Some((note, t)) = stdin_file(cx, a.has(&["-i", "--interactive"]))
    {
        phrase.push_str(&note);
        inputs.push(t);
    }
    let category = if sub == "create" {
        Category::Other
    } else {
        Category::RunCode
    };
    Some(op(category, &phrase, short).inputs(inputs).outputs(outputs))
}

/// `docker exec C cmd…`, `docker compose exec SERVICE cmd…`: the command is quoted.
fn exec(d: &D, a: &Args, after: &[Word], short: &str, noun: &str) -> Option<Operation> {
    let cx = d.cx;
    let (target, command) = after.split_first()?;
    if command.is_empty() {
        return None;
    }
    let mut phrase = format!("run {} in {noun} {}", q(&joined(command)), q(&target.text));
    if let Some(u) = a.value(&["-u", "--user"]) {
        phrase.push_str(&format!(" as the user {}", q(&u.text)));
    }
    if a.has(&["-d", "--detach"]) {
        phrase.push_str(" in the background");
    }
    let mut inputs: Vec<Target> = d.inputs.clone();
    inputs.extend(a.values(&["--env-file"]).into_iter().map(|w| cx.target(w)));
    // docker exec passes stdin with `-i`; compose exec unless `-T` / `--no-tty`… and
    // always unless detached.
    let passes = if noun == "the service" {
        !a.has(&["-d", "--detach"])
    } else {
        a.has(&["-i", "--interactive"])
    };
    if let Some((note, t)) = stdin_file(cx, passes) {
        phrase.push_str(&note);
        inputs.push(t);
    }
    Some(op(Category::RunCode, &phrase, short).inputs(inputs))
}

fn build(d: &D, a: &Args, short: &str) -> Option<Operation> {
    let cx = d.cx;
    let context = match a.operands.as_slice() {
        [one] => *one,
        _ => return None,
    };
    let mut inputs = Vec::new();
    let mut outputs = Vec::new();
    if let Some(f) = a.value(&["-f", "--file"]).filter(|f| f.text != "-") {
        inputs.push(cx.target(f));
    }
    let remote_context = context.text.contains("://") || context.text.starts_with("git@");
    let from = if context.text == "-" {
        inputs.push(Target::Stdin);
        "the input".to_string()
    } else if remote_context {
        inputs.push(Target::Url {
            url: context.text.clone(),
        });
        context.text.clone()
    } else {
        inputs.push(cx.target(context));
        cx.show(context)
    };
    let output_values = a.values(&["-o", "--output"]);
    for o in &output_values {
        match build_output(o) {
            Some(BuildOutput::Path(w)) => outputs.push(cx.target(&w)),
            Some(BuildOutput::Stdout) => outputs.push(Target::Stdout),
            None => {}
        }
    }
    for f in a.values(&["--iidfile", "--metadata-file"]) {
        outputs.push(cx.target(f));
    }
    let push = a.has(&["--push"])
        || output_values
            .iter()
            .any(|o| o.text.contains("type=registry") || o.text.contains("push=true"));
    let check = a.has(&["--check"]) || a.value(&["--call"]).is_some_and(|c| c.text == "check");
    let tags = a.values(&["-t", "--tag"]);
    let image = if tags.is_empty() {
        "an image".to_string()
    } else {
        named("image", &tags)
    };
    let (phrase, category) = if check {
        (format!("check the build of {from}"), Category::Other)
    } else if push {
        (
            format!("build and push {image} from {from}"),
            Category::Send,
        )
    } else {
        (format!("build {image} from {from}"), Category::Other)
    };
    Some(op(category, &phrase, short).inputs(inputs).outputs(outputs))
}

enum BuildOutput {
    Path(Word),
    Stdout,
}

/// Where `-o` / `--output` writes on this machine: `-o DIR` (`type=local`), or the `dest`
/// of a `type=local|tar|oci|docker` export (`-` is stdout); other types (`image`,
/// `registry`, `docker` without `dest`) write no file here.
fn build_output(o: &Word) -> Option<BuildOutput> {
    let t = o.text.as_str();
    let dest = if !t.contains('=') {
        Some(t)
    } else {
        let mut kind = "local";
        let mut dest = None;
        for field in t.split(',') {
            match field.split_once('=') {
                Some(("type", v)) => kind = v,
                Some(("dest", v)) => dest = Some(v),
                _ => {}
            }
        }
        dest.filter(|_| matches!(kind, "local" | "tar" | "oci" | "docker"))
    };
    match dest? {
        "-" => Some(BuildOutput::Stdout),
        "" => None,
        d => Some(BuildOutput::Path(part(o, d))),
    }
}

/// `NAME:path`: a path in a container (or Compose service).
fn container_side(t: &str) -> Option<(&str, &str)> {
    // A variable may name the container (`$c:/data`); a local path has no `:` before its
    // first `/`.
    if t.starts_with(['/', '.', '~']) {
        return None;
    }
    let (name, path) = t.split_once(':')?;
    (!name.is_empty() && !name.contains('/')).then_some((name, path))
}

/// `docker cp`: one side is in a container; only the local one is a target.
fn cp(d: &D, a: &Args, noun: &str, short: &str) -> Option<Operation> {
    let cx = d.cx;
    let [src, dst] = a.operands.as_slice() else {
        return None;
    };
    let local = |w: &Word| -> (String, Target) {
        if w.text == "-" {
            ("the input".to_string(), Target::Stdin)
        } else {
            (cx.show(w), cx.target(w))
        }
    };
    match (container_side(&src.text), container_side(&dst.text)) {
        (Some((c, path)), None) => {
            let (shown_dst, target) = if dst.text == "-" {
                ("stdout".to_string(), Target::Stdout)
            } else {
                local(dst)
            };
            Some(
                op(
                    Category::Write,
                    &format!("copy {path} from {noun} {} to {shown_dst}", q(c)),
                    short,
                )
                .outputs(vec![target]),
            )
        }
        (None, Some((c, path))) => {
            let (shown_src, target) = local(src);
            Some(
                op(
                    Category::Write,
                    &format!("copy {shown_src} to {path} in {noun} {}", q(c)),
                    short,
                )
                .inputs(vec![target]),
            )
        }
        _ => None,
    }
}

// ------------------------------------------------------------------ compose

/// The value options of a Compose subcommand.
fn compose_table(sub: &str) -> &'static [&'static str] {
    match sub {
        "build" => &[
            "--build-arg",
            "--builder",
            "-m",
            "--memory",
            "--provenance",
            "--sbom",
            "--ssh",
        ],
        "config" => &["--format", "--hash", "-o", "--output"],
        "cp" => &["--index"],
        "create" => &["--pull", "--scale"],
        "down" => &["--rmi", "-t", "--timeout"],
        "events" => &["--since", "--until"],
        "exec" => COMPOSE_EXEC_VALUE,
        "images" => &["--format"],
        "kill" => &["-s", "--signal"],
        "logs" => &["--index", "--since", "-n", "--tail", "--until"],
        "ls" => &["--filter", "--format"],
        "port" => &["--index", "--protocol"],
        "ps" => &["--filter", "--format", "--status"],
        "pull" => &["--policy"],
        "restart" | "stop" => &["-t", "--timeout"],
        "run" => COMPOSE_RUN_VALUE,
        "up" => &[
            "--attach",
            "--exit-code-from",
            "--no-attach",
            "--pull",
            "--scale",
            "-t",
            "--timeout",
            "--wait-timeout",
        ],
        "version" => &["-f", "--format"],
        _ => &[],
    }
}

fn services(words: &[&Word]) -> String {
    if words.is_empty() {
        "the services".to_string()
    } else {
        named("service", words)
    }
}

fn compose(mut d: D, args: &[Word]) -> Option<Operation> {
    let cx = d.cx;
    let (globals, rest) = split_known(args, COMPOSE_VALUE, COMPOSE_SWITCHES)?;
    let g = Args::parse(globals, COMPOSE_VALUE);
    let typed = format!("{} compose", d.tool);
    if asks_help(&g, &[]) {
        return Some(help_op(&typed));
    }
    let Some((first, sub_args)) = rest.split_first() else {
        return g.has(&["-v", "--version"]).then(|| version_op(&typed));
    };
    d.inputs = g
        .values(&["-f", "--file", "--env-file"])
        .into_iter()
        .filter(|w| w.text != "-")
        .map(|w| cx.target(w))
        .collect();
    let sub = match first.text.as_str() {
        s @ ("up" | "down" | "ps" | "logs" | "build" | "exec" | "run" | "restart" | "pull"
        | "push" | "start" | "stop" | "rm" | "config" | "ls" | "images" | "top" | "kill"
        | "create" | "cp" | "version" | "pause" | "unpause" | "port" | "events") => s,
        _ => return None,
    };
    let table = compose_table(sub);
    let (opts, after) = if matches!(sub, "exec" | "run") {
        let switches = if sub == "run" {
            COMPOSE_RUN_SWITCHES
        } else {
            COMPOSE_EXEC_SWITCHES
        };
        split_known(sub_args, table, switches)?
    } else {
        (sub_args, &[][..])
    };
    let a = Args::parse(opts, table);
    if asks_help(&a, table) {
        return Some(help_op(&format!("{typed} {sub}")));
    }
    let short = format!("{typed} {sub}");
    if g.has(&["--dry-run"]) || a.has(&["--dry-run"]) {
        return Some(
            op(
                Category::Other,
                &format!(
                    "show what {} would do",
                    q(&format!("{typed} {}", joined(rest)))
                ),
                &short,
            )
            .inputs(d.inputs.clone()),
        );
    }
    let inputs = d.inputs.clone();
    let ops = &a.operands;
    let these = services(ops);
    let with = |o: Operation| Some(o.inputs(inputs.clone()));
    let find = |phrase: String| with(shown(Category::Find, phrase, &short));
    let read = |phrase: String| with(shown(Category::Read, phrase, &short));
    let other = |phrase: String| with(op(Category::Other, &phrase, &short));
    match sub {
        "up" => {
            let verb = if a.has(&["--build"]) {
                "build and start"
            } else {
                "start"
            };
            let mut phrase = format!("{verb} {these}");
            if a.has(&["-d", "--detach"]) {
                phrase.push_str(" in the background");
            }
            with(op(Category::RunCode, &phrase, &short))
        }
        "down" => {
            let mut what = vec!["containers".to_string(), "networks".to_string()];
            if a.has(&["-v", "--volumes"]) {
                what.push("volumes".into());
            }
            if a.has(&["--rmi"]) {
                what.push("images".into());
            }
            // All of them named (`list` shortens four to "and 2 more").
            let what = match what.split_last() {
                Some((last, [])) => last.clone(),
                Some((last, rest)) => format!("{} and {last}", rest.join(", ")),
                None => String::new(),
            };
            with(op(
                Category::Delete,
                &format!("stop {these} and delete their {what}"),
                &short,
            ))
        }
        "ps" => find(format!("list the containers of {these}")),
        "logs" => read(logs(&a, &these)),
        "top" => find(format!("list the processes of {these}")),
        "images" => find(format!("list the images of {these}")),
        "ls" => find("list the Compose projects".into()),
        "events" => read(format!("show the events of {these}")),
        "version" => Some(version_op(&typed)),
        "port" if ops.len() == 2 => read(format!(
            "show the published port for port {} of {}",
            ops[1].text,
            named("service", &ops[..1])
        )),
        "config" => {
            // `-o` writes whatever is printed otherwise.
            if let Some(f) = a.value(&["-o", "--output"]) {
                let what = if a.has(&["--services"]) {
                    "the Compose services"
                } else if a.has(&["--volumes"]) {
                    "the Compose volumes"
                } else {
                    "the Compose configuration"
                };
                return with(
                    op(
                        Category::Write,
                        &format!("write {what} to {}", cx.show(f)),
                        &short,
                    )
                    .outputs(vec![cx.target(f)]),
                );
            }
            if a.has(&["--services"]) {
                find("list the Compose services".into())
            } else if a.has(&["--volumes"]) {
                find("list the Compose volumes".into())
            } else if a.has(&["-q", "--quiet"]) {
                other("check the Compose configuration".into())
            } else {
                read("show the Compose configuration".into())
            }
        }
        "build" => {
            if a.has(&["--push"]) {
                with(op(
                    Category::Send,
                    &format!("build and push the images of {these}"),
                    &short,
                ))
            } else {
                other(format!("build the images of {these}"))
            }
        }
        "pull" => with(op(
            Category::Fetch,
            &format!("pull the images of {these}"),
            &short,
        )),
        "push" => with(op(
            Category::Send,
            &format!("push the images of {these}"),
            &short,
        )),
        "start" | "stop" | "restart" | "pause" | "unpause" => other(format!("{sub} {these}")),
        "kill" => {
            let verb = signal_verb(&a);
            other(format!("{verb} {these}"))
        }
        "create" => other(format!("create the containers of {these}")),
        "rm" => {
            let verb = if a.has(&["-s", "--stop"]) {
                "stop and delete the containers"
            } else {
                "delete the stopped containers"
            };
            with(op(Category::Delete, &format!("{verb} of {these}"), &short))
        }
        "exec" => exec(&d, &a, after, &short, "the service"),
        "run" => {
            let (service, rest) = after.split_first()?;
            let mut command: Vec<Word> = Vec::new();
            if let Some(e) = a.value(&["--entrypoint"]) {
                command.push(e.clone());
            }
            command.extend(rest.iter().cloned());
            let (mut run_inputs, outputs, mounts) = container_files(&d, &a, &["--env-from-file"]);
            run_inputs.extend(inputs.clone());
            let of = format!("a new container of {}", named("service", &[service]));
            let mut phrase = if command.is_empty() {
                format!("start {of}")
            } else {
                format!("run {} in {of}", q(&joined(&command)))
            };
            if a.has(&["-d", "--detach"]) {
                phrase.push_str(" in the background");
            }
            if !mounts.is_empty() {
                phrase.push_str(&format!(
                    ", with {} mounted",
                    list(mounts.iter().map(|w| cx.show(w)).collect())
                ));
            }
            Some(
                op(Category::RunCode, &phrase, &short)
                    .inputs(run_inputs)
                    .outputs(outputs),
            )
        }
        "cp" => cp(&d, &a, "the service", &short).map(|o| {
            let mut ins = inputs.clone();
            ins.extend(o.inputs.clone());
            o.inputs(ins)
        }),
        _ => None,
    }
}
