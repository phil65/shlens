use shlens::Target;

fn paths(command: &str) -> Vec<(usize, String)> {
    shlens::parse_with(command, Some("/repo"))
        .change_targets()
        .into_iter()
        .filter_map(|entry| match entry.target {
            Target::Path { resolved, .. } => Some((entry.step_id, resolved)),
            _ => None,
        })
        .collect()
}

#[test]
fn targets_keep_the_step_that_may_change_each_path() {
    let flow = shlens::parse_with(
        "cd src && sed -i 's/a/b/' a.txt && cat a.txt > out.txt && mv out.txt done.txt",
        Some("/repo"),
    );
    let steps = flow.steps();
    let targets = flow.change_targets();
    let paths: Vec<_> = targets
        .into_iter()
        .filter_map(|entry| match entry.target {
            Target::Path { resolved, .. } => Some((entry.step_id, resolved)),
            _ => None,
        })
        .collect();
    assert_eq!(
        paths,
        [
            (steps[1].id, "/repo/src/a.txt".into()),
            (steps[2].id, "/repo/src/out.txt".into()),
            (steps[3].id, "/repo/src/out.txt".into()),
            (steps[3].id, "/repo/src/done.txt".into()),
        ]
    );
}

#[test]
fn targets_include_redirects_and_deletions_but_not_remote_paths() {
    assert_eq!(
        paths("unknown > report.txt"),
        [(1, "/repo/report.txt".into())]
    );
    assert_eq!(paths("ssh web 'echo x > remote.txt'"), []);
    let targets = shlens::parse_with("rm logs/*.log", Some("/repo")).change_targets();
    assert!(
        targets
            .iter()
            .any(|t| matches!(t.target, Target::Matching(_)))
    );
}

#[test]
fn a_function_definition_is_not_a_change_until_called() {
    assert!(paths("edit() { echo x > out.txt; }").is_empty());
    let flow = shlens::parse_with("edit() { echo x > out.txt; }; edit", Some("/repo"));
    let paths = paths(&flow.source);
    assert_eq!(paths.len(), 1);
    assert_eq!(paths[0].1, "/repo/out.txt");
}
