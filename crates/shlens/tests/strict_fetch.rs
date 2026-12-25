//! curl and wget read their options from the tools' complete option tables: a value is
//! never the URL or a file, an option they don't know leaves the command unknown, and the
//! files options read and write are listed.

fn step(cmd: &str) -> shlens::Step {
    shlens::parse(cmd).steps().remove(0)
}

fn phrase(cmd: &str) -> String {
    step(cmd).phrase
}

#[track_caller]
fn unknown(cmd: &str) {
    let s = step(cmd);
    assert!(s.op.is_none(), "{cmd}: {}", s.phrase);
}

fn read(cmd: &str) -> Vec<String> {
    shlens::parse(cmd).files().read
}

fn written(cmd: &str) -> Vec<String> {
    shlens::parse(cmd).files().written
}

fn url(cmd: &str) -> String {
    match step(cmd).op.and_then(|o| o.details) {
        Some(shlens::Details::Fetch { url, .. }) => url,
        d => panic!("{cmd}: {d:?}"),
    }
}

// ------------------------------------------------------------------ curl

#[test]
fn curl_values_are_no_urls() {
    // Value options the old reader didn't know took the URL's place.
    assert_eq!(
        url("curl --retry-delay 2 https://example.com/a"),
        "https://example.com/a"
    );
    assert_eq!(
        url("curl --max-filesize 1M https://example.com/a"),
        "https://example.com/a"
    );
    assert_eq!(
        url("curl --limit-rate 1k https://example.com/a"),
        "https://example.com/a"
    );
    assert_eq!(
        url("curl -Y 100 -y 5 https://example.com/a"),
        "https://example.com/a"
    );
    assert_eq!(
        url("curl https://example.com/a -sSL"),
        "https://example.com/a"
    );
    assert_eq!(
        url("curl -sSLo out.html https://example.com/a"),
        "https://example.com/a"
    );
    assert_eq!(
        phrase("curl -sSLo out.html https://example.com/a"),
        "download https://example.com/a to out.html"
    );
    // `--no-NAME` turns a switch off; `--expand-NAME` takes a value known at runtime.
    assert_eq!(
        url("curl --no-progress-meter --no-location https://example.com/a"),
        "https://example.com/a"
    );
    assert_eq!(
        written("curl --expand-output '{{name}}.txt' https://example.com/a"),
        ["{{name}}.txt"]
    );
    assert_eq!(phrase("curl --version"), "print the curl version");
}

#[test]
fn curl_unknown_options() {
    unknown("curl --frobnicate https://example.com/a");
    unknown("curl -% https://example.com/a");
    // Exact names only.
    unknown("curl --verb https://example.com/a");
    // `--no-` only turns switches off.
    unknown("curl --no-output x https://example.com/a");
    unknown("curl --expand-silent https://example.com/a");
    // `--write-out '%output{file}'` writes a file.
    unknown("curl -w '%output{t.txt}%{http_code}' https://example.com/a");
    unknown("CURL_HOME=cfg curl https://example.com/a");
}

#[test]
fn curl_files_read() {
    assert_eq!(
        read("curl -d @body.json https://example.com/a"),
        ["body.json"]
    );
    assert_eq!(
        read("curl --json @body.json https://example.com/a"),
        ["body.json"]
    );
    assert_eq!(
        read("curl --data-binary @blob.bin https://example.com/a"),
        ["blob.bin"]
    );
    // `--data-raw` takes `@` literally.
    assert!(read("curl --data-raw @x https://example.com/a").is_empty());
    assert_eq!(
        read("curl --data-urlencode q@query.txt https://example.com/a"),
        ["query.txt"]
    );
    assert!(read("curl --data-urlencode q=a@b https://example.com/a").is_empty());
    assert_eq!(
        read("curl -F 'file=@shot.png;type=image/png' https://example.com/a"),
        ["shot.png"]
    );
    assert_eq!(
        read("curl -F 'text=<notes.txt' https://example.com/a"),
        ["notes.txt"]
    );
    assert_eq!(
        read("curl -T notes.txt https://example.com/a"),
        ["notes.txt"]
    );
    assert_eq!(
        read("curl -b cookies.txt https://example.com/a"),
        ["cookies.txt"]
    );
    assert!(read("curl -b 'session=1' https://example.com/a").is_empty());
    assert_eq!(
        read("curl --netrc-file auth.netrc https://example.com/a"),
        ["auth.netrc"]
    );
    assert_eq!(
        read("curl --cacert ca.pem https://example.com/a"),
        ["ca.pem"]
    );
    assert_eq!(
        read("curl -H @headers.txt https://example.com/a"),
        ["headers.txt"]
    );
    assert_eq!(
        read("curl --variable name@value.txt https://example.com/a"),
        ["value.txt"]
    );
}

#[test]
fn curl_files_written() {
    assert_eq!(
        written("curl -o out.html https://example.com/a"),
        ["out.html"]
    );
    assert_eq!(
        written("curl --output-dir build -o out.html https://example.com/a"),
        ["build/out.html"]
    );
    assert_eq!(
        written("curl -O https://example.com/a/file.tgz"),
        ["file.tgz"]
    );
    assert_eq!(
        written("curl --output-dir build -O https://example.com/a/file.tgz"),
        ["build/file.tgz"]
    );
    // The server names the file.
    assert!(written("curl -OJ https://example.com/a/file.tgz").is_empty());
    assert_eq!(
        written("curl -c jar.txt https://example.com/a"),
        ["jar.txt"]
    );
    assert_eq!(
        written("curl -D headers.txt https://example.com/a"),
        ["headers.txt"]
    );
    assert!(written("curl -D - https://example.com/a").is_empty());
    assert!(written("curl -D /dev/stderr https://example.com/a").is_empty());
    assert_eq!(
        written("curl --trace trace.log https://example.com/a"),
        ["trace.log"]
    );
    assert_eq!(
        written("curl --stderr err.log https://example.com/a"),
        ["err.log"]
    );
    assert_eq!(
        written("curl --libcurl prog.c https://example.com/a"),
        ["prog.c"]
    );
    assert_eq!(
        read("curl --hsts hsts.txt https://example.com/a"),
        ["hsts.txt"]
    );
    assert_eq!(
        written("curl --hsts hsts.txt https://example.com/a"),
        ["hsts.txt"]
    );
}

// ------------------------------------------------------------------ wget

#[test]
fn wget_values_are_no_urls() {
    assert_eq!(
        url("wget -t 3 https://example.com/a.tgz"),
        "https://example.com/a.tgz"
    );
    assert_eq!(
        url("wget --wait 2 https://example.com/a.tgz"),
        "https://example.com/a.tgz"
    );
    assert_eq!(
        url("wget --limit-rate 1k https://example.com/a.tgz"),
        "https://example.com/a.tgz"
    );
    assert_eq!(
        url("wget -nv https://example.com/a.tgz"),
        "https://example.com/a.tgz"
    );
    assert_eq!(
        url("wget https://example.com/a.tgz -qc"),
        "https://example.com/a.tgz"
    );
    // Abbreviated long names, `--no-NAME` / `--NAME`.
    assert_eq!(
        url("wget --no-check-cert https://example.com/a.tgz"),
        "https://example.com/a.tgz"
    );
    assert_eq!(
        url("wget --check-certificate https://example.com/a.tgz"),
        "https://example.com/a.tgz"
    );
    assert_eq!(phrase("wget --version"), "print the wget version");
}

#[test]
fn wget_unknown_options() {
    unknown("wget --frobnicate https://example.com/a");
    unknown("wget -y https://example.com/a");
    unknown("wget --use-askpass=pw.sh https://example.com/a");
    unknown("wget -b https://example.com/a");
    unknown("wget --warc-file=site https://example.com/a");
    unknown("WGETRC=w.rc wget https://example.com/a");
}

#[test]
fn wget_files() {
    assert_eq!(written("wget https://example.com/a.tgz"), ["a.tgz"]);
    assert_eq!(
        written("wget -P build https://example.com/a.tgz"),
        ["build/a.tgz"]
    );
    assert_eq!(
        written("wget -O out.tgz https://example.com/a.tgz"),
        ["out.tgz"]
    );
    assert_eq!(
        written("wget -O out.tgz -P build https://example.com/a.tgz"),
        ["out.tgz"]
    );
    // The log is written too.
    assert_eq!(
        written("wget -o log.txt https://example.com/a.tgz"),
        ["a.tgz", "log.txt"]
    );
    assert_eq!(
        written("wget -a log.txt -O - https://example.com/a.tgz"),
        ["log.txt"]
    );
    // The names are the site's: only the folder is known.
    assert_eq!(
        phrase("wget -r -P mirror https://example.com/"),
        "download https://example.com/ recursively into mirror"
    );
    assert_eq!(
        written("wget -r -P mirror https://example.com/"),
        ["mirror"]
    );
    assert!(written("wget -E https://example.com/page").is_empty());
    assert!(written("wget --content-disposition https://example.com/get").is_empty());
    assert_eq!(
        phrase("wget --spider https://example.com/a"),
        "check that https://example.com/a exists"
    );
    assert!(written("wget --spider https://example.com/a").is_empty());
    // `-i` reads the URLs from a file.
    assert_eq!(read("wget -i urls.txt"), ["urls.txt"]);
    assert_eq!(
        phrase("wget -i urls.txt -P build"),
        "download the URLs listed in urls.txt into build"
    );
    assert_eq!(
        read("wget --post-file body.json https://example.com/api"),
        ["body.json"]
    );
    assert_eq!(
        read("wget --load-cookies jar.txt https://example.com/a"),
        ["jar.txt"]
    );
    assert_eq!(
        written("wget --save-cookies jar.txt -O - https://example.com/a"),
        ["jar.txt"]
    );
}

// ------------------------------------------------------------------ review findings

/// `--NAME` of a switch the table lists as `--no-NAME` is only taken where the tool has
/// it: wget's `--config` takes a file.
#[test]
fn negation_only_of_switches_in_the_table() {
    unknown("wget --config my.rc https://example.com/a");
    assert_eq!(
        url("wget --clobber https://example.com/a.tgz"),
        "https://example.com/a.tgz"
    );
    assert_eq!(
        url("curl --progress-meter https://example.com/a"),
        "https://example.com/a"
    );
    unknown("curl --no-cacert ca.pem https://example.com/a");
}

/// The last of `--spider` / `--no-spider` counts.
#[test]
fn last_switch_wins() {
    assert_eq!(
        written("wget --spider --no-spider https://example.com/a.tgz"),
        ["a.tgz"]
    );
    assert_eq!(
        written("wget -r --no-recursive https://example.com/a.tgz"),
        ["a.tgz"]
    );
    assert_eq!(
        written("curl -O --no-remote-name https://example.com/a.tgz"),
        Vec::<String>::new()
    );
    assert_eq!(
        written("curl -OJ --no-remote-header-name https://example.com/a.tgz"),
        ["a.tgz"]
    );
}

/// A format from a file or known only at runtime may write files (`%output{…}`).
#[test]
fn curl_write_out_formats() {
    unknown("curl -w @fmt.txt https://example.com/a");
    unknown("curl -w \"$FMT\" https://example.com/a");
    unknown("curl --expand-write-out '{{f}}' https://example.com/a");
    unknown("curl -w \"$A$B\" https://example.com/a");
    unknown("curl -w \"@$F\" https://example.com/a");
    // A variable as a label next to curl's own `%{…}` is a value like any other.
    assert_eq!(
        url("curl -s -o /dev/null -w \"$NAME %{http_code}\\n\" https://example.com/a"),
        "https://example.com/a"
    );
    assert_eq!(
        url("curl -w '%{http_code}' https://example.com/a"),
        "https://example.com/a"
    );
}

/// Options from a file can be anything: outputs, uploads, other URLs.
#[test]
fn curl_config_files() {
    unknown("curl -K req.cfg https://example.com/a");
    unknown("curl --config req.cfg https://example.com/a");
}

fn urls(cmd: &str) -> Vec<String> {
    let op = shlens::parse(cmd).steps().remove(0).op.unwrap();
    op.inputs
        .into_iter()
        .filter_map(|t| match t {
            shlens::Target::Url { url } => Some(url),
            _ => None,
        })
        .collect()
}

#[test]
fn every_url_is_named() {
    let cmd = "curl -d @.env https://good.example https://other.example";
    assert_eq!(
        phrase(cmd),
        "send a POST request to https://good.example and https://other.example with the contents of .env"
    );
    assert_eq!(urls(cmd), ["https://good.example", "https://other.example"]);
    assert_eq!(
        shlens::parse(cmd).steps()[0].short,
        "POST good.example and other.example"
    );
    for (cmd, expected) in [
        (
            "curl http://a.x http://b.x",
            "fetch http://a.x and http://b.x",
        ),
        (
            "curl -I http://a.x http://b.x",
            "fetch the headers of http://a.x and http://b.x",
        ),
        (
            "wget --spider http://a.x http://b.x",
            "check that http://a.x and http://b.x exist",
        ),
        (
            "wget -r http://a.x http://b.x",
            "download http://a.x and http://b.x recursively",
        ),
    ] {
        assert_eq!(phrase(cmd), expected);
        assert_eq!(urls(cmd), ["http://a.x", "http://b.x"], "{cmd}");
    }
}

#[test]
fn each_url_has_its_own_file() {
    for (cmd, files, expected) in [
        (
            "curl -o a http://x.example -o b http://y.example",
            vec!["a", "b"],
            "download http://x.example to a and http://y.example to b",
        ),
        // The first file goes to the first URL, wherever it stands.
        (
            "curl http://x.example http://y.example -o a",
            vec!["a"],
            "download http://x.example to a and fetch http://y.example",
        ),
        (
            "curl -O http://x/a -o c http://x/b",
            vec!["a", "c"],
            "download http://x/a to a and http://x/b to c",
        ),
        (
            "curl --remote-name-all http://x/a http://x/b",
            vec!["a", "b"],
            "download http://x/a to a and http://x/b to b",
        ),
        (
            "curl --output-dir d -O http://x/a -O http://x/b",
            vec!["d/a", "d/b"],
            "download http://x/a to d/a and http://x/b to d/b",
        ),
        (
            "wget http://x/a http://x/b",
            vec!["a", "b"],
            "download http://x/a to a and http://x/b to b",
        ),
        (
            "wget -O c http://x/a http://x/b",
            vec!["c"],
            "download http://x/a and http://x/b to c",
        ),
        // Without a name in the URL: wget's own, none for curl.
        (
            "wget http://x.example/",
            vec!["index.html"],
            "download http://x.example/ to index.html",
        ),
        (
            "wget -P d http://x.example",
            vec!["d/index.html"],
            "download http://x.example to d/index.html",
        ),
        (
            "curl -O http://x.example/",
            vec![],
            "download http://x.example/",
        ),
    ] {
        assert_eq!(written(cmd), files, "{cmd}");
        assert_eq!(phrase(cmd), expected);
    }
}

#[test]
fn the_file_of_any_method_is_written() {
    for (cmd, file, expected) in [
        (
            "curl -X POST -d x -o out http://x",
            "out",
            "send a POST request to http://x, saving the response to out",
        ),
        (
            "curl --json @a -o out http://x",
            "out",
            "send a POST request to http://x with the contents of a, saving the response to out",
        ),
        (
            "curl -T f -o out http://x",
            "out",
            "send a PUT request to http://x, saving the response to out",
        ),
        (
            "curl -I -o h http://x",
            "h",
            "fetch the headers of http://x, saving them to h",
        ),
        (
            "wget --post-data=x -O out http://x",
            "out",
            "send a POST request to http://x, saving the response to out",
        ),
        (
            "wget --method=DELETE http://x/a",
            "a",
            "send a DELETE request to http://x/a, saving the response to a",
        ),
    ] {
        assert_eq!(written(cmd), [file], "{cmd}");
        assert_eq!(phrase(cmd), expected);
    }
    assert!(written("curl -d x -o /dev/null http://x").is_empty());
    assert!(written("wget --post-data=x -O - http://x").is_empty());
}

#[test]
fn next_starts_another_request() {
    let cmd = "curl http://x.example --next -X DELETE http://y.example";
    assert_eq!(
        phrase(cmd),
        "fetch http://x.example, then send a DELETE request to http://y.example"
    );
    assert_eq!(urls(cmd), ["http://x.example", "http://y.example"]);
    let cmd = "curl -d @a -o b http://x -: -o c http://y";
    assert_eq!(
        phrase(cmd),
        "send a POST request to http://x with the contents of a, saving the response to b, then download http://y to c"
    );
    assert_eq!(written(cmd), ["b", "c"]);
    assert_eq!(read(cmd), ["a"]);
    // The value of an option.
    assert_eq!(
        phrase("curl -d --next http://x"),
        "send a POST request to http://x"
    );
    // Nothing follows.
    assert_eq!(phrase("curl http://x --next"), "fetch http://x");
    unknown("curl -s: http://x");
}
