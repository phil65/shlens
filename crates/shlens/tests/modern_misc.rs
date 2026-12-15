//! Directories, deleting, packing: `zoxide` and its shell functions `z` / `zi` (change to
//! a folder that can't be known), `trash` / `trash-put` and `rip` (delete by moving to a
//! trash), `ouch` (pack and unpack).

use shlens::{Category, Files, Step, Target};

fn step(cmd: &str) -> Step {
    let mut s = shlens::parse_with(cmd, Some("/home/me/proj")).steps();
    s.pop().expect(cmd)
}

fn phrase(cmd: &str) -> String {
    let s = step(cmd);
    assert!(s.op.is_some(), "{cmd}: unknown");
    s.phrase
}

fn category(cmd: &str) -> Option<Category> {
    step(cmd).op.map(|o| o.category)
}

fn inputs(cmd: &str) -> Vec<String> {
    names(step(cmd).op.expect(cmd).inputs)
}

fn outputs(cmd: &str) -> Vec<String> {
    names(step(cmd).op.expect(cmd).outputs)
}

fn names(ts: Vec<Target>) -> Vec<String> {
    ts.into_iter()
        .map(|t| match t {
            Target::Path { resolved, .. } => resolved,
            Target::Stdin => "<stdin>".into(),
            Target::Stdout => "<stdout>".into(),
            Target::Matching(m) => format!("{}/{}", m.resolved, m.patterns.join("|")),
            other => format!("{other:?}"),
        })
        .collect()
}

fn files(cmd: &str) -> Files {
    shlens::parse_with(cmd, Some("/home/me/proj")).files()
}

fn unknown(cmd: &str) {
    let s = step(cmd);
    assert!(s.op.is_none(), "{cmd}: {}", s.phrase);
}

// ------------------------------------------------------------------ zoxide, z

#[test]
fn z_changes_to_a_folder_zoxide_finds() {
    assert_eq!(phrase("z proj"), "go to the folder zoxide finds for `proj`");
    assert_eq!(category("z proj"), Some(Category::Navigate));
    assert_eq!(
        phrase("z foo bar"),
        "go to the folder zoxide finds for `foo bar`"
    );
    assert_eq!(phrase("z"), "go to the home folder");
    assert_eq!(phrase("z -"), "go back to the previous folder");
    assert_eq!(
        phrase("zi proj"),
        "choose a folder zoxide finds for `proj` and go there"
    );
    assert_eq!(category("zi"), Some(Category::Navigate));
    unknown("_ZO_FZF_OPTS='--bind x' zi");
    unknown("FZF_DEFAULT_OPTS='--preview x' zi");
}

#[test]
fn zoxide_manages_its_database() {
    assert_eq!(
        phrase("zoxide query proj"),
        "look up the folder zoxide finds for `proj`"
    );
    assert_eq!(category("zoxide query proj"), Some(Category::Find));
    assert_eq!(
        phrase("zoxide query -l"),
        "list the folders in the zoxide database"
    );
    assert_eq!(
        phrase("zoxide query -ls"),
        "list the folders in the zoxide database (with scores)"
    );
    assert_eq!(
        phrase("zoxide query -i proj"),
        "choose a folder zoxide finds for `proj`"
    );
    assert_eq!(
        phrase("zoxide add ~/code/app"),
        "add ~/code/app to the zoxide database"
    );
    assert_eq!(category("zoxide add ."), Some(Category::Write));
    assert_eq!(
        phrase("zoxide remove /tmp/old"),
        "remove /tmp/old from the zoxide database"
    );
    assert_eq!(category("zoxide remove /tmp/old"), Some(Category::Write));
    assert_eq!(phrase("zoxide init zsh"), "print the zsh setup of zoxide");
    assert_eq!(
        phrase("zoxide init bash --cmd j"),
        "print the bash setup of zoxide"
    );
    assert_eq!(category("zoxide init zsh"), Some(Category::Print));
    assert_eq!(
        phrase("zoxide import --from z z.txt"),
        "import z.txt into the zoxide database"
    );
    assert_eq!(
        inputs("zoxide import --from z z.txt"),
        ["/home/me/proj/z.txt"]
    );
    assert_eq!(
        phrase("zoxide edit"),
        "edit the zoxide database interactively"
    );
    assert_eq!(phrase("zoxide --version"), "print the zoxide version");
    unknown("zoxide");
    unknown("zoxide query --bogus");
    unknown("zoxide frobnicate");
    // Adding and removing touch no files of the paths named.
    assert_eq!(files("zoxide remove /tmp/old"), Files::default());
}

// ------------------------------------------------------------------ trash, rip

#[test]
fn trash_moves_files_to_the_trash() {
    assert_eq!(
        phrase("trash old.log build"),
        "move old.log and build to the trash"
    );
    assert_eq!(category("trash old.log"), Some(Category::Delete));
    assert_eq!(outputs("trash old.log"), ["/home/me/proj/old.log"]);
    assert_eq!(files("trash old.log").deleted, ["/home/me/proj/old.log"]);
    assert_eq!(outputs("trash build/*.o"), ["/home/me/proj/build/*.o"]);
    assert_eq!(phrase("trash -rf build"), "move build to the trash");
    assert_eq!(phrase("trash-put -v a.txt"), "move a.txt to the trash");
    assert_eq!(
        phrase("trash-put --trash-dir /mnt/t a.txt"),
        "move a.txt to the trash in /mnt/t"
    );
    assert_eq!(phrase("trash -- -x"), "move -x to the trash");
    // `trash` is several tools: trashy's subcommands are files for trash-cli.
    unknown("trash put a.txt");
    unknown("trash empty");
    unknown("trash list");
    unknown("trash restore");
    unknown("trash -c always a");
    unknown("trash");
    unknown("trash-put --trash x");
    assert_eq!(
        phrase("find . -name '*.tmp' | xargs trash"),
        "move each listed file to the trash"
    );
}

#[test]
fn rip_buries_and_restores() {
    assert_eq!(phrase("rip old.log"), "move old.log to the trash");
    assert_eq!(category("rip old.log"), Some(Category::Delete));
    assert_eq!(
        outputs("rip old.log dist"),
        ["/home/me/proj/old.log", "/home/me/proj/dist"]
    );
    assert_eq!(
        phrase("rip --graveyard ~/.g old.log"),
        "move old.log to the trash in ~/.g"
    );
    assert_eq!(
        phrase("rip -d"),
        "permanently delete everything in the trash of `rip`"
    );
    assert_eq!(category("rip --decompose"), Some(Category::Delete));
    assert_eq!(outputs("rip -d --graveyard g"), ["/home/me/proj/g"]);
    assert_eq!(
        phrase("rip -u"),
        "restore the last file moved to the trash of `rip`"
    );
    assert_eq!(category("rip -u"), Some(Category::Write));
    assert_eq!(
        phrase("rip -s"),
        "list the files moved to the trash of `rip` from the current folder"
    );
    assert_eq!(category("rip -s"), Some(Category::Find));
    assert_eq!(
        phrase("rip -su"),
        "restore the files moved to the trash of `rip` from the current folder"
    );
    // rip2's subcommands are files for rip.
    unknown("rip graveyard");
    unknown("rip completions zsh");
    assert_eq!(
        phrase("rip -u old.log"),
        "restore old.log from the trash of `rip`"
    );
    unknown("rip --bogus x");
}

// ------------------------------------------------------------------ ouch

#[test]
fn ouch_packs_and_unpacks() {
    assert_eq!(
        phrase("ouch compress src README.md out.tar.gz"),
        "pack src and README.md into out.tar.gz"
    );
    assert_eq!(category("ouch c src out.zip"), Some(Category::Archive));
    assert_eq!(
        inputs("ouch c src a.txt out.zip"),
        ["/home/me/proj/src", "/home/me/proj/a.txt"]
    );
    assert_eq!(outputs("ouch c src out.zip"), ["/home/me/proj/out.zip"]);
    assert_eq!(
        phrase("ouch decompress a.zip"),
        "unpack a.zip into the current folder"
    );
    assert_eq!(
        phrase("ouch d a.zip b.tar.gz --dir out"),
        "unpack a.zip and b.tar.gz into out"
    );
    assert_eq!(outputs("ouch d a.zip --dir out"), ["/home/me/proj/out"]);
    assert_eq!(inputs("ouch d a.zip"), ["/home/me/proj/a.zip"]);
    assert_eq!(inputs("cat a.zip | ouch d - -f zip"), ["<stdin>"]);
    // `-r` deletes the archive afterwards.
    assert_eq!(
        phrase("ouch d -r a.zip"),
        "unpack a.zip into the current folder, then delete a.zip"
    );
    assert_eq!(category("ouch d -r a.zip"), Some(Category::Delete));
    assert_eq!(files("ouch d -r a.zip").deleted, ["/home/me/proj/a.zip"]);
    assert_eq!(phrase("ouch list a.zip"), "list the contents of a.zip");
    assert_eq!(phrase("ouch ls -t a.zip"), "list the contents of a.zip");
    assert_eq!(
        phrase("ouch -y compress src out.zip"),
        "pack src into out.zip"
    );
    unknown("ouch compress out.zip");
    unknown("ouch compress src *.zip");
    unknown("ouch bogus a.zip");
    unknown("ouch d --bogus a.zip");
}
