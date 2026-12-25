//! `docker` and `podman` subcommands and Compose (`docker compose`, `docker-compose`),
//! with the option tables of `docker <command> --help`. The command a container runs
//! (`docker exec C cmd`, `docker run IMAGE cmd`) is quoted, not parsed: its paths are
//! inside the container, not files of this machine. Local files are the build context
//! and Dockerfile, bind mounts, env files, Compose files and the local side of `docker cp`.

use super::system::{help_op, shown, signal, version_op};
use super::{
    Args, Cx, OpExt, Stdin, file_name, list, may_expand_braces, may_split, op, q, shell_changes,
    sub_word,
};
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
            "DOCKER_HOST" | "DOCKER_CONTEXT" | "CONTAINER_HOST" | "CONTAINER_CONNECTION"
        )
    });
    // Each tool reads its own variables only.
    let daemon = if tool == "podman" {
        env_val(cx, "CONTAINER_HOST")
            .map(Daemon::Host)
            .or_else(|| env_val(cx, "CONTAINER_CONNECTION").map(Daemon::Connection))
    } else {
        env_val(cx, "DOCKER_HOST")
            .map(Daemon::Host)
            .or_else(|| env_val(cx, "DOCKER_CONTEXT").map(Daemon::Context))
    };
    let d = D {
        cx,
        tool,
        remote,
        daemon,
        inputs: Vec::new(),
    };
    if cx.name.ends_with("-compose") {
        return compose(d, cx.args);
    }
    docker(d)
}

/// Another daemon the command targets (via CLI flag or environment variable).
enum Daemon {
    Host(String),
    Context(String),
    Connection(String),
}

impl Daemon {
    fn suffix(&self) -> String {
        match self {
            Self::Host(h) => format!(" on {h}"),
            Self::Context(c) => format!(" in the context {}", q(c)),
            Self::Connection(c) => format!(" on the connection {}", q(c)),
        }
    }
}

fn env_val(cx: &Cx, name: &str) -> Option<String> {
    cx.cmd
        .env
        .iter()
        .rev()
        .find(|a| a.name == name)
        .and_then(|a| a.value.as_ref())
        .filter(|w| !w.text.is_empty())
        .map(|w| w.text.clone())
}

/// What every handler needs: the command, the tool, and whether the daemon may be on
/// another machine (bind mounts are then its paths, not ours).
struct D<'a> {
    cx: &'a Cx<'a>,
    tool: &'static str,
    remote: bool,
    daemon: Option<Daemon>,
    /// Files read before the subcommand (Compose's `-f` and `--env-file`).
    inputs: Vec<Target>,
}

impl D<'_> {
    fn daemon_suffix(&self) -> String {
        self.daemon
            .as_ref()
            .map_or_else(String::new, Daemon::suffix)
    }
}

// ------------------------------------------------------------------ option tables

/// The options of one command as its `--help` lists them (Docker 28.5, Compose 2.40,
/// Podman 5.7, plus hidden aliases they accept): each word names one option, its short
/// and long names joined with `|` (`-f|--force`); `=` after it: it takes a value, `?`:
/// an optional one (given with `=` only). An option not in the table leaves the command
/// unknown: whether it takes a value decides which words are the operands.
type Table = &'static str;

/// `-h` is `--help` where the command has no `-h` of its own.
const HELP: Table = "-h|--help";

const DOCKER_GLOBAL: Table = "--config= -c|--context= -D|--debug -H|--host= -l|--log-level= --tls \
    --tlscacert= --tlscert= --tlskey= --tlsverify -v|--version";

/// `podman --help`, without the options that run another program or load one
/// (`--conmon`, `--runtime`, `--runtime-flag`, `--network-cmd-path`, `--hooks-dir`,
/// `--cdi-spec-dir`), load further configuration (`--module`), write the output to a file
/// (`--out`) or read the files of a remote connection (`--identity`, `--tls-*`).
const PODMAN_GLOBAL: Table = "--cgroup-manager= --config= -c|--connection= --events-backend= \
    --imagestore= --log-level= --network-config-dir= -r|--remote --root= --runroot= --ssh= \
    --storage-driver= --storage-opt= --syslog --tmpdir= --transient-store --url= --volumepath= \
    -v|--version";

/// The global options of podman that may also follow the subcommand (and are in
/// [`PODMAN_GLOBAL`]).
const PODMAN_PERSISTENT: Table = "--cgroup-manager= --events-backend= --imagestore= --log-level= \
    --network-config-dir= --root= --runroot= --storage-driver= --storage-opt= --syslog --tmpdir= \
    --transient-store --volumepath=";

/// The options of a docker or podman subcommand (by its canonical name), for the tool that
/// was typed; `None` for a subcommand the tool doesn't have. Left out, so the command stays
/// unknown: docker's `rm --link` (removes a link, not the container); podman's
/// `--latest`, `--cidfile` and `--filter` where they pick the containers to act on (which
/// ones is not known here), `--all` of `port` and `volume inspect`, options that read or
/// write files this handler doesn't name (`--authfile`, `--cert-dir`, `--digestfile`,
/// `--iidfile` of `commit`, signing keys, `--health-log-destination`, build volumes and
/// SBOM outputs), `run --rootfs` (the image is a directory here), `run --replace` and
/// `--rmi` (delete another container or the image), `login --get-login` (logs in to
/// nothing) and `build --hooks-dir`, `--runtime-flag`, `--cw`, `--sbom-scanner-command`.
fn options(tool: &str, sub: &str) -> Option<Table> {
    Some(match (tool, sub) {
        ("docker", "ps") => {
            "-a|--all -f|--filter= --format= -n|--last= -l|--latest --no-trunc -q|--quiet \
            -s|--size"
        }
        ("podman", "ps") => {
            "-a|--all --external -f|--filter= --format= -n|--last= -l|--latest --no-trunc \
            --noheading --ns -p|--pod -q|--quiet -s|--size --sort= --sync -w|--watch="
        }
        ("docker", "images") => {
            "-a|--all --digests -f|--filter= --format= --no-trunc -q|--quiet --tree"
        }
        ("podman", "images") => {
            "-a|--all --digests -f|--filter= --format= --history --no-trunc -n|--noheading \
            -q|--quiet --sort="
        }
        ("docker", "network ls") => "-f|--filter= --format= --no-trunc -q|--quiet",
        ("podman", "network ls") => "-f|--filter= --format= --no-trunc -n|--noheading -q|--quiet",
        ("docker", "volume ls") => "-f|--filter= --format= -q|--quiet",
        ("podman", "volume ls") => "-f|--filter= --format= -n|--noheading -q|--quiet",
        ("docker", "context ls") => "--format= -q|--quiet",
        ("podman", "context ls") => "-f|--format= -q|--quiet",
        ("docker", "buildx ls") => "-D|--debug --format= --no-trunc",
        (_, "top") => "",
        ("docker", "logs") => "--details -f|--follow --since= -n|--tail= -t|--timestamps --until=",
        ("podman", "logs") => {
            "--color -f|--follow -n|--names --since= --tail= -t|--timestamps --until="
        }
        ("docker", "inspect") => "-f|--format= -s|--size --type=",
        ("podman", "inspect") => "-f|--format= -s|--size -t|--type=",
        ("docker", "image inspect") => "-f|--format= --platform=",
        ("podman", "image inspect") => "-f|--format=",
        (_, "container inspect") => "-f|--format= -s|--size",
        ("docker", "network inspect") => "-f|--format= -v|--verbose",
        ("podman", "network inspect") => "-f|--format=",
        (_, "volume inspect") => "-f|--format=",
        ("docker", "context inspect") => "-f|--format=",
        ("podman", "context inspect") => "-f|--format= -q|--quiet",
        ("docker", "stats") => "-a|--all --format= --no-stream --no-trunc",
        ("podman", "stats") => {
            "-a|--all --format= -i|--interval= --no-reset --no-stream --no-trunc"
        }
        (_, "info") => "-f|--format=",
        (_, "system df") => "--format= -v|--verbose",
        ("docker", "buildx du") => "--builder= -D|--debug --filter= --format= --verbose",
        ("docker", "events") => "-f|--filter= --format= --since= --until=",
        ("podman", "events") => "-f|--filter= --format= --no-trunc --since= --stream --until=",
        (_, "port") => "",
        ("docker", "diff") => "",
        ("podman", "diff") => "--format=",
        ("docker", "history") => "--format= -H|--human --no-trunc --platform= -q|--quiet",
        ("podman", "history") => "--format= -H|--human --no-trunc -q|--quiet",
        (_, "version") => "-f|--format=",
        ("docker", "buildx version") => "-D|--debug",
        ("podman", "buildx version") => "",
        ("docker", "context show") => "",
        (_, "context use") => "",
        ("docker", "start") => "-a|--attach --detach-keys= -i|--interactive",
        ("podman", "start") => "--all -a|--attach --detach-keys= -i|--interactive --sig-proxy",
        ("docker", "stop") => "-s|--signal= -t|--timeout=",
        ("podman", "stop") => "-a|--all -i|--ignore -t|--time=",
        ("docker", "restart") => "-s|--signal= -t|--timeout=",
        ("podman", "restart") => "-a|--all --running -t|--time=",
        ("docker", "pause") => "",
        ("podman", "pause") => "-a|--all",
        ("docker", "unpause") => "",
        ("podman", "unpause") => "-a|--all",
        ("docker", "kill") => "-s|--signal=",
        ("podman", "kill") => "-a|--all -s|--signal=",
        ("docker", "wait") => "",
        ("podman", "wait") => "--condition= --exit-first-match --ignore -i|--interval=",
        (_, "attach") => "--detach-keys= --no-stdin --sig-proxy",
        (_, "rename") => "",
        ("docker", "commit") => "-a|--author= -c|--change= -m|--message= -p|--pause",
        ("podman", "commit") => {
            "-a|--author= -c|--change= -f|--format= --include-volumes -m|--message= -p|--pause \
            -q|--quiet -s|--squash"
        }
        (_, "tag") => "",
        ("docker", "login") => "-p|--password= --password-stdin -u|--username=",
        ("podman", "login") => {
            "-p|--password= --password-stdin --secret= --tls-verify -u|--username= -v|--verbose"
        }
        ("docker", "logout") => "",
        ("podman", "logout") => "-a|--all",
        ("docker", "network create") => {
            "--attachable --aux-address= --config-from= --config-only -d|--driver= --gateway= \
            --ingress --internal --ip-range= --ipam-driver= --ipam-opt= --ipv4 --ipv6 --label= \
            -o|--opt= --scope= --subnet="
        }
        ("podman", "network create") => {
            "--disable-dns --dns= -d|--driver= --gateway= --ignore --interface-name= --internal \
            --ip-range= --ipam-driver= --ipv6 --label= -o|--opt= --route= --subnet="
        }
        ("docker", "volume create") => "-d|--driver= --label= -o|--opt=",
        ("podman", "volume create") => "-d|--driver= --gid= --ignore -l|--label= -o|--opt= --uid=",
        ("docker", "network connect") => {
            "--alias= --driver-opt= --gw-priority= --ip= --ip6= --link= --link-local-ip="
        }
        ("podman", "network connect") => "--alias= --ip= --ip6= --mac-address=",
        (_, "network disconnect") => "-f|--force",
        ("docker", "rm") => "-f|--force -v|--volumes",
        ("podman", "rm") => "-a|--all --depend -f|--force -i|--ignore -t|--time= -v|--volumes",
        ("docker", "rmi") => "-f|--force --no-prune --platform=",
        ("podman", "rmi") => "-a|--all -f|--force -i|--ignore --no-prune",
        ("docker", "network rm") => "-f|--force",
        ("podman", "network rm") => "-f|--force -t|--time=",
        ("docker", "volume rm") => "-f|--force",
        ("podman", "volume rm") => "-a|--all -f|--force -t|--time=",
        ("docker", "system prune") => "-a|--all --filter= -f|--force --volumes",
        ("podman", "system prune") => "-a|--all --build --external --filter= -f|--force --volumes",
        ("docker", "image prune") => "-a|--all --filter= -f|--force",
        ("podman", "image prune") => "-a|--all --build-cache --external --filter= -f|--force",
        (_, "container prune") => "--filter= -f|--force",
        (_, "network prune") => "--filter= -f|--force",
        ("docker", "volume prune") => "-a|--all --filter= -f|--force",
        ("podman", "volume prune") => "--filter= -f|--force",
        ("docker", "builder prune") => {
            "-a|--all --builder= -D|--debug --filter= -f|--force --max-used-space= \
            --min-free-space= --reserved-space= --verbose"
        }
        ("docker", "pull") => "-a|--all-tags --disable-content-trust --platform= -q|--quiet",
        ("podman", "pull") => {
            "-a|--all-tags --arch= --creds= --disable-content-trust --os= --platform= --policy= \
            -q|--quiet --retry= --retry-delay= --tls-verify --variant="
        }
        ("docker", "push") => "-a|--all-tags --disable-content-trust --platform= -q|--quiet",
        ("podman", "push") => {
            "--compress --compression-format= --compression-level= --creds= \
            --disable-content-trust --encrypt-layer= --force-compression -f|--format= -q|--quiet \
            --remove-signatures --retry= --retry-delay= --sign-by= --sign-by-sq-fingerprint= \
            --tls-verify"
        }
        ("docker", "manifest inspect") => "--insecure -v|--verbose",
        ("podman", "manifest inspect") => "--tls-verify",
        ("docker", "imagetools inspect") => "--builder= -D|--debug --format= --raw",
        ("docker", "search") => "-f|--filter= --format= --limit= --no-trunc",
        ("podman", "search") => {
            "--compatible --creds= -f|--filter= --format= --limit= --list-tags --no-trunc \
            --tls-verify"
        }
        ("docker", "save") => "-o|--output= --platform=",
        ("podman", "save") => {
            "--compress --format= -m|--multi-image-archive -o|--output= -q|--quiet --uncompressed"
        }
        ("docker", "load") => "-i|--input= --platform= -q|--quiet",
        ("podman", "load") => "-i|--input= -q|--quiet",
        (_, "export") => "-o|--output=",
        ("docker", "run") => {
            "--add-host= --annotation= -a|--attach= --blkio-weight= --blkio-weight-device= \
            --cap-add= --cap-drop= --cgroup-parent= --cgroupns= --cidfile= --cpu-period= \
            --cpu-quota= --cpu-rt-period= --cpu-rt-runtime= -c|--cpu-shares= --cpus= \
            --cpuset-cpus= --cpuset-mems= -d|--detach --detach-keys= --device= \
            --device-cgroup-rule= --device-read-bps= --device-read-iops= --device-write-bps= \
            --device-write-iops= --disable-content-trust --dns= --dns-option= --dns-search= \
            --domainname= --entrypoint= -e|--env= --env-file= --expose= --gpus= --group-add= \
            --health-cmd= --health-interval= --health-retries= --health-start-interval= \
            --health-start-period= --health-timeout= -h|--hostname= --init -i|--interactive \
            --ip= --ip6= --ipc= --isolation= --kernel-memory= -l|--label= --label-file= --link= \
            --link-local-ip= --log-driver= --log-opt= --mac-address= -m|--memory= \
            --memory-reservation= --memory-swap= --memory-swappiness= --mount= --name= \
            --network= --network-alias= --no-healthcheck --oom-kill-disable --oom-score-adj= \
            --pid= --pids-limit= --platform= --privileged -p|--publish= -P|--publish-all --pull= \
            -q|--quiet --read-only --restart= --rm --runtime= --security-opt= --shm-size= \
            --sig-proxy --stop-signal= --stop-timeout= --storage-opt= --sysctl= --tmpfs= \
            -t|--tty --ulimit= --use-api-socket -u|--user= --userns= --uts= -v|--volume= \
            --volume-driver= --volumes-from= -w|--workdir= --net= --net-alias= --dns-opt= \
            --cpu-count= --cpu-percent= --io-maxbandwidth= --io-maxiops="
        }
        ("podman", "run") => {
            "--add-host= --annotation= --arch= -a|--attach= --authfile= --blkio-weight= \
            --blkio-weight-device= --cap-add= --cap-drop= --cert-dir= --cgroup-conf= \
            --cgroup-parent= --cgroupns= --cgroups= --chrootdirs= --cidfile= --conmon-pidfile= \
            --cpu-period= --cpu-quota= --cpu-rt-period= --cpu-rt-runtime= -c|--cpu-shares= \
            --cpus= --cpuset-cpus= --cpuset-mems= --creds= --decryption-key= -d|--detach \
            --detach-keys= --device= --device-cgroup-rule= --device-read-bps= \
            --device-read-iops= --device-write-bps= --device-write-iops= --disable-content-trust \
            --dns= --dns-option= --dns-search= --entrypoint= -e|--env= --env-file= --env-host \
            --env-merge= --expose= --gidmap= --gpus= --group-add= --group-entry= --health-cmd= \
            --health-interval= --health-max-log-count= --health-max-log-size= \
            --health-on-failure= --health-retries= --health-start-period= --health-startup-cmd= \
            --health-startup-interval= --health-startup-retries= --health-startup-success= \
            --health-startup-timeout= --health-timeout= -h|--hostname= --hosts-file= --hostuser= \
            --http-proxy --image-volume= --init --init-path= -i|--interactive --ip= --ip6= \
            --ipc= -l|--label= --label-file= --log-driver= --log-opt= --mac-address= \
            -m|--memory= --memory-reservation= --memory-swap= --memory-swappiness= --mount= \
            --name= --network= --network-alias= --no-healthcheck --no-hostname --no-hosts \
            --oom-kill-disable --oom-score-adj= --os= --passwd --passwd-entry= --personality= \
            --pid= --pidfile= --pids-limit= --platform= --pod= --pod-id-file= --preserve-fd= \
            --preserve-fds= --privileged -p|--publish= -P|--publish-all --pull= -q|--quiet \
            --rdt-class= --read-only --read-only-tmpfs --requires= --restart= --retry= \
            --retry-delay= --rm --sdnotify= --seccomp-policy= --secret= --security-opt= \
            --shm-size= --shm-size-systemd= --sig-proxy --stop-signal= --stop-timeout= \
            --subgidname= --subuidname= --sysctl= --systemd= --timeout= --tls-verify --tmpfs= \
            -t|--tty --tz= --uidmap= --ulimit= --umask= --unsetenv= --unsetenv-all -u|--user= \
            --userns= --uts= --variant= -v|--volume= --volumes-from= -w|--workdir= --net= \
            --dns-opt= --kernel-memory="
        }
        ("docker", "create") => {
            "--add-host= --annotation= -a|--attach= --blkio-weight= --blkio-weight-device= \
            --cap-add= --cap-drop= --cgroup-parent= --cgroupns= --cidfile= --cpu-period= \
            --cpu-quota= --cpu-rt-period= --cpu-rt-runtime= -c|--cpu-shares= --cpus= \
            --cpuset-cpus= --cpuset-mems= --device= --device-cgroup-rule= --device-read-bps= \
            --device-read-iops= --device-write-bps= --device-write-iops= --disable-content-trust \
            --dns= --dns-option= --dns-search= --domainname= --entrypoint= -e|--env= --env-file= \
            --expose= --gpus= --group-add= --health-cmd= --health-interval= --health-retries= \
            --health-start-interval= --health-start-period= --health-timeout= -h|--hostname= \
            --init -i|--interactive --ip= --ip6= --ipc= --isolation= --kernel-memory= \
            -l|--label= --label-file= --link= --link-local-ip= --log-driver= --log-opt= \
            --mac-address= -m|--memory= --memory-reservation= --memory-swap= \
            --memory-swappiness= --mount= --name= --network= --network-alias= --no-healthcheck \
            --oom-kill-disable --oom-score-adj= --pid= --pids-limit= --platform= --privileged \
            -p|--publish= -P|--publish-all --pull= -q|--quiet --read-only --restart= --rm \
            --runtime= --security-opt= --shm-size= --stop-signal= --stop-timeout= --storage-opt= \
            --sysctl= --tmpfs= -t|--tty --ulimit= --use-api-socket -u|--user= --userns= --uts= \
            -v|--volume= --volume-driver= --volumes-from= -w|--workdir= --net= --net-alias= \
            --dns-opt= --cpu-count= --cpu-percent= --io-maxbandwidth= --io-maxiops="
        }
        ("podman", "create") => {
            "--add-host= --annotation= --arch= -a|--attach= --authfile= --blkio-weight= \
            --blkio-weight-device= --cap-add= --cap-drop= --cert-dir= --cgroup-conf= \
            --cgroup-parent= --cgroupns= --cgroups= --chrootdirs= --cidfile= --conmon-pidfile= \
            --cpu-period= --cpu-quota= --cpu-rt-period= --cpu-rt-runtime= -c|--cpu-shares= \
            --cpus= --cpuset-cpus= --cpuset-mems= --creds= --decryption-key= --device= \
            --device-cgroup-rule= --device-read-bps= --device-read-iops= --device-write-bps= \
            --device-write-iops= --disable-content-trust --dns= --dns-option= --dns-search= \
            --entrypoint= -e|--env= --env-file= --env-host --env-merge= --expose= --gidmap= \
            --gpus= --group-add= --group-entry= --health-cmd= --health-interval= \
            --health-max-log-count= --health-max-log-size= --health-on-failure= \
            --health-retries= --health-start-period= --health-startup-cmd= \
            --health-startup-interval= --health-startup-retries= --health-startup-success= \
            --health-startup-timeout= --health-timeout= -h|--hostname= --hosts-file= --hostuser= \
            --http-proxy --image-volume= --init --init-ctr= --init-path= -i|--interactive --ip= \
            --ip6= --ipc= -l|--label= --label-file= --log-driver= --log-opt= --mac-address= \
            -m|--memory= --memory-reservation= --memory-swap= --memory-swappiness= --mount= \
            --name= --network= --network-alias= --no-healthcheck --no-hostname --no-hosts \
            --oom-kill-disable --oom-score-adj= --os= --passwd-entry= --personality= --pid= \
            --pidfile= --pids-limit= --platform= --pod= --pod-id-file= --privileged \
            -p|--publish= -P|--publish-all --pull= -q|--quiet --rdt-class= --read-only \
            --read-only-tmpfs --requires= --restart= --retry= --retry-delay= --rm --sdnotify= \
            --seccomp-policy= --secret= --security-opt= --shm-size= --shm-size-systemd= \
            --stop-signal= --stop-timeout= --subgidname= --subuidname= --sysctl= --systemd= \
            --timeout= --tls-verify --tmpfs= -t|--tty --tz= --uidmap= --ulimit= --umask= \
            --unsetenv= --unsetenv-all -u|--user= --userns= --uts= --variant= -v|--volume= \
            --volumes-from= -w|--workdir= --net= --dns-opt= --kernel-memory="
        }
        ("docker", "exec") => {
            "-d|--detach --detach-keys= -e|--env= --env-file= -i|--interactive --privileged \
            -t|--tty -u|--user= -w|--workdir="
        }
        ("podman", "exec") => {
            "-d|--detach --detach-keys= -e|--env= --env-file= -i|--interactive --preserve-fd= \
            --preserve-fds= --privileged -t|--tty -u|--user= -w|--workdir="
        }
        ("docker", "build") => {
            "--add-host= --allow= --annotation= --attest= --build-arg= --build-context= \
            --builder= --cache-from= --cache-to= --call= --cgroup-parent= --check -D|--debug \
            -f|--file= --iidfile= --label= --load --metadata-file= --network= --no-cache \
            --no-cache-filter= -o|--output= --platform= --progress= --provenance= --pull --push \
            -q|--quiet --sbom= --secret= --shm-size= --ssh= -t|--tag= --target= --ulimit="
        }
        ("podman", "build") => {
            "--add-host= --all-platforms --annotation= --arch= --authfile= --build-arg= \
            --build-arg-file= --build-context= --cache-from= --cache-to= --cache-ttl= --cap-add= \
            --cap-drop= --cert-dir= --cgroup-parent= --cgroupns= --compat-volumes --compress \
            --cpp-flag= --cpu-period= --cpu-quota= -c|--cpu-shares= --cpuset-cpus= \
            --cpuset-mems= --created-annotation --creds= --decryption-key= --device= \
            -D|--disable-compression --disable-content-trust --dns= --dns-option= --dns-search= \
            --env= -f|--file= --force-rm --format= --from= --group-add= --http-proxy \
            --identity-label --ignorefile= --iidfile= --inherit-annotations --inherit-labels \
            --ipc= --isolation= --jobs= --label= --layer-label= --layers --logfile= --logsplit \
            --manifest= -m|--memory= --memory-swap= --network= --no-cache --no-hostname \
            --no-hosts --omit-history --os= --os-feature= --os-version= -o|--output= --pid= \
            --platform= --pull? -q|--quiet --retry= --retry-delay= --rewrite-timestamp --rm \
            --secret= --security-opt= --shm-size= --sign-by= --skip-unused-stages \
            --source-date-epoch= --squash --squash-all --ssh= --stdin -t|--tag= --target= \
            --timestamp= --tls-verify --ulimit= --unsetannotation= --unsetenv= --unsetlabel= \
            --userns= --userns-gid-map= --userns-gid-map-group= --userns-uid-map= \
            --userns-uid-map-user= --uts= --variant="
        }
        ("docker", "legacy build") => {
            "--add-host= --build-arg= --cache-from= --cgroup-parent= --compress --cpu-period= \
            --cpu-quota= -c|--cpu-shares= --cpuset-cpus= --cpuset-mems= --disable-content-trust \
            -f|--file= --force-rm --iidfile= --isolation= --label= -m|--memory= --memory-swap= \
            --network= --no-cache --platform= --pull -q|--quiet --rm --security-opt= --shm-size= \
            -t|--tag= --target= --ulimit="
        }
        ("docker", "cp") => "-a|--archive -L|--follow-link -q|--quiet",
        ("podman", "cp") => "-a|--archive --overwrite",
        _ => return None,
    })
}

/// The options of a Compose subcommand (`docker compose <sub> --help`, and the hidden
/// ones Compose still accepts).
fn compose_options(sub: &str) -> Option<Table> {
    Some(match sub {
        "up" => {
            "--abort-on-container-exit --abort-on-container-failure --always-recreate-deps \
            --attach= --attach-dependencies --build -d|--detach --dry-run --exit-code-from= \
            --force-recreate --menu --no-attach= --no-build --no-color --no-deps --no-log-prefix \
            --no-recreate --no-start --pull= --quiet-build --quiet-pull --remove-orphans \
            -V|--renew-anon-volumes --scale= -t|--timeout= --timestamps --wait --wait-timeout= \
            -w|--watch -y|--yes"
        }
        "down" => "--dry-run --remove-orphans --rmi= -t|--timeout= -v|--volumes",
        "ps" => {
            "-a|--all --dry-run --filter= --format= --no-trunc --orphans -q|--quiet --services \
            --status="
        }
        "logs" => {
            "--dry-run -f|--follow --index= --no-color --no-log-prefix --since= -n|--tail= \
            -t|--timestamps --until="
        }
        "build" => {
            "--build-arg= --builder= --check --dry-run -m|--memory= --no-cache --print \
            --provenance= --pull --push -q|--quiet --sbom= --ssh= --with-dependencies --compress \
            --force-rm --no-rm --parallel --progress="
        }
        "exec" => {
            "-d|--detach --dry-run -e|--env= --index= -T|--no-TTY|--no-tty --privileged \
            -u|--user= -w|--workdir= -i|--interactive -t|--tty"
        }
        "run" => {
            "--build --cap-add= --cap-drop= -d|--detach --dry-run --entrypoint= -e|--env= \
            --env-from-file= -i|--interactive -l|--label= --name= -T|--no-TTY --no-deps \
            -p|--publish= --pull= -q|--quiet --quiet-build --quiet-pull --remove-orphans --rm \
            -P|--service-ports --use-aliases -u|--user= -v|--volume= -w|--workdir= -t|--tty"
        }
        "restart" => "--dry-run --no-deps -t|--timeout=",
        "pull" => {
            "--dry-run --ignore-buildable --ignore-pull-failures --include-deps --policy= \
            -q|--quiet --parallel --no-parallel"
        }
        "push" => "--dry-run --ignore-push-failures --include-deps -q|--quiet",
        "start" => "--dry-run",
        "stop" => "--dry-run -t|--timeout=",
        "rm" => "--dry-run -f|--force -s|--stop -v|--volumes -a|--all",
        "config" => {
            "--dry-run --environment --format= --hash= --images --lock-image-digests --models \
            --networks --no-consistency --no-env-resolution --no-interpolate --no-normalize \
            --no-path-resolution -o|--output= --profiles -q|--quiet --resolve-image-digests \
            --services --variables --volumes"
        }
        "ls" => "-a|--all --dry-run --filter= --format= -q|--quiet",
        "images" => "--dry-run --format= -q|--quiet",
        "top" => "--dry-run",
        "kill" => "--dry-run --remove-orphans -s|--signal=",
        "create" => {
            "--build --dry-run --force-recreate --no-build --no-recreate --pull= --quiet-pull \
            --remove-orphans --scale= -y|--yes"
        }
        "cp" => "--all -a|--archive --dry-run -L|--follow-link --index=",
        "version" => "--dry-run -f|--format= --short",
        "pause" => "--dry-run",
        "unpause" => "--dry-run",
        "port" => "--dry-run --index= --protocol=",
        "events" => "--dry-run --json --since= --until=",
        _ => return None,
    })
}

/// `docker compose --help` and its hidden options.
const COMPOSE_GLOBAL: Table = "--all-resources --ansi= --compatibility --dry-run --env-file= \
    -f|--file= --parallel= --profile= --progress= --project-directory= -p|--project-name= \
    -v|--version --no-ansi --verbose --workdir=";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Kind {
    Switch,
    Value,
    /// A value only when attached with `=`.
    Optional,
}

/// An option in the tables: its canonical name (the long one) and kind.
fn lookup(tables: &[Table], name: &str) -> Option<(&'static str, Kind)> {
    tables
        .iter()
        .flat_map(|t| t.split_ascii_whitespace())
        .find_map(|entry| {
            let (names, kind) = if let Some(n) = entry.strip_suffix('=') {
                (n, Kind::Value)
            } else if let Some(n) = entry.strip_suffix('?') {
                (n, Kind::Optional)
            } else {
                (entry, Kind::Switch)
            };
            let canonical = names.rsplit('|').next().unwrap_or(names);
            names
                .split('|')
                .any(|n| n == name)
                .then_some((canonical, kind))
        })
}

/// A boolean as Go's `strconv.ParseBool` reads it.
fn parse_bool(s: &str) -> Option<bool> {
    match s {
        "1" | "t" | "T" | "TRUE" | "true" | "True" => Some(true),
        "0" | "f" | "F" | "FALSE" | "false" | "False" => Some(false),
        _ => None,
    }
}

/// The flag a switch given as false (`--force=false`) leaves: `--force=false`, so that a
/// switch on by default can be asked for being off.
fn off(name: &str) -> String {
    format!("{name}=false")
}

/// `--force=true` / `--force=false`: the last one given counts.
fn set_switch(flags: &mut Vec<(String, Option<Word>)>, name: &str, value: &str) -> Option<()> {
    let on = parse_bool(value)?;
    let negated = off(name);
    flags.retain(|(f, _)| f != name && *f != negated);
    flags.push((if on { name.to_string() } else { negated }, None));
    Some(())
}

/// A switch given without a value: on, also after an earlier `--name=false`.
fn set_on(flags: &mut Vec<(String, Option<Word>)>, name: &str) {
    let negated = off(name);
    flags.retain(|(f, _)| *f != negated);
    flags.push((name.to_string(), None));
}

/// Reads options as docker, podman and Compose do (Go's pflag): `-abc` clusters,
/// `-n5` / `-n=5` / `-n 5`, `--name=v` / `--name v`, `--force=false`, `--`. Every option
/// must be in `tables`; flags are stored by their canonical (long) name. `interspersed`:
/// options may follow operands; otherwise the first operand ends them and is returned with
/// everything after it (`run IMAGE CMD…`, `exec CONTAINER CMD…`). `None` for an unknown
/// option, a missing value or a switch whose value is no boolean.
fn pflag<'a>(
    words: &'a [Word],
    tables: &[Table],
    interspersed: bool,
) -> Option<(Args<'a>, &'a [Word])> {
    let mut flags: Vec<(String, Option<Word>)> = Vec::new();
    let mut operands: Vec<&'a Word> = Vec::new();
    let mut i = 0;
    while let Some(w) = words.get(i) {
        let t = w.text.as_str();
        if t == "--" {
            let rest = words.get(i + 1..).unwrap_or_default();
            if interspersed {
                operands.extend(rest);
                break;
            }
            return Some((Args { flags, operands }, rest));
        }
        if t == "-" || !t.starts_with('-') {
            if !interspersed {
                // A variable or expansion here may supply options (e.g. `docker run $OPTS
                // alpine cmd`), not the image / container / subcommand.
                if may_split(w) || (w.dynamic && t.starts_with(['$', '`'])) {
                    return None;
                }
                return Some((Args { flags, operands }, &words[i..]));
            }
            operands.push(w);
            i += 1;
            continue;
        }
        i += 1;
        if let Some(long) = t.strip_prefix("--") {
            let (name, value) = match long.split_once('=') {
                Some((n, v)) => (n, Some(v)),
                None => (long, None),
            };
            if shell_changes(w, name) {
                return None;
            }
            let (canonical, kind) = lookup(tables, &format!("--{name}"))?;
            match (kind, value) {
                (Kind::Switch, Some(v)) => set_switch(&mut flags, canonical, v)?,
                (Kind::Switch | Kind::Optional, None) => set_on(&mut flags, canonical),
                (_, Some(v)) => {
                    if may_expand_braces(w) {
                        return None;
                    }
                    flags.push((canonical.into(), Some(sub_word(w, v))));
                }
                (Kind::Value, None) => {
                    let v = words.get(i)?;
                    if may_split(v) {
                        return None;
                    }
                    flags.push((canonical.into(), Some(v.clone())));
                    i += 1;
                }
            }
            continue;
        }
        let cluster = &t[1..];
        for (pos, c) in cluster.char_indices() {
            if shell_changes(w, &c.to_string()) {
                return None;
            }
            let (canonical, kind) = lookup(tables, &format!("-{c}"))?;
            let rest = &cluster[pos + c.len_utf8()..];
            // `-f=v`: the value after `=` (not with nothing after it).
            let attached = rest.strip_prefix('=').filter(|v| !v.is_empty());
            match (kind, attached) {
                (Kind::Switch, Some(v)) => {
                    set_switch(&mut flags, canonical, v)?;
                    break;
                }
                (Kind::Switch | Kind::Optional, None) => set_on(&mut flags, canonical),
                (_, Some(v)) => {
                    if may_expand_braces(w) {
                        return None;
                    }
                    flags.push((canonical.into(), Some(sub_word(w, v))));
                    break;
                }
                (Kind::Value, None) => {
                    let value = if rest.is_empty() {
                        i += 1;
                        let v = words.get(i - 1)?;
                        if may_split(v) {
                            return None;
                        }
                        v.clone()
                    } else {
                        if may_expand_braces(w) {
                            return None;
                        }
                        sub_word(w, rest)
                    };
                    flags.push((canonical.into(), Some(value)));
                    break;
                }
            }
        }
    }
    Some((Args { flags, operands }, &[]))
}

/// `docker container ls` → `ps`, `docker image rm` → `rmi`: the canonical subcommand and
/// the words it consumed. podman's `builder prune` and `buildx prune` are its
/// `image prune`.
fn resolve(tool: &str, words: &[Word]) -> Option<(&'static str, usize)> {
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
        ("builder" | "buildx", Some("prune")) if tool == "podman" => two("image prune"),
        ("builder" | "buildx", Some("prune")) => two("builder prune"),
        ("buildx", Some("version")) => two("buildx version"),
        ("buildx", Some("ls")) => two("buildx ls"),
        ("buildx", Some("du")) => two("buildx du"),
        ("manifest", Some("inspect")) => two("manifest inspect"),
        ("buildx", Some("imagetools")) if words.get(2).is_some_and(|w| w.text == "inspect") => {
            Some(("imagetools inspect", 3))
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
        braces: false,
        quoted: w.quoted,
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
    let podman = d.tool == "podman";
    let global = if podman { PODMAN_GLOBAL } else { DOCKER_GLOBAL };
    let (g, rest) = pflag(cx.args, &[global, HELP], false)?;
    if g.has(&["--help"]) {
        return Some(help_op(d.tool));
    }
    if rest.is_empty() {
        return g.has(&["--version"]).then(|| version_op(d.tool));
    }
    if let Some(h) = g.value(&["--host", "--url"]) {
        d.daemon = Some(Daemon::Host(h.text.clone()));
    } else if let Some(c) = g.value(&["--context"]) {
        d.daemon = Some(Daemon::Context(c.text.clone()));
    } else if let Some(c) = g.value(&["--connection"]) {
        d.daemon = Some(Daemon::Connection(c.text.clone()));
    }
    d.remote |= g.has(&["--host", "--context", "--remote", "--url", "--connection"]);
    if rest[0].text == "compose" {
        return compose(d, &rest[1..]);
    }
    let (sub, used) = resolve(d.tool, rest)?;
    let args = &rest[used..];
    let typed: Vec<&str> = std::iter::once(d.tool)
        .chain(rest[..used].iter().map(|w| w.text.as_str()))
        .collect();
    let typed = typed.join(" ");
    let table = match sub {
        "build" if !podman && legacy_builder(cx)? => options(d.tool, "legacy build")?,
        _ => options(d.tool, sub)?,
    };
    let tables: &[Table] = if podman {
        &[table, PODMAN_PERSISTENT, HELP]
    } else {
        &[table, HELP]
    };
    // run/create/exec: options end at the image or container (the rest is the command's);
    // so do those of top (the rest are options of ps).
    let interspersed = !matches!(sub, "run" | "create" | "exec" | "top");
    let (mut a, after) = pflag(args, tables, interspersed)?;
    if a.has(&["--help"]) {
        return Some(help_op(&typed));
    }
    let short = format!("{} {sub}", d.tool);
    let mut o = match sub {
        "run" | "create" => run(&d, sub, &a, after, &short),
        "exec" => exec(&d, &a, after, &short, "the container"),
        "build" => build(&d, &a, &short),
        "cp" => cp(&d, &a, "the container", &short),
        _ => {
            a.operands.extend(after.first());
            simple(&d, sub, &a, &short)
        }
    }?;
    o.phrase.push_str(&d.daemon_suffix());
    Some(o)
}

/// `DOCKER_BUILDKIT=0 docker build`: the legacy builder, with options of its own. `None`
/// when the value is only known at runtime, or no boolean.
fn legacy_builder(cx: &Cx) -> Option<bool> {
    let Some(a) = cx
        .cmd
        .env
        .iter()
        .rev()
        .find(|a| a.name == "DOCKER_BUILDKIT")
    else {
        return Some(false);
    };
    match &a.value {
        Some(v) if !v.dynamic => parse_bool(&v.text).map(|on| !on),
        Some(_) => None,
        None => Some(false),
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
    let podman = d.tool == "podman";
    // podman's `--all` of the commands that change containers: every container.
    let all = podman
        && matches!(
            sub,
            "start" | "stop" | "restart" | "pause" | "unpause" | "kill" | "rm"
        )
        && a.has(&["--all"]);
    let containers = || {
        if all {
            "all containers".to_string()
        } else {
            named("container", ops)
        }
    };
    // "it" / "them": the operands, or all of them.
    let them = || if ops.len() == 1 && !all { "it" } else { "them" };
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
        // podman's diff takes a container or an image.
        "diff" if ops.len() == 1 && podman => {
            read(format!("show the changed files of {}", first()?))
        }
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
        "start" | "stop" | "restart" | "pause" | "unpause" if !ops.is_empty() || all => {
            other(format!("{sub} {}", containers()))
        }
        "kill" if !ops.is_empty() || all => {
            let verb = signal_verb(a);
            other(format!("{verb} {}", containers()))
        }
        "wait" if !ops.is_empty() => {
            let state = a.values(&["--condition"]);
            if state.is_empty() {
                other(format!("wait for {} to stop", containers()))
            } else {
                let states = list(state.iter().map(|w| q(&w.text)).collect());
                other(format!("wait for {} to be {states}", containers()))
            }
        }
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
        "logout" if a.has(&["--all"]) => other("log out of all registries".into()),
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
        "rm" if !ops.is_empty() || all => {
            let mut phrase = format!("delete {}", containers());
            if a.has(&["--depend"]) {
                phrase.push_str(&format!(" and the containers that depend on {}", them()));
            }
            if a.has(&["-v", "--volumes"]) {
                let its = if them() == "it" { "its" } else { "their" };
                phrase.push_str(&format!(" and {its} anonymous volumes"));
            }
            if a.has(&["-f", "--force"]) {
                phrase.push_str(" (even if running)");
            }
            delete(phrase)
        }
        // podman's `-f` of rmi, volume rm and network rm deletes the containers that use
        // them first (docker's untags, or ignores missing ones).
        "rmi" | "volume rm" | "network rm"
            if !ops.is_empty() || (podman && sub != "network rm" && a.has(&["--all"])) =>
        {
            let every = podman && a.has(&["--all"]);
            let mut phrase = match sub {
                "rmi" if every => "delete all images".to_string(),
                "rmi" => format!("delete {}", named("image", ops)),
                _ if every => format!("delete all {brand} volumes"),
                _ => {
                    let noun = sub.split(' ').next().unwrap_or(sub);
                    format!("delete {}", named(&format!("{brand} {noun}"), ops))
                }
            };
            if podman && a.has(&["--force"]) {
                let them = if ops.len() == 1 && !every {
                    "it"
                } else {
                    "them"
                };
                phrase.push_str(&format!(" and the containers that use {them}"));
            }
            delete(phrase)
        }
        // `--external` cleans up what storage holds without Podman knowing it, instead of
        // the unused data (it can't be combined with `--all` and `--filter`).
        "system prune" if podman && a.has(&["--external"]) => {
            if a.has(&["--volumes", "--build"]) {
                return None;
            }
            delete("delete the leftovers of containers and layers Podman no longer knows".into())
        }
        "system prune" if podman => {
            let mut what = vec![
                "stopped containers",
                "unused pods",
                "unused networks",
                if a.has(&["--all"]) {
                    "unused images"
                } else {
                    "dangling images"
                },
            ];
            if a.has(&["--build"]) {
                what.push("build containers");
            }
            if a.has(&["--volumes"]) {
                what.push("unused volumes");
            }
            delete(format!("delete unused Podman data ({})", what.join(", ")))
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
        "image prune" => {
            let mut phrase = if a.has(&["-a", "--all"]) {
                "delete all unused images".to_string()
            } else {
                "delete the dangling images".to_string()
            };
            // podman's.
            if a.has(&["--external"]) {
                phrase.push_str(" (also those used by external containers)");
            }
            if a.has(&["--build-cache"]) {
                phrase.push_str(" and the persistent build cache");
            }
            delete(phrase)
        }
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
        "manifest inspect" | "imagetools inspect" if ops.len() == 1 => Some(shown(
            Category::Fetch,
            format!(
                "show the manifest of {} from its registry",
                named("image", ops)
            ),
            short,
        )),
        "search" if ops.len() == 1 => {
            // podman searches the registries it is configured with.
            let place = if podman {
                "the image registries"
            } else {
                "Docker Hub"
            };
            Some(shown(
                Category::Fetch,
                format!("search {place} for {}", first()?),
                short,
            ))
        }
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

/// The files of this machine the options `names` name: podman's `--hosts-file` has the
/// keywords `none` and `image`, its `--decryption-key` is `KEY[:PASSPHRASE]`.
fn local_files(a: &Args, names: &[&str]) -> Vec<Word> {
    a.flags
        .iter()
        .filter(|(f, _)| names.contains(&f.as_str()))
        .filter_map(|(f, v)| {
            let v = v.as_ref()?;
            match f.as_str() {
                "--hosts-file" if matches!(v.text.as_str(), "" | "none" | "image") => None,
                "--decryption-key" => {
                    let key = v.text.split(':').next().unwrap_or("");
                    (!key.is_empty()).then(|| part(v, key))
                }
                _ => Some(v.clone()),
            }
        })
        .collect()
}

/// The local files a new container uses: bind mounts (read, and written unless
/// read-only; not with a remote daemon) and env and label files.
fn container_files(
    d: &D,
    a: &Args,
    file_options: &[&str],
) -> (Vec<Target>, Vec<Target>, Vec<Word>) {
    let cx = d.cx;
    let mut inputs: Vec<Target> = local_files(a, file_options)
        .iter()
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
    // podman reads and writes more files of this machine.
    let (mut inputs, mut outputs, mounts) = container_files(
        d,
        a,
        &[
            "--env-file",
            "--label-file",
            "--authfile",
            "--cert-dir",
            "--decryption-key",
            "--hosts-file",
            "--init-path",
            "--pod-id-file",
        ],
    );
    for f in a.values(&["--cidfile", "--conmon-pidfile", "--pidfile"]) {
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
    phrase.push_str(&host_access(a));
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

/// The options that give a container more of the host than usual: ", privileged, in the
/// host's PID namespace, with the device /dev/sda".
fn host_access(a: &Args) -> String {
    let mut notes = Vec::new();
    if a.has(&["--privileged"]) {
        notes.push("privileged".to_string());
    }
    for (option, name) in [
        ("--pid", "PID"),
        ("--ipc", "IPC"),
        ("--uts", "UTS"),
        ("--userns", "user"),
    ] {
        if a.value(&[option]).is_some_and(|v| v.text == "host") {
            notes.push(format!("in the host's {name} namespace"));
        }
    }
    let texts = |option: &str| -> Vec<String> {
        a.values(&[option]).iter().map(|w| w.text.clone()).collect()
    };
    let mut with = |one: &str, many: &str, items: Vec<String>| {
        if !items.is_empty() {
            let noun = if items.len() == 1 { one } else { many };
            notes.push(format!("with the {noun} {}", list(items)));
        }
    };
    with(
        "device",
        "devices",
        texts("--device")
            .iter()
            .map(|d| d.split(':').next().unwrap_or(d).to_string())
            .collect(),
    );
    with("capability", "capabilities", texts("--cap-add"));
    // `seccomp=unconfined`, `apparmor=unconfined`, `label=disable`: a protection less.
    with(
        "security option",
        "security options",
        texts("--security-opt")
            .into_iter()
            .filter(|o| {
                ["unconfined", "disable", "unmask"]
                    .iter()
                    .any(|t| o.contains(t))
            })
            .collect(),
    );
    notes.iter().map(|n| format!(", {n}")).collect()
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
    phrase.push_str(&host_access(a));
    let mut inputs: Vec<Target> = d.inputs.clone();
    inputs.extend(a.values(&["--env-file"]).into_iter().map(|w| cx.target(w)));
    // docker exec passes stdin with `-i`; compose exec unless detached or given
    // `--interactive=false` (`-T` only turns off the terminal).
    let passes = if noun == "the service" {
        !a.has(&["-d", "--detach"]) && !a.has(&[&off("--interactive")])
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
    // podman's.
    for f in local_files(
        a,
        &[
            "--authfile",
            "--build-arg-file",
            "--cert-dir",
            "--decryption-key",
            "--ignorefile",
        ],
    ) {
        inputs.push(cx.target(&f));
    }
    for s in a.values(&["--secret"]) {
        if let Some(f) = secret_input(s) {
            inputs.push(cx.target(&f));
        }
    }
    for s in a.values(&["--ssh"]) {
        for f in ssh_inputs(s) {
            inputs.push(cx.target(&f));
        }
    }
    for c in a.values(&["--build-context"]) {
        if let Some(t) = build_context_input(cx, c) {
            inputs.push(t);
        }
    }
    for c in a.values(&["--cache-from"]) {
        if let Some(f) = local_cache_path(c, "src") {
            inputs.push(cx.target(&f));
        }
    }
    for c in a.values(&["--cache-to"]) {
        if let Some(f) = local_cache_path(c, "dest") {
            outputs.push(cx.target(&f));
        }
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
    for f in a.values(&["--iidfile", "--metadata-file", "--logfile"]) {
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

/// File input from `--secret`: `type=file` (or omitted without `env=`) with `src=` / `source=`.
fn secret_input(w: &Word) -> Option<Word> {
    let mut kind = None;
    let mut has_env = false;
    let mut src = None;
    for field in w.text.split(',') {
        match field.split_once('=') {
            Some(("type", v)) => kind = Some(v),
            Some(("env", _)) => has_env = true,
            Some(("src" | "source", v)) => src = Some(v),
            _ => {}
        }
    }
    let is_file = match kind {
        Some("file") => true,
        Some(_) => false,
        None => !has_env,
    };
    is_file
        .then_some(src)
        .flatten()
        .filter(|s| !s.is_empty())
        .map(|s| part(w, s))
}

/// File inputs from `--ssh id=path[,path…]` (`default` without `=` uses `$SSH_AUTH_SOCK`).
fn ssh_inputs(w: &Word) -> Vec<Word> {
    let Some((_, paths)) = w.text.split_once('=') else {
        return Vec::new();
    };
    paths
        .split(',')
        .filter(|p| !p.is_empty())
        .map(|p| part(w, p))
        .collect()
}

/// Input target from `--build-context name=val`: local path, `oci-layout://path`, or URL;
/// `docker-image://` and `target:` name no file here.
fn build_context_input(cx: &Cx, w: &Word) -> Option<Target> {
    let (_, val) = w.text.split_once('=')?;
    if val.is_empty() || val.starts_with("docker-image://") || val.starts_with("target:") {
        return None;
    }
    if let Some(path) = val.strip_prefix("oci-layout://") {
        return (!path.is_empty()).then(|| cx.target(&part(w, path)));
    }
    if val.contains("://") || val.starts_with("git@") {
        return Some(Target::Url {
            url: val.to_string(),
        });
    }
    Some(cx.target(&part(w, val)))
}

/// Local path from `--cache-from type=local,src=PATH` or `--cache-to type=local,dest=PATH`.
fn local_cache_path(w: &Word, key: &str) -> Option<Word> {
    let mut local = false;
    let mut path = None;
    for field in w.text.split(',') {
        match field.split_once('=') {
            Some(("type", "local")) => local = true,
            Some(("type", _)) => local = false,
            Some((k, v)) if k == key => path = Some(v),
            _ => {}
        }
    }
    local
        .then_some(path)
        .flatten()
        .filter(|p| !p.is_empty())
        .map(|p| part(w, p))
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

fn services(words: &[&Word]) -> String {
    if words.is_empty() {
        "the services".to_string()
    } else {
        named("service", words)
    }
}

/// `docker compose …`, `docker-compose …`. `podman compose` runs whichever provider is
/// installed (docker-compose or podman-compose, whose options differ) and `podman-compose`
/// has options of its own: not described.
fn compose(mut d: D, args: &[Word]) -> Option<Operation> {
    if d.tool == "podman" {
        return None;
    }
    let cx = d.cx;
    let (g, rest) = pflag(args, &[COMPOSE_GLOBAL, HELP], false)?;
    let typed = format!("{} compose", d.tool);
    if g.has(&["--help"]) {
        return Some(help_op(&typed));
    }
    let Some((first, sub_args)) = rest.split_first() else {
        return g.has(&["--version"]).then(|| version_op(&typed));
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
    // exec/run: options end at the service (the rest is the command's).
    let interspersed = !matches!(sub, "exec" | "run");
    let (a, after) = pflag(sub_args, &[compose_options(sub)?, HELP], interspersed)?;
    if a.has(&["--help"]) {
        return Some(help_op(&format!("{typed} {sub}")));
    }
    let project = g
        .value(&["-p", "--project-name"])
        .map(|w| w.text.clone())
        .or_else(|| env_val(cx, "COMPOSE_PROJECT_NAME"));
    let project_dir = g.value(&["--project-directory"]);
    let mut target_note = String::new();
    if let Some(p) = project {
        target_note.push_str(&format!(" of the project {}", q(&p)));
    }
    if let Some(dir) = project_dir {
        target_note.push_str(&format!(" in {}", cx.show(dir)));
    }
    target_note.push_str(&d.daemon_suffix());
    let short = format!("{typed} {sub}");
    if g.has(&["--dry-run"]) || a.has(&["--dry-run"]) {
        return Some(
            op(
                Category::Other,
                &format!(
                    "show what {}{target_note} would do",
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
    // `--remove-orphans`: the containers of services no longer in the Compose file go too.
    let orphans = if a.has(&["--remove-orphans"]) {
        ", deleting the containers of services not in the Compose file"
    } else {
        ""
    };
    if sub == "version" {
        return Some(version_op(&typed));
    }
    let mut o = match sub {
        "up" if a.has(&["--no-start"]) => {
            let verb = if a.has(&["--build"]) {
                "build and create"
            } else {
                "create"
            };
            let category = if orphans.is_empty() {
                Category::Other
            } else {
                Category::Delete
            };
            with(op(
                category,
                &format!("{verb} the containers of {these}{orphans}"),
                &short,
            ))
        }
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
            if a.has(&["--renew-anon-volumes"]) {
                phrase.push_str(", with new anonymous volumes");
            }
            phrase.push_str(orphans);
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
            let orphans = if a.has(&["--remove-orphans"]) {
                ", and the containers of services not in the Compose file"
            } else {
                ""
            };
            with(op(
                Category::Delete,
                &format!("stop {these} and delete their {what}{orphans}"),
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
                with(
                    op(
                        Category::Write,
                        &format!("write {what} to {}", cx.show(f)),
                        &short,
                    )
                    .outputs(vec![cx.target(f)]),
                )
            } else if a.has(&["--services"]) {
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
            let mut build_inputs = inputs.clone();
            for s in a.values(&["--ssh"]) {
                for f in ssh_inputs(s) {
                    build_inputs.push(cx.target(&f));
                }
            }
            let o = if a.has(&["--print"]) {
                shown(
                    Category::Read,
                    format!("show the build definition of {these}"),
                    &short,
                )
            } else if a.has(&["--check"]) {
                op(
                    Category::Other,
                    &format!("check the build of {these}"),
                    &short,
                )
            } else if a.has(&["--push"]) {
                op(
                    Category::Send,
                    &format!("build and push the images of {these}"),
                    &short,
                )
            } else {
                op(
                    Category::Other,
                    &format!("build the images of {these}"),
                    &short,
                )
            };
            Some(o.inputs(build_inputs))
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
            let category = if orphans.is_empty() {
                Category::Other
            } else {
                Category::Delete
            };
            with(op(category, &format!("{verb} {these}{orphans}"), &short))
        }
        "create" => {
            let category = if orphans.is_empty() {
                Category::Other
            } else {
                Category::Delete
            };
            with(op(
                category,
                &format!("create the containers of {these}{orphans}"),
                &short,
            ))
        }
        "rm" => {
            let verb = if a.has(&["-s", "--stop"]) {
                "stop and delete the containers"
            } else {
                "delete the stopped containers"
            };
            let volumes = if a.has(&["--volumes"]) {
                " and their anonymous volumes"
            } else {
                ""
            };
            with(op(
                Category::Delete,
                &format!("{verb} of {these}{volumes}"),
                &short,
            ))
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
            phrase.push_str(&host_access(&a));
            if !mounts.is_empty() {
                phrase.push_str(&format!(
                    ", with {} mounted",
                    list(mounts.iter().map(|w| cx.show(w)).collect())
                ));
            }
            phrase.push_str(orphans);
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
    }?;
    o.phrase.push_str(&target_note);
    Some(o)
}
