//! The handlers of `ops/files.rs` read options from the tools' complete option tables: a
//! value option's value is never a file, an option they don't know leaves the command
//! unknown, and options that change which files a command touches are read.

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

fn files(cmd: &str) -> shlens::Files {
    shlens::parse(cmd).files()
}

fn read(cmd: &str) -> Vec<String> {
    files(cmd).read
}

fn written(cmd: &str) -> Vec<String> {
    files(cmd).written
}

fn deleted(cmd: &str) -> Vec<String> {
    files(cmd).deleted
}

// ------------------------------------------------------------------ cp, mv, ln

#[test]
fn copy_values_are_no_sources() {
    assert_eq!(read("cp --sparse always a.txt b.txt"), ["a.txt"]);
    assert_eq!(read("cp --suffix .bak a.txt b.txt"), ["a.txt"]);
    assert_eq!(read("cp -S .bak a.txt b.txt"), ["a.txt"]);
    assert_eq!(read("cp -S.bak a.txt b.txt"), ["a.txt"]);
    assert_eq!(read("cp --target-directory build a.txt"), ["a.txt"]);
    assert_eq!(written("cp --target-directory=build a.txt"), ["build"]);
    assert_eq!(written("cp -t build a.txt b.txt"), ["build"]);
    // Abbreviated long options, options after operands, clusters.
    assert_eq!(written("cp --target build a.txt"), ["build"]);
    assert_eq!(
        phrase("cp a.txt build/ -rv"),
        "copy a.txt to build/ (with everything inside)"
    );
    assert_eq!(
        phrase("cp -rvt build src"),
        "copy src to build (with everything inside)"
    );
    assert_eq!(
        phrase("cp --recur src build"),
        "copy src to build (with everything inside)"
    );
    assert_eq!(phrase("cp -- -a.txt b.txt"), "copy -a.txt to b.txt");
}

#[test]
fn copy_backups_and_links() {
    for cmd in [
        "cp -b a.txt b.txt",
        "cp --backup a.txt b.txt",
        "cp --backup=numbered a.txt b.txt",
        "cp -S .orig a.txt b.txt",
    ] {
        assert_eq!(
            phrase(cmd),
            "copy a.txt to b.txt, keeping backups of replaced files",
            "{cmd}"
        );
    }
    assert_eq!(
        phrase("cp --backup=none a.txt b.txt"),
        "copy a.txt to b.txt"
    );
    // `--backup CONTROL` needs the `=`: the next word is a source.
    assert_eq!(
        read("cp --backup numbered a.txt b.txt"),
        ["numbered", "a.txt"]
    );
    assert_eq!(
        phrase("cp -s a.txt b.txt"),
        "create symlinks to a.txt in b.txt"
    );
    assert_eq!(
        phrase("cp -l a.txt b.txt"),
        "create hard links to a.txt in b.txt"
    );
}

#[test]
fn copy_unknown_options() {
    unknown("cp --frobnicate a.txt b.txt");
    unknown("cp -Y a.txt b.txt");
    unknown("cp --re a.txt b.txt"); // --recursive, --reflink, --remove-destination
    unknown("cp --sparse=always=x a.txt b.txt -t");
    unknown("cp -t build -T a.txt");
    unknown("cp -$FLAGS a.txt b.txt");
    unknown("cp --suffix {.a,.b} a.txt b.txt");
    unknown("cp -S{.a,.b} a.txt b.txt");
    // GNU takes the next word as the value, uutils as a source.
    unknown("cp --no-preserve mode a.txt b.txt");
    assert_eq!(read("cp --no-preserve=mode a.txt b.txt"), ["a.txt"]);
    assert_eq!(phrase("cp --help"), "show the help of `cp`");
    assert_eq!(phrase("cp --version"), "print the cp version");
}

#[test]
fn move_options() {
    assert_eq!(
        phrase("mv -t build a.txt b.txt"),
        "move a.txt and b.txt to build"
    );
    assert_eq!(deleted("mv -S .old a.txt b.txt"), ["a.txt"]);
    assert_eq!(
        phrase("mv -b a.txt b.txt"),
        "rename a.txt to b.txt, keeping backups of replaced files"
    );
    assert_eq!(
        phrase("mv --update=older a.txt build/"),
        "move a.txt to build/"
    );
    // `--exchange` swaps the two: neither is gone.
    assert_eq!(phrase("mv --exchange a.txt b.txt"), "swap a.txt and b.txt");
    assert!(deleted("mv --exchange a.txt b.txt").is_empty());
    assert_eq!(written("mv --exchange a.txt b.txt"), ["a.txt", "b.txt"]);
    unknown("mv --exchange a.txt b.txt c.txt");
    unknown("mv --frobnicate a.txt b.txt");
    unknown("mv -Y a.txt b.txt");
}

#[test]
fn link_options() {
    // `ln -t DIR TARGET` makes the link in DIR.
    assert_eq!(
        phrase("ln -s -t build ../notes.txt"),
        "create a symlink in build pointing to ../notes.txt"
    );
    assert_eq!(written("ln -s -t build ../notes.txt"), ["build"]);
    assert_eq!(
        phrase("ln -sf ../shared/notes.txt notes.txt"),
        "create a symlink notes.txt pointing to ../shared/notes.txt"
    );
    // A symlink's text is read from the link's folder: not a file read here.
    assert!(read("ln -s ../shared/notes.txt build/notes.txt").is_empty());
    assert_eq!(read("ln -s /srv/notes.txt notes.txt"), ["/srv/notes.txt"]);
    assert_eq!(
        read("ln -sr build/notes.txt notes.txt"),
        ["build/notes.txt"]
    );
    assert_eq!(read("ln notes.txt build/notes.txt"), ["notes.txt"]);
    assert_eq!(written("ln -S .old -b a.txt b.txt"), ["b.txt"]);
    unknown("ln -Y a.txt b.txt");
}

// ------------------------------------------------------------------ listing and info

#[test]
fn list_options() {
    assert_eq!(phrase("ls --color always"), "list always");
    assert_eq!(phrase("ls --color=always src"), "list src");
    assert_eq!(phrase("ls -w 80 src"), "list src");
    assert_eq!(phrase("ls --width 80 src"), "list src");
    assert_eq!(phrase("ls -I '*.o' src"), "list src");
    assert_eq!(phrase("ls --hide '*.o' src"), "list src");
    assert_eq!(phrase("ls --sort=size src"), "list src");
    assert_eq!(phrase("ls --format long src"), "list src");
    assert_eq!(
        phrase("ls src -la"),
        "list src (with details, including hidden files)"
    );
    assert_eq!(
        phrase("ls --almost src"),
        "list src (including hidden files)"
    );
    assert_eq!(phrase("ls -ld src"), "show the entry for src");
    // `-T` takes a value in GNU ls, none in BSD ls.
    unknown("ls -lT src");
    unknown("ls --frobnicate src");
    unknown("ls -y src");
}

#[test]
fn tree_options() {
    assert_eq!(
        phrase("tree -L 2 src"),
        "show the folder tree of src (2 levels deep)"
    );
    assert_eq!(
        phrase("tree -aL2 src"),
        "show the folder tree of src (2 levels deep)"
    );
    assert_eq!(
        phrase("tree -I node_modules src"),
        "show the folder tree of src"
    );
    assert_eq!(
        phrase("tree --filelimit 50 src"),
        "show the folder tree of src"
    );
    assert_eq!(
        phrase("tree src --charset=utf8"),
        "show the folder tree of src"
    );
    assert_eq!(
        phrase("tree -o tree.txt src"),
        "write the folder tree of src to tree.txt"
    );
    assert_eq!(written("tree -o tree.txt src"), ["tree.txt"]);
    // Exact long names only.
    unknown("tree --noreps src");
    unknown("tree -R src");
    unknown("tree --fromfile list.txt");
    unknown("tree -y src");
}

#[test]
fn disk_usage_options() {
    assert_eq!(read("du --exclude node_modules src"), ["src"]);
    assert_eq!(read("du -d 1 src"), ["src"]);
    assert_eq!(read("du --max-depth 1 -h src"), ["src"]);
    assert_eq!(read("du -X skip.txt src"), ["src", "skip.txt"]);
    assert_eq!(read("du -B 1M src"), ["src"]);
    assert_eq!(read("du -t 1M src"), ["src"]);
    assert_eq!(phrase("du -sh src"), "measure the size of src");
    assert_eq!(
        phrase("du --files0-from=list.txt"),
        "measure the size of the files listed in list.txt and everything inside"
    );
    assert_eq!(read("du --files0-from list.txt"), ["list.txt"]);
    unknown("du --frobnicate src");
    unknown("du -y src");
}

#[test]
fn file_info_options() {
    assert_eq!(read("stat -c %s notes.txt"), ["notes.txt"]);
    assert_eq!(read("stat --format '%s' notes.txt"), ["notes.txt"]);
    assert_eq!(read("stat --printf '%s' notes.txt"), ["notes.txt"]);
    assert_eq!(read("file -m magic.txt notes.txt"), ["notes.txt"]);
    assert_eq!(read("file -e ascii notes.txt"), ["notes.txt"]);
    assert_eq!(read("file -f list.txt"), ["list.txt"]);
    assert_eq!(
        phrase("file -f list.txt"),
        "detect the file type of the files listed in list.txt"
    );
    assert_eq!(
        read("realpath --relative-to build notes.txt"),
        ["notes.txt"]
    );
    assert_eq!(read("readlink -f notes.txt"), ["notes.txt"]);
    unknown("file -C -m magic.txt");
    unknown("stat --frobnicate notes.txt");
    unknown("readlink -y notes.txt");
    unknown("realpath --frobnicate notes.txt");
}

#[test]
fn locate_and_names() {
    assert_eq!(phrase("which -a python3"), "locate the command `python3`");
    assert_eq!(phrase("type -t ls"), "locate the command `ls`");
    // A builtin's options end at the first name.
    assert_eq!(phrase("type ls -t"), "locate the command `ls` and `-t`");
    assert_eq!(phrase("whereis -b ls"), "locate the command `ls`");
    unknown("which --frobnicate python3");
    unknown("whereis -B /bin -f ls");
    assert_eq!(
        phrase("basename src/notes.txt .txt"),
        "get the file name of src/notes.txt"
    );
    assert_eq!(
        phrase("basename -a src/a.txt src/b.txt"),
        "get the file name of src/a.txt and src/b.txt"
    );
    assert_eq!(
        phrase("basename -s .txt src/a.txt"),
        "get the file name of src/a.txt"
    );
    assert_eq!(
        phrase("dirname -z src/a.txt"),
        "get the parent folder of src/a.txt"
    );
    unknown("basename --frobnicate src/a.txt");
    assert_eq!(
        phrase("printf -v line '%s' x"),
        "print `x` formatted as `%s`"
    );
    assert_eq!(phrase("printf -- '-%s' x"), "print `x` formatted as `-%s`");
    unknown("printf -x '%s' a");
}

// ------------------------------------------------------------------ creating and deleting

#[test]
fn create_options() {
    assert_eq!(written("mkdir -m 755 build"), ["build"]);
    assert_eq!(written("mkdir --mode 755 build"), ["build"]);
    assert_eq!(written("mkdir build -pv"), ["build"]);
    // uutils takes the next word as the context, GNU as a folder.
    unknown("mkdir --context ctx build");
    assert_eq!(written("mkdir --context=ctx build"), ["build"]);
    unknown("mkdir --frobnicate build");
    assert_eq!(phrase("mktemp -p build x.XXX"), "create a temporary file");
    assert_eq!(phrase("mktemp --tmpdir -d"), "create a temporary folder");
    unknown("mktemp -y");
    assert_eq!(written("touch -t 202001010000 notes.txt"), ["notes.txt"]);
    assert_eq!(written("touch -d yesterday notes.txt"), ["notes.txt"]);
    assert_eq!(read("touch -r ref.txt notes.txt"), ["ref.txt"]);
    assert_eq!(written("touch -r ref.txt notes.txt"), ["notes.txt"]);
    unknown("touch --frobnicate notes.txt");
}

#[test]
fn delete_options() {
    assert_eq!(deleted("rm --interactive=never a.txt"), ["a.txt"]);
    // `--interactive WHEN` needs the `=`.
    assert_eq!(deleted("rm --interactive never a.txt"), ["never", "a.txt"]);
    assert_eq!(
        phrase("rm build -rf"),
        "delete build (with everything inside)"
    );
    assert_eq!(
        phrase("rm --recurs build"),
        "delete build (with everything inside)"
    );
    assert_eq!(phrase("rm -- -f"), "delete -f");
    unknown("rm --frobnicate build");
    unknown("rm -y build");
    unknown("rm -$FLAGS build");
    unknown("unlink -f a.txt");
    assert_eq!(
        deleted("rmdir -p build/out/logs"),
        ["build/out/logs", "build/out", "build"]
    );
    assert_eq!(
        phrase("rmdir -p build/out"),
        "delete the empty folder build/out and its empty parents"
    );
    unknown("rmdir --frobnicate build");
}

#[test]
fn permission_options() {
    assert_eq!(
        phrase("chmod -R 755 build"),
        "set permissions of build to `755` (with everything inside)"
    );
    assert_eq!(
        phrase("chmod -x run.sh"),
        "set permissions of run.sh to `-x`"
    );
    assert_eq!(
        phrase("chmod -R -w build"),
        "set permissions of build to `-w` (with everything inside)"
    );
    assert_eq!(phrase("chmod -v +x run.sh"), "make run.sh executable");
    // `--reference` takes the mode from a file: every operand is a target.
    assert_eq!(
        phrase("chmod --reference ref.txt notes.txt"),
        "copy the permissions of ref.txt to notes.txt"
    );
    assert_eq!(read("chmod --reference=ref.txt notes.txt"), ["ref.txt"]);
    assert_eq!(
        written("chmod --reference=ref.txt notes.txt"),
        ["notes.txt"]
    );
    assert_eq!(
        phrase("chown --from root:root web1 notes.txt"),
        "change the owner of notes.txt to `web1`"
    );
    unknown("chmod --frobnicate 755 build");
    unknown("chown -y web1 notes.txt");
}

#[test]
fn tee_and_split_options() {
    assert_eq!(written("tee -a log.txt"), ["log.txt"]);
    assert_eq!(
        phrase("tee --append log.txt"),
        "append the input to log.txt and pass it on"
    );
    assert_eq!(written("tee --output-error=warn log.txt"), ["log.txt"]);
    unknown("tee -y log.txt");
    assert_eq!(read("split -l 10 in.txt part_"), ["in.txt"]);
    assert_eq!(read("split -a 3 -d in.txt part_"), ["in.txt"]);
    assert_eq!(
        read("split --additional-suffix .csv in.txt part_"),
        ["in.txt"]
    );
    assert_eq!(
        phrase("split -n 4 in.txt"),
        "split in.txt into pieces (4 parts)"
    );
    // `--filter` runs a command for each piece.
    unknown("split --filter 'gzip > $FILE.gz' in.txt");
    unknown("split -y in.txt");
}

#[test]
fn base64_options() {
    assert_eq!(read("base64 -w 0 notes.txt"), ["notes.txt"]);
    assert_eq!(read("base64 --wrap 0 notes.txt"), ["notes.txt"]);
    assert_eq!(
        phrase("base64 -D token.b64"),
        "decode token.b64 from base64"
    );
    unknown("base64 -o out.txt notes.txt");
}

// ------------------------------------------------------------------ archives

#[test]
fn tar_values_are_no_files() {
    assert_eq!(read("tar --exclude x -cf a.tar build"), ["build"]);
    assert_eq!(read("tar -cf a.tar --exclude=*.log build"), ["build"]);
    assert_eq!(read("tar --mtime 2020-01-01 -cf a.tar build"), ["build"]);
    assert_eq!(read("tar --owner 0 --group 0 -cf a.tar build"), ["build"]);
    assert_eq!(read("tar -cf a.tar -b 20 build"), ["build"]);
    assert_eq!(written("tar --create --file a.tar build"), ["a.tar"]);
    assert_eq!(written("tar --cre --file=a.tar build"), ["a.tar"]);
    // `--fi` may be `--file` or `--files-from`.
    unknown("tar --cre --fi=a.tar build");
    assert_eq!(read("tar -czf a.tgz --transform 's/^/x/' build"), ["build"]);
    // Old style: the values follow the letters in order.
    assert_eq!(phrase("tar xvf a.tar"), "unpack a.tar");
    assert_eq!(
        phrase("tar cfC a.tar build notes.txt"),
        "pack build/notes.txt into a.tar"
    );
    assert_eq!(read("tar cfC a.tar build notes.txt"), ["build/notes.txt"]);
}

#[test]
fn tar_folders_and_lists() {
    // `-C DIR` applies to the names after it.
    assert_eq!(read("tar -czf a.tgz -C src ."), ["src"]);
    assert_eq!(phrase("tar -czf a.tgz -C src ."), "pack src into a.tgz");
    assert_eq!(
        phrase("tar -czf a.tgz notes.txt -C src lib"),
        "pack notes.txt and src/lib into a.tgz"
    );
    assert_eq!(
        read("tar -czf a.tgz notes.txt -C src lib"),
        ["notes.txt", "src/lib"]
    );
    assert_eq!(read("tar -czf a.tgz -C src -C lib x"), ["src/lib/x"]);
    assert_eq!(written("tar -czf a.tgz -C src ."), ["a.tgz"]);
    assert_eq!(phrase("tar -xzf a.tgz -C out"), "unpack a.tgz into out");
    assert_eq!(written("tar -xzf a.tgz -C out"), ["out"]);
    assert_eq!(
        phrase("tar -cf a.tar -T list.txt"),
        "pack the files listed in list.txt into a.tar"
    );
    assert_eq!(read("tar -cf a.tar -T list.txt"), ["list.txt"]);
    assert_eq!(
        read("tar -cf a.tar -X skip.txt build"),
        ["build", "skip.txt"]
    );
    assert_eq!(
        shlens::parse("find . -name '*.txt' | tar -cf a.tar -T -").steps()[1].phrase,
        "pack the files listed in the input into a.tar"
    );
    assert_eq!(
        phrase("tar -xOf a.tar notes.txt"),
        "unpack a.tar (only notes.txt) to stdout"
    );
    assert!(written("tar -xOf a.tar notes.txt").is_empty());
}

#[test]
fn tar_modes() {
    // `--remove-files` deletes what it packs.
    assert_eq!(
        phrase("tar -cf a.tar --remove-files build"),
        "move build into a.tar"
    );
    assert_eq!(deleted("tar -cf a.tar --remove-files build"), ["build"]);
    assert_eq!(
        phrase("tar --delete -f a.tar notes.txt"),
        "delete notes.txt from a.tar"
    );
    assert_eq!(written("tar --delete -f a.tar notes.txt"), ["a.tar"]);
    assert_eq!(phrase("tar -rf a.tar notes.txt"), "add notes.txt to a.tar");
    assert_eq!(read("tar -rf a.tar notes.txt"), ["notes.txt"]);
    assert_eq!(
        phrase("tar -df a.tar"),
        "compare a.tar with the files on disk"
    );
    assert_eq!(
        phrase("tar -xPf a.tar"),
        "unpack a.tar, keeping absolute paths"
    );
    unknown("tar -f a.tar");
    unknown("tar -cxf a.tar build");
    assert_eq!(phrase("tar --version"), "print the tar version");
}

#[test]
fn tar_unknown_options() {
    // They run programs.
    unknown("tar --use-compress-program zstd -cf a.tar build");
    unknown("tar -I zstd -cf a.tar build");
    unknown("tar --to-command 'cat' -xf a.tar");
    unknown("tar --checkpoint-action=exec=sh -cf a.tar build");
    unknown("tar -F next.sh -cf a.tar build");
    // They write other files.
    unknown("tar -g snap.txt -cf a.tar build");
    unknown("tar --index-file out.txt -cvf a.tar build");
    // bsdtar reads these differently.
    unknown("tar -s /a/b/ -cf a.tar build");
    unknown("tar -cHf pax a.tar build");
    unknown("tar -cf a.tar @other.tar");
    unknown("tar --frobnicate -cf a.tar build");
    unknown("tar cyf a.tar build");
    unknown("TAR_OPTIONS=--remove-files tar -cf a.tar build");
    unknown("tar -cf a.tar -f b.tar build");
}

/// An archive the shell may make several words is one when tar only reads it: the
/// other matches would name entries.
#[test]
fn tar_reads_a_glob_archive() {
    assert_eq!(phrase("tar xzf *.tgz"), "unpack *.tgz");
    assert_eq!(
        phrase("tar -tzf build/*.tgz"),
        "list the contents of build/*.tgz"
    );
    assert_eq!(written("tar xzf *.tgz -C out"), ["out"]);
    let s = step("tar xzf *.tgz");
    assert!(matches!(
        &s.op.unwrap().inputs[0],
        shlens::Target::Path { glob: true, .. }
    ));
    // Writing it, or another value that may split, stays unknown.
    unknown("tar czf *.tgz build");
    unknown("tar -xzf a.tgz -C out*");
}

#[test]
fn compressor_options() {
    assert_eq!(deleted("gzip -S .z notes.txt"), ["notes.txt"]);
    assert_eq!(written("gzip --suffix .z notes.txt"), ["notes.txt.z"]);
    assert_eq!(
        phrase("gzip -9k notes.txt"),
        "compress notes.txt into notes.txt.gz (keeping the original)"
    );
    assert_eq!(
        phrase("gzip -t notes.txt.gz"),
        "test the integrity of notes.txt.gz"
    );
    assert_eq!(
        phrase("gzip -r build"),
        "compress build (recursively, each file replaced by its compressed file)"
    );
    assert_eq!(
        phrase("gzip -dc notes.txt.gz"),
        "decompress notes.txt.gz to stdout"
    );
    assert_eq!(
        phrase("xz -T 4 notes.txt"),
        "compress notes.txt into notes.txt.xz (replacing it)"
    );
    assert_eq!(
        phrase("xz --memlimit 1G -d notes.txt.xz"),
        "decompress notes.txt.xz into notes.txt (replacing it)"
    );
    assert_eq!(
        phrase("bzip2 -dk notes.txt.bz2"),
        "decompress notes.txt.bz2 into notes.txt (keeping the original)"
    );
    assert_eq!(
        phrase("zstd -19 -T0 notes.txt"),
        "compress notes.txt into notes.txt.zst"
    );
    assert_eq!(
        phrase("zstd -o notes.zst notes.txt"),
        "compress notes.txt into notes.zst"
    );
    assert_eq!(written("zstd -o notes.zst notes.txt"), ["notes.zst"]);
    assert_eq!(
        phrase("zstd --rm notes.txt"),
        "compress notes.txt into notes.txt.zst (replacing it)"
    );
    assert_eq!(phrase("gzip --help"), "show the help of `gzip`");
    unknown("gzip --frobnicate notes.txt");
    unknown("gzip -y notes.txt");
    unknown("bzip2 --decomp notes.txt.bz2");
    unknown("xz --files=list.txt");
    unknown("zstd --output-dir-flat out notes.txt");
    unknown("GZIP=-k gzip notes.txt");
}

#[test]
fn zip_options() {
    assert_eq!(
        phrase("zip -r out.zip build -x '*.log'"),
        "pack build into the zip archive out.zip (with everything inside)"
    );
    assert_eq!(written("zip -r out.zip build -x '*.log'"), ["out.zip"]);
    assert_eq!(read("zip -r out.zip build -x '*.log'"), ["build"]);
    assert_eq!(
        phrase("zip -m out.zip notes.txt"),
        "move notes.txt into out.zip"
    );
    assert_eq!(deleted("zip -m out.zip notes.txt"), ["notes.txt"]);
    assert_eq!(
        phrase("zip -d out.zip notes.txt"),
        "delete notes.txt from out.zip"
    );
    assert!(read("zip -d out.zip notes.txt").is_empty());
    unknown("zip -TT 'unzip -t' out.zip notes.txt");
    unknown("zip -O other.zip out.zip notes.txt");
    unknown("zip --frobnicate out.zip notes.txt");
}

#[test]
fn unzip_options() {
    assert_eq!(phrase("unzip -o a.zip -d out"), "unpack a.zip into out");
    assert_eq!(written("unzip -o a.zip -d out"), ["out"]);
    assert_eq!(written("unzip -qo a.zip -dout"), ["out"]);
    // The names after the archive are inside it, not files here.
    assert_eq!(read("unzip a.zip notes.txt -d out"), ["a.zip"]);
    assert_eq!(
        phrase("unzip a.zip notes.txt -d out"),
        "unpack a.zip into out (only notes.txt)"
    );
    assert_eq!(phrase("unzip a.zip -x skip.txt"), "unpack a.zip");
    assert_eq!(phrase("unzip -l a.zip"), "list the contents of a.zip");
    assert_eq!(
        phrase("unzip -p a.zip notes.txt"),
        "unpack a.zip (only notes.txt) to stdout"
    );
    unknown("unzip -P secret a.zip");
    unknown("unzip -Z a.zip");
    unknown("UNZIP=-o unzip a.zip");
}

// ------------------------------------------------------------------ review findings

/// A word in option position that is only known at runtime, or that the shell may turn
/// into file names (`-?`), is no option shlens knows.
#[test]
fn option_words_the_shell_changes() {
    unknown("unzip -$l archive.zip");
    unknown("tar ?f a.tar build");
    unknown("tar -?");
    unknown("zip -$m out.zip notes.txt");
    unknown("ls -$FLAGS src");
    // Quoted, `-?` is tar's help.
    assert_eq!(phrase("tar '-?'"), "show the help of `tar`");
}

/// A switch whose long form takes an optional value: the short one takes none, the rest
/// of its cluster are more options.
#[test]
fn short_switches_of_optional_long_values() {
    assert_eq!(read("ls -FI '*.bak' build"), ["build"]);
    assert_eq!(
        phrase("ls -Fla build"),
        "list build (with details, including hidden files)"
    );
    unknown("ls -FZq9 build");
    assert_eq!(read("zstd -3o out.zst in.txt"), ["in.txt"]);
    assert_eq!(written("zstd -3o out.zst in.txt"), ["out.zst"]);
    assert_eq!(
        phrase("zstd -1d notes.zst"),
        "decompress notes.zst into notes"
    );
    assert_eq!(
        phrase("zstd -T2kf notes.txt"),
        "compress notes.txt into notes.txt.zst (keeping the original)"
    );
    unknown("zstd -of2.zst in.txt");
}

#[test]
fn tar_findings() {
    assert_eq!(read("tar -cf a.tar --add-file=notes.txt"), ["notes.txt"]);
    assert_eq!(read("tar -cf a.tar -C src --add-file=lib"), ["src/lib"]);
    assert_eq!(
        phrase("tar -rf a.tar --remove-files notes.txt"),
        "move notes.txt into a.tar"
    );
    assert_eq!(
        deleted("tar -rf a.tar --remove-files notes.txt"),
        ["notes.txt"]
    );
    assert_eq!(
        deleted("tar -uf a.tar --remove-files notes.txt"),
        ["notes.txt"]
    );
    // It deletes folders on disk that are in the archive, with what is in them.
    unknown("tar -xf a.tar --recursive-unlink");
    assert_eq!(
        phrase("tar -xf a.tar -C out --overwrite"),
        "unpack a.tar into out"
    );
    assert_eq!(phrase("tar -xUf a.tar -C out"), "unpack a.tar into out");
}

/// A lone `@` ends zip's `-x` / `-i` lists (`zip -h2`).
#[test]
fn zip_lists_end_at_at() {
    assert_eq!(
        phrase("zip -m a.zip -x '*.tmp' @ notes.txt"),
        "move notes.txt into a.zip"
    );
    assert_eq!(
        deleted("zip -m a.zip -x '*.tmp' @ notes.txt"),
        ["notes.txt"]
    );
    unknown("zip a.zip @ notes.txt");
}

/// The mode with a dash is looked for before `--` only.
#[test]
fn chmod_dash_mode_before_double_dash() {
    assert_eq!(phrase("chmod 644 -- -x"), "set permissions of -x to `644`");
    assert_eq!(written("chmod 644 -- -x"), ["-x"]);
    // Both chmods take `-x` as the mode here, `644` as a file.
    assert_eq!(
        phrase("chmod 644 -x notes.txt"),
        "set permissions of 644 and notes.txt to `-x`"
    );
}

/// What the compressors write and delete: the name is certain from the suffix.
#[test]
fn compressor_files() {
    assert_eq!(written("gzip notes.txt"), ["notes.txt.gz"]);
    assert_eq!(deleted("gzip notes.txt"), ["notes.txt"]);
    assert_eq!(
        phrase("gzip notes.txt"),
        "compress notes.txt into notes.txt.gz (replacing it)"
    );
    assert_eq!(written("gzip -k notes.txt"), ["notes.txt.gz"]);
    assert!(deleted("gzip -k notes.txt").is_empty());
    assert!(written("gzip -c notes.txt").is_empty());
    assert!(deleted("gzip -c notes.txt").is_empty());
    assert_eq!(written("gzip -S .z notes.txt"), ["notes.txt.z"]);
    assert_eq!(written("gunzip notes.txt.gz"), ["notes.txt"]);
    assert_eq!(deleted("gunzip notes.txt.gz"), ["notes.txt.gz"]);
    assert_eq!(written("gzip -d build.tgz"), ["build.tar"]);
    assert_eq!(written("gzip -dS .zz notes.txt.zz"), ["notes.txt"]);
    // gzip skips a file with an unknown suffix; -N takes the name from the archive.
    assert!(written("gunzip notes.txt").is_empty());
    assert!(written("gunzip -N notes.gz").is_empty());
    assert_eq!(
        phrase("gunzip -N notes.gz"),
        "decompress notes.gz (under the name stored in it, replacing it)"
    );
    // A folder or a glob: the names are not known.
    assert!(written("gzip -r build").is_empty());
    assert!(written("gzip *.log").is_empty());
    assert_eq!(
        phrase("gzip *.log"),
        "compress *.log (each replaced by its compressed file)"
    );
    assert_eq!(written("bzip2 notes.txt"), ["notes.txt.bz2"]);
    assert_eq!(written("bunzip2 notes.txt.bz2"), ["notes.txt"]);
    assert_eq!(written("bunzip2 notes.foo"), ["notes.foo.out"]);
    assert_eq!(written("xz notes.txt"), ["notes.txt.xz"]);
    assert_eq!(written("unxz build.txz"), ["build.tar"]);
    assert!(written("unxz notes.foo").is_empty());
    // zstd keeps the original unless --rm.
    assert_eq!(written("zstd notes.txt"), ["notes.txt.zst"]);
    assert!(deleted("zstd notes.txt").is_empty());
    assert_eq!(deleted("zstd --rm notes.txt"), ["notes.txt"]);
    assert_eq!(written("unzstd notes.txt.zst"), ["notes.txt"]);
}

/// A compressor run once per found file: the name it writes is one per file, not a name
/// to spell out.
#[test]
fn compressors_per_found_file() {
    let phrases = |cmd: &str| -> Vec<String> {
        shlens::parse(cmd)
            .steps()
            .into_iter()
            .map(|s| s.phrase)
            .collect()
    };
    assert_eq!(
        phrases(r"find . -name '*.log' -exec gzip {} \;")[1],
        "compress each found file (replacing it)"
    );
    assert_eq!(
        phrases("fd -e log -x gzip -k {}")[1],
        "compress each found file (keeping the original)"
    );
    assert_eq!(
        phrases("ls | xargs -I{} gunzip logs/{}")[1],
        "decompress logs/<each input> (replacing it)"
    );
}

#[test]
fn split_and_extract_outputs() {
    assert_eq!(written("split -l 10 in.txt part_"), ["part_*"]);
    assert_eq!(written("split in.txt"), ["x*"]);
    assert_eq!(
        written("split --additional-suffix=.csv in.txt out/part_"),
        ["out/part_*.csv"]
    );
    assert!(written("split -n 1/4 in.txt").is_empty());
    assert!(written("split -n l/2/4 in.txt").is_empty());
    assert_eq!(written("split -n 4 in.txt"), ["x*"]);
    assert_eq!(written("tar -xzf a.tgz"), ["."]);
    assert_eq!(
        shlens::parse_with("tar -xzf a.tgz", Some("/work"))
            .files()
            .written,
        ["/work"]
    );
    assert_eq!(written("unzip a.zip"), ["."]);
}

#[test]
fn install_options_and_targets() {
    assert_eq!(
        phrase("install -Dm 755 app /usr/local/bin/app"),
        "install app to /usr/local/bin/app (mode `755`)"
    );
    assert_eq!(read("install -Dm 755 app /usr/local/bin/app"), ["app"]);
    assert_eq!(
        written("install -Dm 755 app /usr/local/bin/app"),
        ["/usr/local/bin/app"]
    );
    assert_eq!(
        phrase("install -d -m 755 -o root -g staff build/out"),
        "create folder build/out (mode `755`, owner `root`, group `staff`)"
    );
    assert_eq!(written("install -d a b"), ["a", "b"]);
    assert!(read("install -d a b").is_empty());
    assert_eq!(
        phrase("install -s -t /usr/local/bin a b"),
        "install a and b to /usr/local/bin (stripped)"
    );
    assert_eq!(read("install -t /usr/local/bin a b"), ["a", "b"]);
    assert_eq!(written("install -t /usr/local/bin a b"), ["/usr/local/bin"]);
    assert_eq!(
        phrase("install -b a b"),
        "install a to b, keeping backups of replaced files"
    );
    assert_eq!(phrase("install --version"), "print the install version");
    // `--strip-program` runs a program; detached `--context` differs across tools.
    unknown("install --strip-program=./evil -s a b");
    unknown("install --context x a b");
    unknown("install -d -t dir a");
    unknown("install -T a b c");
    unknown("install a");
    unknown("install --bogus a b");
}

#[test]
fn dd_operands_and_targets() {
    assert_eq!(
        phrase("dd if=/dev/zero of=disk.img bs=1M count=10 status=progress"),
        "copy /dev/zero to disk.img (10 blocks of 1M)"
    );
    assert_eq!(
        written("dd if=/dev/zero of=disk.img bs=1M count=10"),
        ["disk.img"]
    );
    assert_eq!(read("dd if=a.img of=b.img bs=4M"), ["a.img"]);
    assert_eq!(written("dd if=a.img of=b.img bs=4M"), ["b.img"]);
    assert_eq!(
        step("dd if=a.img of=b.img").op.unwrap().category,
        shlens::Category::Write
    );
    // Writing to /dev/null is a read, not a file write.
    assert!(written("dd if=a.bin of=/dev/null bs=4k").is_empty());
    assert_eq!(
        step("dd if=a.bin of=/dev/null bs=4k").op.unwrap().category,
        shlens::Category::Read
    );
    assert_eq!(
        step("dd if=a.bin conv=ucase").op.unwrap().category,
        shlens::Category::Transform
    );
    assert_eq!(phrase("dd --help"), "show the help of `dd`");
    unknown("dd bogus=1");
    unknown("dd bareword");
    unknown("dd if=a of=*.img");
    assert!(shlens::parse("ls | xargs dd if=a").steps()[1].op.is_none());
}

#[test]
fn truncate_and_shred() {
    assert_eq!(phrase("truncate -s 0 app.log"), "empty app.log");
    assert_eq!(written("truncate -s 0 app.log"), ["app.log"]);
    assert_eq!(
        phrase("truncate -s 10M disk.img"),
        "set the size of disk.img to 10M"
    );
    assert_eq!(phrase("truncate -s +1K a.bin"), "resize a.bin (+1K)");
    assert_eq!(
        phrase("truncate -r ref.bin a.bin"),
        "set the size of a.bin to match ref.bin"
    );
    assert_eq!(read("truncate -r ref.bin a.bin"), ["ref.bin"]);
    assert_eq!(written("truncate -r ref.bin a.bin"), ["a.bin"]);
    unknown("truncate app.log");
    unknown("truncate --bogus -s 0 app.log");

    assert_eq!(
        phrase("shred secret.key"),
        "overwrite secret.key with random data"
    );
    assert_eq!(written("shred secret.key"), ["secret.key"]);
    assert!(deleted("shred secret.key").is_empty());
    assert_eq!(
        step("shred secret.key").op.unwrap().category,
        shlens::Category::Edit
    );
    assert_eq!(
        phrase("shred -uz -n 5 secret.key"),
        "overwrite and delete secret.key (5 passes, then zeros)"
    );
    assert_eq!(deleted("shred -u secret.key"), ["secret.key"]);
    assert!(written("shred -u secret.key").is_empty());
    assert_eq!(
        step("shred -u secret.key").op.unwrap().category,
        shlens::Category::Delete
    );
    assert_eq!(
        read("shred --random-source=/dev/urandom secret.key"),
        ["/dev/urandom"]
    );
    assert_eq!(
        phrase("shred --remove=unlink secret.key"),
        "overwrite and delete secret.key"
    );
    unknown("shred --remove=bogus secret.key");
    unknown("shred --bogus secret.key");
}
