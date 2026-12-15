//! `tar` without `-f`, or with `-f -`, writes the archive to stdout and reads it from
//! stdin (GNU tar 1.35 `--show-defaults`: `-f-`), never a file named `-`.

use shlens::Target;

fn step(cmd: &str) -> shlens::Step {
    shlens::parse(cmd).steps().remove(0)
}

#[test]
fn packing_to_stdout() {
    for cmd in [
        "tar cz dir",
        "tar czf - dir",
        "tar -c -f- dir",
        "tar --create --file=- dir",
    ] {
        let s = step(cmd);
        assert_eq!(s.phrase, "pack dir to stdout", "{cmd}");
        let op = s.op.unwrap();
        assert_eq!(op.outputs, [Target::Stdout], "{cmd}");
        assert!(shlens::parse(cmd).files().written.is_empty(), "{cmd}");
    }
    assert_eq!(
        step("tar czf - dir | ssh web1 'tar xz'").short,
        "pack to stdout"
    );
    assert_eq!(
        shlens::parse("tar czf - dir > out.tgz").files().written,
        ["out.tgz"]
    );
}

#[test]
fn unpacking_from_stdin() {
    for cmd in ["tar xz", "tar xzf -", "tar -x --file=-"] {
        let s = step(cmd);
        assert_eq!(s.phrase, "unpack stdin", "{cmd}");
        assert_eq!(s.op.unwrap().inputs, [Target::Stdin], "{cmd}");
        assert!(shlens::parse(cmd).files().read.is_empty(), "{cmd}");
    }
    assert_eq!(step("tar tf -").phrase, "list the contents of stdin");
    let piped = shlens::parse("curl -sL x.tgz | tar xzf - -C out").steps();
    assert_eq!(piped[1].phrase, "unpack the input into out");
    // `< file` is the archive.
    let flow = shlens::parse("tar xzf - < a.tgz");
    assert_eq!(flow.steps()[0].phrase, "unpack a.tgz");
    assert_eq!(flow.files().read, ["a.tgz"]);
}
