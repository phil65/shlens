//! Regression tests for naming target daemons, Compose projects, registries,
//! hosts, sockets, roots and target directories (#7, #8).

use shlens::{Category, Files, parse_with};

fn phrase(cmd: &str) -> String {
    let steps = parse_with(cmd, Some("/srv/app")).steps();
    assert_eq!(steps.len(), 1, "expected one step for {cmd:?}");
    steps[0].phrase.clone()
}

fn category(cmd: &str) -> Option<Category> {
    let steps = parse_with(cmd, Some("/srv/app")).steps();
    assert_eq!(steps.len(), 1, "expected one step for {cmd:?}");
    steps[0].op.as_ref().map(|o| o.category)
}

fn files(cmd: &str) -> Files {
    parse_with(cmd, Some("/srv/app")).files()
}

// ------------------------------------------------------------------ #7 docker / podman / compose

#[test]
fn docker_daemon_and_context_are_named() {
    assert_eq!(
        phrase("docker --context prod system prune -af"),
        "delete unused Docker data (stopped containers, unused networks, unused images, build cache) in the context `prod`"
    );
    assert_eq!(
        phrase("docker -H ssh://prod rm -f c"),
        "delete the container `c` (even if running) on ssh://prod"
    );
    assert_eq!(
        phrase("DOCKER_HOST=ssh://prod docker rm -f c"),
        "delete the container `c` (even if running) on ssh://prod"
    );
    assert_eq!(
        phrase("DOCKER_CONTEXT=prod docker ps"),
        "list the running containers in the context `prod`"
    );
    // CLI flag overrides env var.
    assert_eq!(
        phrase("DOCKER_HOST=ssh://old docker --context staging rm -f c"),
        "delete the container `c` (even if running) in the context `staging`"
    );
    assert_eq!(
        phrase("podman --url ssh://prod/run/podman.sock rm -af"),
        "delete all containers (even if running) on ssh://prod/run/podman.sock"
    );
    assert_eq!(
        phrase("podman -c prod rm -f c"),
        "delete the container `c` (even if running) on the connection `prod`"
    );
    assert_eq!(
        phrase("CONTAINER_HOST=ssh://prod podman ps"),
        "list the running containers on ssh://prod"
    );
    assert_eq!(
        phrase("CONTAINER_CONNECTION=prod podman ps"),
        "list the running containers on the connection `prod`"
    );
    // Bind mounts on a remote daemon are still excluded from local files.
    assert!(
        files("docker -H ssh://prod run -v /data:/data alpine ls")
            .read
            .is_empty()
    );
}

#[test]
fn compose_project_directory_and_daemon_are_named() {
    assert_eq!(
        phrase("docker -H ssh://prod compose down -v"),
        "stop the services and delete their containers, networks and volumes on ssh://prod"
    );
    assert_eq!(
        phrase("docker compose -p prod down -v"),
        "stop the services and delete their containers, networks and volumes of the project `prod`"
    );
    assert_eq!(
        phrase("docker compose -p staging down -v"),
        "stop the services and delete their containers, networks and volumes of the project `staging`"
    );
    assert_eq!(
        phrase("COMPOSE_PROJECT_NAME=prod docker compose down -v"),
        "stop the services and delete their containers, networks and volumes of the project `prod`"
    );
    assert_eq!(
        phrase("docker compose --project-directory /srv/other down -v"),
        "stop the services and delete their containers, networks and volumes in /srv/other"
    );
    assert_eq!(
        phrase("docker -H ssh://prod compose -p prod --project-directory /srv/other down -v"),
        "stop the services and delete their containers, networks and volumes of the project `prod` in /srv/other on ssh://prod"
    );
}

// ------------------------------------------------------------------ #8 registries, hosts, sockets, roots

#[test]
fn publish_and_install_registries_are_named() {
    assert_eq!(
        phrase("cargo publish --registry internal"),
        "publish the project to the registry `internal`"
    );
    assert_eq!(
        phrase("cargo publish --index https://r.example --dry-run"),
        "check what publishing the project to the registry `https://r.example` would do"
    );
    assert_eq!(
        phrase("npm publish --registry https://r.example"),
        "publish the package to the registry https://r.example"
    );
    assert_eq!(
        phrase("npm unpublish --registry https://r.example p@1"),
        "unpublish `p@1` in the registry https://r.example"
    );
    assert_eq!(
        phrase("pnpm publish --registry https://r.example"),
        "publish the package to the registry https://r.example"
    );
    assert_eq!(
        phrase("bun publish --registry https://r.example"),
        "publish the package to the registry https://r.example"
    );
    assert_eq!(
        phrase("uv publish --publish-url https://r.example"),
        "publish the package to https://r.example"
    );
    assert_eq!(
        phrase("uv publish --index internal"),
        "publish the package to the index `internal`"
    );
    assert_eq!(
        phrase("uv pip install --index-url https://r.example foo"),
        "install `foo` from https://r.example"
    );
}

#[test]
fn cargo_clean_names_target_dir_and_env() {
    assert_eq!(
        phrase("CARGO_TARGET_DIR=/srv/x cargo clean"),
        "delete the build output in /srv/x"
    );
    assert_eq!(
        files("CARGO_TARGET_DIR=/srv/x cargo clean").deleted,
        ["/srv/x"]
    );
    assert_eq!(
        phrase("cargo clean --target-dir /srv/x"),
        "delete the build output in /srv/x"
    );
    assert_eq!(files("cargo clean --target-dir /srv/x").deleted, ["/srv/x"]);
    assert_eq!(
        category("CARGO_TARGET_DIR=/srv/x cargo clean"),
        Some(Category::Delete)
    );
}

#[test]
fn gh_host_and_api_hostname_are_named() {
    assert_eq!(
        phrase("gh api --hostname ghe.example -X DELETE repos/o/r"),
        "call the GitHub API: DELETE repos/o/r on ghe.example"
    );
    assert_eq!(
        phrase("GH_HOST=ghe.example gh repo delete o/r --yes"),
        "delete the repository o/r on ghe.example"
    );
    assert_eq!(
        phrase("GH_HOST=ghe.example gh auth status"),
        "show the GitHub login status for ghe.example"
    );
    // Do not duplicate the host if it is already part of the target argument.
    assert_eq!(
        phrase("GH_HOST=ghe.example gh repo delete ghe.example/o/r --yes"),
        "delete the repository ghe.example/o/r"
    );
}

#[test]
fn systemctl_root_and_curl_socket_are_named() {
    assert_eq!(
        phrase("systemctl --root=/mnt disable sshd"),
        "disable the service `sshd` in /mnt"
    );
    assert_eq!(
        phrase("curl --unix-socket /var/run/docker.sock -X DELETE http://localhost/containers/c"),
        "send a DELETE request to http://localhost/containers/c through /var/run/docker.sock"
    );
    assert_eq!(
        phrase("curl --connect-to example.com:443:127.0.0.1:8443 https://example.com"),
        "fetch https://example.com (connecting via `example.com:443:127.0.0.1:8443`)"
    );
}

// ------------------------------------------------------------------ review

/// Only a repository or URL that says the host counts, not the same text elsewhere.
#[test]
fn a_gh_host_is_named_whatever_else_the_phrase_says() {
    for (cmd, expected) in [
        (
            "GH_HOST=repo gh repo delete o/r --yes",
            "delete the repository o/r on repo",
        ),
        (
            "GH_HOST=ghe.example gh issue create -t 'ghe.example is down' -b x",
            "create an issue: `ghe.example is down` on ghe.example",
        ),
        (
            "gh api --hostname ghe.example -X DELETE repos/ghe.example/r",
            "call the GitHub API: DELETE repos/ghe.example/r on ghe.example",
        ),
        (
            "GH_HOST=ghe.example gh repo delete ghe.example/o/r --yes",
            "delete the repository ghe.example/o/r",
        ),
        (
            "GH_HOST=ghe.example gh pr merge 1 -R ghe.example/o/r",
            "merge pull request 1 in ghe.example/o/r",
        ),
    ] {
        assert_eq!(phrase(cmd), expected, "{cmd}");
    }
}

#[test]
fn docker_and_podman_read_their_own_variables() {
    assert_eq!(
        phrase("DOCKER_HOST=tcp://a podman ps"),
        "list the running containers"
    );
    assert_eq!(
        phrase("CONTAINER_CONNECTION=c docker ps"),
        "list the running containers"
    );
    assert_eq!(
        phrase("CONTAINER_CONNECTION=c podman ps"),
        "list the running containers on the connection `c`"
    );
    assert_eq!(
        phrase("docker compose -p p --dry-run up"),
        "show what `docker compose up` of the project `p` would do"
    );
}

#[test]
fn cargo_clean_reads_the_build_target_dir_too() {
    let cmd = "CARGO_BUILD_TARGET_DIR=/srv/x cargo clean";
    assert_eq!(phrase(cmd), "delete the build output in /srv/x");
    assert_eq!(files(cmd).deleted, ["/srv/x"]);
    assert_eq!(
        phrase("CARGO_BUILD_TARGET_DIR=b CARGO_TARGET_DIR=a cargo clean"),
        "delete the build output in a"
    );
}
