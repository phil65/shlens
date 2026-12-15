//! `playwright-cli` (browser automation from the terminal): phrase, category, and the
//! files of this machine it reads and writes.

use shlens::{Category, Details};

fn step(cmd: &str) -> shlens::Step {
    shlens::parse(cmd).steps().remove(0)
}

fn phrase(cmd: &str) -> String {
    step(cmd).phrase
}

fn category(cmd: &str) -> Option<Category> {
    step(cmd).op.map(|o| o.category)
}

fn short(cmd: &str) -> String {
    step(cmd).short
}

fn files(cmd: &str) -> shlens::Files {
    shlens::parse_with(cmd, Some("/srv/app")).files()
}

fn none() -> shlens::Files {
    shlens::Files::default()
}

fn urls(cmd: &str) -> Vec<String> {
    step(cmd)
        .op
        .map(|o| {
            o.inputs
                .into_iter()
                .filter_map(|t| match t {
                    shlens::Target::Url { url } => Some(url),
                    _ => None,
                })
                .collect()
        })
        .unwrap_or_default()
}

fn code(cmd: &str) -> Option<(String, Option<String>)> {
    match step(cmd).op?.details? {
        Details::Code { language, source } => Some((language, source)),
        _ => None,
    }
}

fn unknown(cmd: &str) {
    assert_eq!(category(cmd), None, "{cmd}: {}", phrase(cmd));
}

// ------------------------------------------------------------------ navigating

#[test]
fn opening_and_navigating() {
    assert_eq!(
        phrase("playwright-cli open https://example.com"),
        "open https://example.com in the browser"
    );
    assert_eq!(
        category("playwright-cli open https://example.com"),
        Some(Category::Fetch)
    );
    assert_eq!(
        urls("playwright-cli open https://example.com"),
        ["https://example.com"]
    );
    assert_eq!(phrase("playwright-cli open"), "open the browser");
    assert_eq!(category("playwright-cli open"), Some(Category::Other));
    assert_eq!(
        phrase("playwright-cli open about:blank"),
        "open the browser"
    );
    assert_eq!(
        category("playwright-cli open about:blank"),
        Some(Category::Other)
    );
    assert_eq!(
        phrase("playwright-cli open --headed http://localhost:3000"),
        "open http://localhost:3000 in the browser (headed)"
    );
    assert_eq!(
        phrase("playwright-cli goto http://localhost:3000/login"),
        "go to http://localhost:3000/login"
    );
    assert_eq!(
        category("playwright-cli goto http://localhost:3000/login"),
        Some(Category::Fetch)
    );
    assert_eq!(urls("playwright-cli goto \"$BASE/login\""), ["$BASE/login"]);
    assert_eq!(
        short("playwright-cli goto https://example.com"),
        "playwright-cli goto"
    );
    assert_eq!(phrase("playwright-cli reload"), "reload the page");
    assert_eq!(category("playwright-cli reload"), Some(Category::Fetch));
    assert_eq!(
        phrase("playwright-cli go-back"),
        "go back to the previous page"
    );
    assert_eq!(
        phrase("playwright-cli tab-new https://example.com/docs"),
        "open https://example.com/docs in a new tab"
    );
    assert_eq!(phrase("playwright-cli tab-new"), "open a new tab");
    assert_eq!(category("playwright-cli tab-new"), Some(Category::Other));
    // The profile folder is read and written; the config file is read.
    let f = files("playwright-cli open --profile ./profile --config pw.json https://example.com");
    assert_eq!(f.read, ["/srv/app/pw.json", "/srv/app/profile"]);
    assert_eq!(f.written, ["/srv/app/profile"]);
}

#[test]
fn sessions_and_global_options() {
    assert_eq!(
        phrase("playwright-cli -s=admin goto https://example.com"),
        "go to https://example.com, in the browser session `admin`"
    );
    assert_eq!(
        phrase("playwright-cli --session admin snapshot"),
        "show the accessibility snapshot of the page, in the browser session `admin`"
    );
    assert_eq!(
        phrase("playwright-cli --raw eval 'document.title'"),
        "run JavaScript in the page: `document.title`"
    );
    assert_eq!(phrase("playwright-cli close"), "close the browser");
    assert_eq!(
        phrase("playwright-cli -s=admin close"),
        "close the browser, in the browser session `admin`"
    );
    assert_eq!(category("playwright-cli close"), Some(Category::Other));
    assert_eq!(
        phrase("playwright-cli close-all"),
        "close all browser sessions"
    );
    assert_eq!(phrase("playwright-cli list"), "list the browser sessions");
    assert_eq!(category("playwright-cli list"), Some(Category::Read));
    assert_eq!(
        phrase("playwright-cli resize 1280 720"),
        "resize the browser window to 1280×720"
    );
    assert_eq!(
        category("playwright-cli resize 1280 720"),
        Some(Category::Other)
    );
    assert_eq!(phrase("playwright-cli tab-list"), "list the browser tabs");
    assert_eq!(category("playwright-cli tab-list"), Some(Category::Read));
    assert_eq!(phrase("playwright-cli tab-select 2"), "switch to tab 2");
    assert_eq!(phrase("playwright-cli tab-close"), "close the current tab");
    assert_eq!(phrase("playwright-cli tab-close 1"), "close tab 1");
    assert_eq!(
        phrase("playwright-cli --help"),
        "show the help of `playwright-cli`"
    );
    assert_eq!(
        phrase("playwright-cli screenshot --help"),
        "show the help of `playwright-cli screenshot`"
    );
    assert_eq!(
        phrase("playwright-cli --help click"),
        "show the help of `playwright-cli click`"
    );
    assert_eq!(
        phrase("playwright-cli --version"),
        "print the playwright-cli version"
    );
    assert_eq!(category("playwright-cli --help"), Some(Category::Print));
}

// ------------------------------------------------------------------ reading the page

#[test]
fn reading_the_page() {
    assert_eq!(
        phrase("playwright-cli snapshot"),
        "show the accessibility snapshot of the page"
    );
    assert_eq!(category("playwright-cli snapshot"), Some(Category::Read));
    assert_eq!(
        phrase("playwright-cli snapshot e12"),
        "show the accessibility snapshot of the element `e12`"
    );
    assert_eq!(
        phrase("playwright-cli snapshot --filename page.md"),
        "save the accessibility snapshot of the page to page.md"
    );
    assert_eq!(
        category("playwright-cli snapshot --filename page.md"),
        Some(Category::Write)
    );
    assert_eq!(
        files("playwright-cli snapshot --filename page.md").written,
        ["/srv/app/page.md"]
    );
    assert_eq!(
        phrase("playwright-cli find 'Sign in'"),
        "search the page for `Sign in`"
    );
    assert_eq!(
        category("playwright-cli find 'Sign in'"),
        Some(Category::Search)
    );
    assert_eq!(
        phrase("playwright-cli find --regex 'error|fail'"),
        "search the page for the pattern `error|fail`"
    );
    assert_eq!(
        phrase("playwright-cli console"),
        "show the console messages of the page"
    );
    assert_eq!(category("playwright-cli console"), Some(Category::Read));
    assert_eq!(
        phrase("playwright-cli console error"),
        "show the console messages of the page (level `error` and above)"
    );
    assert_eq!(
        phrase("playwright-cli requests --filter '/api/'"),
        "list the network requests of the page matching `/api/`"
    );
    assert_eq!(category("playwright-cli requests"), Some(Category::Read));
    assert_eq!(
        phrase("playwright-cli request 3"),
        "show the network request 3"
    );
    assert_eq!(phrase("playwright-cli cookie-list"), "list the cookies");
    assert_eq!(
        phrase("playwright-cli cookie-list --domain example.com"),
        "list the cookies of example.com"
    );
    assert_eq!(
        phrase("playwright-cli cookie-get sid"),
        "show the cookie `sid`"
    );
    assert_eq!(
        phrase("playwright-cli localstorage-get theme"),
        "show the local storage item `theme`"
    );
    assert_eq!(
        phrase("playwright-cli sessionstorage-list"),
        "list the session storage items"
    );
    for cmd in [
        "playwright-cli cookie-list",
        "playwright-cli localstorage-get theme",
        "playwright-cli request 3",
    ] {
        assert_eq!(category(cmd), Some(Category::Read), "{cmd}");
    }
}

#[test]
fn saving_files() {
    assert_eq!(
        phrase("playwright-cli screenshot"),
        "save a screenshot of the page"
    );
    assert_eq!(category("playwright-cli screenshot"), Some(Category::Write));
    // Without a name it goes to a file of its own choosing: none named.
    assert_eq!(files("playwright-cli screenshot"), none());
    assert_eq!(
        phrase("playwright-cli screenshot --filename=out/home.png"),
        "save a screenshot of the page to out/home.png"
    );
    assert_eq!(
        files("playwright-cli screenshot --filename=out/home.png").written,
        ["/srv/app/out/home.png"]
    );
    assert_eq!(
        phrase("playwright-cli screenshot --full-page --filename /tmp/full.png"),
        "save a screenshot of the full page to /tmp/full.png"
    );
    assert_eq!(
        files("playwright-cli screenshot --full-page --filename /tmp/full.png").written,
        ["/tmp/full.png"]
    );
    assert_eq!(
        phrase("playwright-cli screenshot e7 --filename btn.png"),
        "save a screenshot of the element `e7` to btn.png"
    );
    assert_eq!(
        phrase("playwright-cli pdf --filename page.pdf"),
        "save the page as a PDF to page.pdf"
    );
    assert_eq!(category("playwright-cli pdf"), Some(Category::Write));
    assert_eq!(
        phrase("playwright-cli state-save auth.json"),
        "save the browser storage state to auth.json"
    );
    assert_eq!(
        files("playwright-cli state-save auth.json").written,
        ["/srv/app/auth.json"]
    );
    assert_eq!(
        phrase("playwright-cli state-load auth.json"),
        "load the browser storage state from auth.json"
    );
    assert_eq!(
        category("playwright-cli state-load auth.json"),
        Some(Category::Other)
    );
    assert_eq!(
        files("playwright-cli state-load auth.json").read,
        ["/srv/app/auth.json"]
    );
    assert_eq!(
        phrase("playwright-cli eval 'document.title' --filename title.json"),
        "run JavaScript in the page: `document.title`, saving the result to title.json"
    );
    assert_eq!(
        files("playwright-cli eval 'document.title' --filename title.json").written,
        ["/srv/app/title.json"]
    );
}

// ------------------------------------------------------------------ running code

#[test]
fn running_code_in_the_page() {
    let cmd = "playwright-cli eval '() => document.title'";
    assert_eq!(
        phrase(cmd),
        "run JavaScript in the page: `() => document.title`"
    );
    assert_eq!(category(cmd), Some(Category::RunCode));
    assert_eq!(
        code(cmd),
        Some(("javascript".into(), Some("() => document.title".into())))
    );
    assert_eq!(
        phrase("playwright-cli eval 'el => el.textContent' e5"),
        "run JavaScript on the element `e5`: `el => el.textContent`"
    );
    // The code is quoted, not parsed: the path inside is no target.
    assert_eq!(
        files("playwright-cli eval 'fetch(\"/api/x\", {method: \"DELETE\"})'"),
        none()
    );
    let cmd = "playwright-cli run-code 'async page => { await page.click(\"#go\"); }'";
    assert_eq!(
        phrase(cmd),
        "run Playwright code: `async page => { await page.click(\"#go\"); }`"
    );
    assert_eq!(category(cmd), Some(Category::RunCode));
    assert_eq!(
        phrase("playwright-cli run-code --filename=steps.js"),
        "run the Playwright code in steps.js"
    );
    assert_eq!(
        files("playwright-cli run-code --filename=steps.js").read,
        ["/srv/app/steps.js"]
    );
    assert_eq!(
        code("playwright-cli run-code --filename=steps.js"),
        Some(("javascript".into(), None))
    );
    assert_eq!(
        phrase("playwright-cli run-code \"$(cat steps.js)\""),
        "run Playwright code: `$(cat steps.js)`"
    );
    // Multi-line code is counted, not shown.
    assert_eq!(
        phrase("playwright-cli eval '() => {\n  const a = 1;\n  return a;\n}'"),
        "run JavaScript in the page (4 lines)"
    );
}

// ------------------------------------------------------------------ interacting

#[test]
fn interactions_that_trigger_something_are_send() {
    assert_eq!(
        phrase("playwright-cli click e12"),
        "click the element `e12` in the browser"
    );
    assert_eq!(
        phrase("playwright-cli -s=admin click e12"),
        "click the element `e12` in the browser session `admin`"
    );
    assert_eq!(
        phrase("playwright-cli click e12 right"),
        "click the element `e12` (right button) in the browser"
    );
    assert_eq!(
        phrase("playwright-cli dblclick e3"),
        "double-click the element `e3` in the browser"
    );
    assert_eq!(
        phrase("playwright-cli fill e5 hello --submit"),
        "fill the element `e5` with `hello` and submit in the browser"
    );
    assert_eq!(
        phrase("playwright-cli type 'hello' --submit"),
        "type `hello` and press Enter in the browser"
    );
    assert_eq!(
        phrase("playwright-cli press Enter"),
        "press `Enter` in the browser"
    );
    assert_eq!(
        phrase("playwright-cli drag e1 e2"),
        "drag the element `e1` to the element `e2` in the browser"
    );
    assert_eq!(
        phrase("playwright-cli mousedown"),
        "press the mouse button in the browser"
    );
    assert_eq!(
        phrase("playwright-cli dialog-accept"),
        "accept the dialog in the browser"
    );
    assert_eq!(
        phrase("playwright-cli dialog-accept 'yes'"),
        "accept the dialog with `yes` in the browser"
    );
    for cmd in [
        "playwright-cli click e12",
        "playwright-cli dblclick e3",
        "playwright-cli fill e5 x --submit",
        "playwright-cli type x --submit",
        "playwright-cli press Enter",
        "playwright-cli press Control+Enter",
        "playwright-cli press enter",
        "playwright-cli press \"$KEY\"",
        "playwright-cli keydown Enter",
        "playwright-cli drag e1 e2",
        "playwright-cli drop e1 --path /tmp/a.png",
        "playwright-cli mousedown",
        "playwright-cli mouseup right",
        "playwright-cli dialog-accept",
        "playwright-cli upload /tmp/a.png",
        "playwright-cli webmcp-call search",
    ] {
        assert_eq!(category(cmd), Some(Category::Send), "{cmd}");
    }
}

#[test]
fn interactions_that_only_change_the_page_are_other() {
    assert_eq!(
        phrase("playwright-cli fill e5 'user@example.com'"),
        "fill the element `e5` with `user@example.com` in the browser"
    );
    assert_eq!(
        phrase("playwright-cli fill e5 hi --submit false"),
        "fill the element `e5` with `hi` in the browser"
    );
    assert_eq!(
        phrase("playwright-cli type 'hello world'"),
        "type `hello world` in the browser"
    );
    assert_eq!(
        phrase("playwright-cli press Tab"),
        "press `Tab` in the browser"
    );
    assert_eq!(
        phrase("playwright-cli select e9 blue"),
        "select `blue` in the element `e9` in the browser"
    );
    assert_eq!(
        phrase("playwright-cli check e4"),
        "check the element `e4` in the browser"
    );
    assert_eq!(
        phrase("playwright-cli hover e2"),
        "hover over the element `e2` in the browser"
    );
    assert_eq!(
        phrase("playwright-cli mousemove 100 200"),
        "move the mouse to 100, 200 in the browser"
    );
    assert_eq!(
        phrase("playwright-cli mousewheel 0 -400"),
        "scroll the page by 0, -400 in the browser"
    );
    assert_eq!(
        phrase("playwright-cli dialog-dismiss"),
        "dismiss the dialog in the browser"
    );
    for cmd in [
        "playwright-cli fill e5 x",
        "playwright-cli fill e5 x --no-submit",
        "playwright-cli type x",
        "playwright-cli press Tab",
        "playwright-cli press ArrowDown",
        "playwright-cli press Control+a",
        "playwright-cli keydown Shift",
        "playwright-cli keyup Shift",
        "playwright-cli select e9 blue",
        "playwright-cli check e4",
        "playwright-cli uncheck e4",
        "playwright-cli hover e2",
        "playwright-cli mousemove 100 200",
        "playwright-cli mousewheel 0 -400",
        "playwright-cli dialog-dismiss",
    ] {
        assert_eq!(category(cmd), Some(Category::Other), "{cmd}");
    }
}

#[test]
fn uploads_read_their_files() {
    let cmd = "playwright-cli upload ./docs/a.pdf /tmp/b.png";
    assert_eq!(
        phrase(cmd),
        "upload ./docs/a.pdf and /tmp/b.png in the browser"
    );
    assert_eq!(files(cmd).read, ["/srv/app/docs/a.pdf", "/tmp/b.png"]);
    assert_eq!(files(cmd).written, Vec::<String>::new());
    let cmd = "playwright-cli drop e1 --path ./a.png";
    assert_eq!(
        phrase(cmd),
        "drop ./a.png onto the element `e1` in the browser"
    );
    assert_eq!(files(cmd).read, ["/srv/app/a.png"]);
}

#[test]
fn browser_storage() {
    assert_eq!(
        phrase("playwright-cli localstorage-set theme dark"),
        "set the local storage item `theme` to `dark`"
    );
    assert_eq!(
        category("playwright-cli localstorage-set theme dark"),
        Some(Category::Other)
    );
    assert_eq!(
        phrase("playwright-cli cookie-set sid abc --domain example.com"),
        "set the cookie `sid` to `abc`"
    );
    assert_eq!(
        phrase("playwright-cli cookie-delete sid"),
        "delete the cookie `sid`"
    );
    assert_eq!(phrase("playwright-cli cookie-clear"), "delete all cookies");
    assert_eq!(
        phrase("playwright-cli localstorage-clear"),
        "clear the local storage"
    );
    assert_eq!(
        phrase("playwright-cli sessionstorage-delete step"),
        "delete the session storage item `step`"
    );
    for cmd in [
        "playwright-cli cookie-delete sid",
        "playwright-cli cookie-clear",
        "playwright-cli localstorage-clear",
        "playwright-cli localstorage-delete theme",
        "playwright-cli sessionstorage-clear",
        "playwright-cli delete-data",
    ] {
        assert_eq!(category(cmd), Some(Category::Delete), "{cmd}");
    }
    assert_eq!(
        phrase("playwright-cli delete-data"),
        "delete the data of the browser session"
    );
}

#[test]
fn installing() {
    assert_eq!(
        phrase("playwright-cli install-browser chromium"),
        "install the browser `chromium`"
    );
    assert_eq!(
        category("playwright-cli install-browser chromium"),
        Some(Category::Fetch)
    );
    assert_eq!(
        phrase("playwright-cli install-browser --dry-run"),
        "check what installing the browsers would do"
    );
    assert_eq!(
        category("playwright-cli install-browser --dry-run"),
        Some(Category::Other)
    );
}

// ------------------------------------------------------------------ the careful side

#[test]
fn what_is_not_understood_stays_unknown() {
    // Unknown commands and options.
    unknown("playwright-cli frobnicate");
    unknown("playwright-cli click e1 --force");
    unknown("playwright-cli screenshot --path shot.png");
    unknown("playwright-cli goto https://example.com --headed");
    // A boolean option with a value is an error.
    unknown("playwright-cli screenshot --full-page=true");
    // A value option without its value.
    unknown("playwright-cli screenshot --filename");
    unknown("playwright-cli screenshot --filename --full-page");
    // Missing or extra arguments.
    unknown("playwright-cli goto");
    unknown("playwright-cli click");
    unknown("playwright-cli fill e5");
    unknown("playwright-cli resize 800 600 2");
    unknown("playwright-cli run-code");
    // Session shapes it doesn't read.
    unknown("playwright-cli -sadmin snapshot");
    unknown("playwright-cli -s snapshot");
    unknown("playwright-cli");
}

#[test]
fn minimist_reads_options_anywhere() {
    // After the arguments, and `--x=v` and `--x v` alike.
    assert_eq!(
        phrase("playwright-cli screenshot --filename a.png --full-page"),
        "save a screenshot of the full page to a.png"
    );
    // A boolean takes a following `true` / `false`.
    assert_eq!(
        category("playwright-cli fill e5 hi --submit false"),
        Some(Category::Other)
    );
    assert_eq!(
        category("playwright-cli fill e5 hi --submit true"),
        Some(Category::Send)
    );
    // Everything after `--` is an argument.
    assert_eq!(
        phrase("playwright-cli type -- --verbose"),
        "type `--verbose` in the browser"
    );
    // Also where an option would take it as its value.
    unknown("playwright-cli screenshot --filename -- a.png");
    // A number with a minus is an argument, not an option.
    assert_eq!(
        phrase("playwright-cli mousewheel -100 0"),
        "scroll the page by -100, 0 in the browser"
    );
}

#[test]
fn saving_the_result_of_code_still_runs_code() {
    let cmd = "playwright-cli eval 'document.title' --filename title.json";
    assert_eq!(category(cmd), Some(Category::RunCode));
    assert_eq!(files(cmd).written, ["/srv/app/title.json"]);
}
