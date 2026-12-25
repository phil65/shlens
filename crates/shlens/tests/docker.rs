//! `docker` (and `podman`) subcommands and `docker compose`: phrase, category, and the
//! files of this machine they touch (never the paths inside a container).

use shlens::Category;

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

fn unknown(cmd: &str) {
    assert_eq!(category(cmd), None, "{cmd}: {}", phrase(cmd));
}

// ------------------------------------------------------------------ reading

#[test]
fn listing_containers_and_images() {
    assert_eq!(phrase("docker ps"), "list the running containers");
    assert_eq!(phrase("docker ps -a"), "list all containers");
    assert_eq!(
        phrase("docker ps -q"),
        "list the IDs of the running containers"
    );
    assert_eq!(
        phrase("docker ps --filter name=web --format '{{.Names}}'"),
        "list the running containers matching `name=web`"
    );
    assert_eq!(phrase("docker container ls -a"), "list all containers");
    assert_eq!(phrase("docker images"), "list the images");
    assert_eq!(phrase("docker image ls app"), "list the images of `app`");
    assert_eq!(phrase("docker network ls"), "list the Docker networks");
    assert_eq!(phrase("docker volume ls"), "list the Docker volumes");
    assert_eq!(
        phrase("docker volume ls -q"),
        "list the names of the Docker volumes"
    );
    assert_eq!(
        phrase("docker top web"),
        "list the processes of the container `web`"
    );
    assert_eq!(category("docker ps"), Some(Category::Find));
    assert_eq!(short("docker ps -a"), "docker ps");
    assert_eq!(short("docker container ls"), "docker ps");
}

#[test]
fn showing_logs_and_details() {
    assert_eq!(
        phrase("docker logs web"),
        "show the logs of the container `web`"
    );
    assert_eq!(
        phrase("docker logs --tail 50 web"),
        "show the last 50 log lines of the container `web`"
    );
    assert_eq!(
        phrase("docker logs -f --since 10m web"),
        "follow the logs of the container `web` since `10m`"
    );
    assert_eq!(
        phrase("docker logs -n 1 web"),
        "show the last log line of the container `web`"
    );
    assert_eq!(
        phrase("docker logs web --tail=20"),
        "show the last 20 log lines of the container `web`"
    );
    assert_eq!(phrase("docker inspect web"), "show the details of `web`");
    assert_eq!(
        phrase("docker inspect -f '{{.State.Status}}' web"),
        "show `{{.State.Status}}` of `web`"
    );
    assert_eq!(
        phrase("docker image inspect app:1"),
        "show the details of the image `app:1`"
    );
    assert_eq!(
        phrase("docker stats --no-stream"),
        "show the resource usage of the running containers"
    );
    assert_eq!(
        phrase("docker stats --no-stream web db"),
        "show the resource usage of the containers `web` and `db`"
    );
    assert_eq!(phrase("docker info"), "show the Docker system information");
    assert_eq!(phrase("docker system df"), "show the disk usage of Docker");
    assert_eq!(
        phrase("docker port web"),
        "show the port mappings of the container `web`"
    );
    assert_eq!(phrase("docker version"), "print the docker version");
    assert_eq!(phrase("docker --version"), "print the docker version");
    assert_eq!(phrase("docker -v"), "print the docker version");
    for cmd in ["docker logs web", "docker inspect web", "docker info"] {
        assert_eq!(category(cmd), Some(Category::Read), "{cmd}");
    }
    assert_eq!(category("docker version"), Some(Category::Print));
}

#[test]
fn help_changes_nothing() {
    assert_eq!(phrase("docker --help"), "show the help of `docker`");
    assert_eq!(phrase("docker rm --help"), "show the help of `docker rm`");
    assert_eq!(
        phrase("docker compose down --help"),
        "show the help of `docker compose down`"
    );
    assert_eq!(category("docker system prune -h"), Some(Category::Print));
    // `-h` is the host name of a new container; after the image, the command's own.
    assert_eq!(
        phrase("docker run -h box alpine"),
        "start a container from `alpine`"
    );
    assert_eq!(
        phrase("docker run alpine ls --help"),
        "run `ls --help` in a new container from `alpine`"
    );
    assert_eq!(
        phrase("docker exec web rm --help"),
        "run `rm --help` in the container `web`"
    );
}

// ------------------------------------------------------------------ running code

#[test]
fn run_describes_the_command_without_parsing_it() {
    assert_eq!(
        phrase("docker run --rm alpine cat /etc/hosts"),
        "run `cat /etc/hosts` in a new container from `alpine`"
    );
    assert_eq!(
        phrase("docker run -d --name web -p 8080:80 nginx"),
        "start the container `web` from `nginx` in the background"
    );
    assert_eq!(
        phrase("docker run --rm -it alpine"),
        "start a container from `alpine`"
    );
    assert_eq!(
        phrase("docker run --entrypoint sh app -c 'ls /'"),
        "run `sh -c ls /` in a new container from `app`"
    );
    assert_eq!(
        category("docker run --rm alpine true"),
        Some(Category::RunCode)
    );
    assert_eq!(short("docker run --rm alpine true"), "docker run");
    // Paths inside the container are no files of this machine.
    assert_eq!(files("docker run --rm alpine cat /etc/hosts"), none());
    assert_eq!(files("docker run --rm alpine rm -rf /data"), none());
}

#[test]
fn bind_mounts_and_env_files_are_local_files() {
    let f = files("docker run --rm -v ./src:/src -w /src python:3.14 pytest");
    assert_eq!(f.read, ["/srv/app/src"]);
    assert_eq!(f.written, ["/srv/app/src"]);
    assert_eq!(
        phrase("docker run --rm -v ./src:/src -w /src python:3.14 pytest"),
        "run `pytest` in a new container from `python:3.14`, with ./src mounted"
    );
    // Read-only mounts are only read; named volumes are no files.
    let f = files("docker run --rm -v /srv/data:/data:ro -v cache:/cache app");
    assert_eq!(f.read, ["/srv/data"]);
    assert!(f.written.is_empty(), "{:?}", f.written);
    let f = files(
        "docker run --rm --mount type=bind,source=/srv/conf,target=/conf,readonly \
         --mount type=volume,source=db,target=/db app",
    );
    assert_eq!(f.read, ["/srv/conf"]);
    assert!(f.written.is_empty());
    assert_eq!(
        files("docker run --rm --env-file .env app").read,
        ["/srv/app/.env"]
    );
    // A remote daemon mounts its own paths.
    assert_eq!(
        files("docker -H ssh://build.example.com run --rm -v /data:/data app"),
        none()
    );
}

#[test]
fn exec_runs_a_command_in_a_container() {
    assert_eq!(
        phrase("docker exec web cat /etc/hosts"),
        "run `cat /etc/hosts` in the container `web`"
    );
    assert_eq!(files("docker exec web cat /etc/hosts"), none());
    assert_eq!(
        phrase("docker exec -it web sh"),
        "run `sh` in the container `web`"
    );
    assert_eq!(
        phrase("docker exec -u root -w /app web id"),
        "run `id` in the container `web` as the user `root`"
    );
    assert_eq!(
        phrase("docker exec -d web touch /tmp/x"),
        "run `touch /tmp/x` in the container `web` in the background"
    );
    assert_eq!(
        phrase("docker exec -i db psql -U app < dump.sql"),
        "run `psql -U app` in the container `db`, input from dump.sql"
    );
    assert_eq!(
        files("docker exec -i db psql -U app < dump.sql").read,
        ["/srv/app/dump.sql"]
    );
    assert_eq!(
        files("docker exec --env-file .env web env").read,
        ["/srv/app/.env"]
    );
    assert_eq!(category("docker exec web ls"), Some(Category::RunCode));
    // Without the container and the command there is nothing to describe.
    unknown("docker exec web");
}

// ------------------------------------------------------------------ changes

#[test]
fn lifecycle() {
    assert_eq!(phrase("docker start web"), "start the container `web`");
    assert_eq!(
        phrase("docker stop web db"),
        "stop the containers `web` and `db`"
    );
    assert_eq!(
        phrase("docker restart -t 5 web"),
        "restart the container `web`"
    );
    assert_eq!(phrase("docker kill web"), "kill the container `web`");
    assert_eq!(
        phrase("docker kill -s HUP web"),
        "send the signal `HUP` to the container `web`"
    );
    assert_eq!(
        phrase("docker create --name web nginx"),
        "create the container `web` from `nginx`"
    );
    assert_eq!(
        phrase("docker tag app:1 registry.example.com/app:1"),
        "tag the image `app:1` as `registry.example.com/app:1`"
    );
    assert_eq!(
        phrase("docker rename web web-old"),
        "rename the container `web` to `web-old`"
    );
    assert_eq!(
        phrase("docker network create backend"),
        "create the Docker network `backend`"
    );
    assert_eq!(
        phrase("docker volume create data"),
        "create the Docker volume `data`"
    );
    assert_eq!(
        phrase("docker login registry.example.com"),
        "log in to registry.example.com"
    );
    assert_eq!(phrase("docker login -u app"), "log in to Docker Hub");
    for cmd in [
        "docker start web",
        "docker stop web",
        "docker kill web",
        "docker tag a b",
        "docker network create n",
        "docker login",
    ] {
        assert_eq!(category(cmd), Some(Category::Other), "{cmd}");
    }
    unknown("docker stop");
    unknown("docker frobnicate web");
}

#[test]
fn deleting() {
    assert_eq!(phrase("docker rm web"), "delete the container `web`");
    assert_eq!(
        phrase("docker rm -fv web"),
        "delete the container `web` and its anonymous volumes (even if running)"
    );
    assert_eq!(phrase("docker rmi app:1"), "delete the image `app:1`");
    assert_eq!(phrase("docker image rm app:1"), "delete the image `app:1`");
    assert_eq!(
        phrase("docker network rm backend"),
        "delete the Docker network `backend`"
    );
    assert_eq!(
        phrase("docker volume rm data"),
        "delete the Docker volume `data`"
    );
    assert_eq!(
        phrase("docker system prune -f"),
        "delete unused Docker data (stopped containers, unused networks, dangling images, build cache)"
    );
    assert_eq!(
        phrase("docker system prune -af --volumes"),
        "delete unused Docker data (stopped containers, unused networks, unused images, build cache, unused volumes)"
    );
    assert_eq!(
        phrase("docker image prune -f"),
        "delete the dangling images"
    );
    assert_eq!(phrase("docker image prune -a"), "delete all unused images");
    assert_eq!(
        phrase("docker container prune"),
        "delete the stopped containers"
    );
    assert_eq!(
        phrase("docker volume prune -f"),
        "delete the unused volumes"
    );
    assert_eq!(phrase("docker builder prune -f"), "delete the build cache");
    for cmd in [
        "docker rm web",
        "docker rmi app",
        "docker system prune -f",
        "docker volume rm data",
    ] {
        assert_eq!(category(cmd), Some(Category::Delete), "{cmd}");
    }
}

#[test]
fn registry() {
    assert_eq!(
        phrase("docker pull nginx:1.27"),
        "pull the image `nginx:1.27`"
    );
    assert_eq!(
        phrase("docker pull -a nginx"),
        "pull all tags of the image `nginx`"
    );
    assert_eq!(category("docker pull nginx"), Some(Category::Fetch));
    assert_eq!(
        phrase("docker push registry.example.com/app:1"),
        "push the image `registry.example.com/app:1`"
    );
    assert_eq!(category("docker push app"), Some(Category::Send));
    assert_eq!(
        phrase("docker search alpine"),
        "search Docker Hub for `alpine`"
    );
    assert_eq!(category("docker search alpine"), Some(Category::Fetch));
    assert_eq!(
        phrase("docker manifest inspect registry.example.com/app:1"),
        "show the manifest of the image `registry.example.com/app:1` from its registry"
    );
    assert_eq!(
        phrase("docker buildx imagetools inspect app:1 --raw"),
        "show the manifest of the image `app:1` from its registry"
    );
    assert_eq!(
        category("docker manifest inspect app"),
        Some(Category::Fetch)
    );
}

#[test]
fn build() {
    assert_eq!(
        phrase("docker build -t app ."),
        "build the image `app` from the current folder"
    );
    assert_eq!(files("docker build -t app .").read, ["/srv/app"]);
    let f = files("docker build -f docker/Dockerfile -t app:dev ctx");
    assert_eq!(f.read, ["/srv/app/docker/Dockerfile", "/srv/app/ctx"]);
    assert_eq!(
        phrase("docker buildx build --platform linux/amd64 -t app --push ."),
        "build and push the image `app` from the current folder"
    );
    assert_eq!(
        category("docker buildx build -t app --push ."),
        Some(Category::Send)
    );
    assert_eq!(
        phrase("docker build --check -f Dockerfile ."),
        "check the build of the current folder"
    );
    assert_eq!(
        phrase("docker build ."),
        "build an image from the current folder"
    );
    assert_eq!(category("docker build ."), Some(Category::Other));
    assert_eq!(
        phrase("docker build -o out ."),
        "build an image from the current folder"
    );
    assert_eq!(files("docker build -o out .").written, ["/srv/app/out"]);
    assert_eq!(
        phrase("docker build -t app https://example.com/app.git"),
        "build the image `app` from https://example.com/app.git"
    );
    assert_eq!(files("docker build https://example.com/app.git"), none());
    assert_eq!(short("docker buildx build ."), "docker build");
}

#[test]
fn copying_has_one_local_side() {
    assert_eq!(
        phrase("docker cp web:/etc/app.conf ./app.conf"),
        "copy /etc/app.conf from the container `web` to ./app.conf"
    );
    let f = files("docker cp web:/etc/app.conf ./app.conf");
    assert!(f.read.is_empty(), "{:?}", f.read);
    assert_eq!(f.written, ["/srv/app/app.conf"]);
    assert_eq!(
        phrase("docker cp ./dist web:/srv/www"),
        "copy ./dist to /srv/www in the container `web`"
    );
    let f = files("docker cp ./dist web:/srv/www");
    assert_eq!(f.read, ["/srv/app/dist"]);
    assert!(f.written.is_empty(), "{:?}", f.written);
    assert_eq!(
        category("docker cp ./dist web:/srv/www"),
        Some(Category::Write)
    );
    // A variable may name the container.
    assert_eq!(
        phrase("docker cp \"$c:/tmp/report.pdf\" out/"),
        "copy /tmp/report.pdf from the container `$c` to out/"
    );
    assert_eq!(
        files("docker cp \"$c:/tmp/report.pdf\" out/").written,
        ["/srv/app/out/"]
    );
    // Both or neither side in a container: not understood.
    unknown("docker cp a:/x b:/y");
    unknown("docker cp a b");
}

#[test]
fn save_and_load() {
    assert_eq!(
        phrase("docker save -o app.tar app:1"),
        "save the image `app:1` to app.tar"
    );
    assert_eq!(
        files("docker save -o app.tar app:1").written,
        ["/srv/app/app.tar"]
    );
    assert_eq!(
        phrase("docker load -i app.tar"),
        "load the images from app.tar"
    );
    assert_eq!(files("docker load -i app.tar").read, ["/srv/app/app.tar"]);
}

#[test]
fn global_options_come_before_the_subcommand() {
    assert_eq!(
        phrase("docker --context remote ps -a"),
        "list all containers in the context `remote`"
    );
    assert_eq!(
        phrase("docker -H tcp://192.0.2.5:2375 ps"),
        "list the running containers on tcp://192.0.2.5:2375"
    );
    assert_eq!(phrase("docker --log-level error images"), "list the images");
}

#[test]
fn podman_takes_the_same_descriptions() {
    assert_eq!(phrase("podman ps -a"), "list all containers");
    assert_eq!(
        phrase("podman run --rm alpine echo hi"),
        "run `echo hi` in a new container from `alpine`"
    );
    assert_eq!(short("podman ps"), "podman ps");
}

// ------------------------------------------------------------------ compose

#[test]
fn compose() {
    assert_eq!(
        phrase("docker compose up -d"),
        "start the services in the background"
    );
    assert_eq!(
        phrase("docker compose up -d --build web"),
        "build and start the service `web` in the background"
    );
    assert_eq!(phrase("docker-compose up"), "start the services");
    assert_eq!(category("docker compose up -d"), Some(Category::RunCode));
    assert_eq!(
        phrase("docker compose down"),
        "stop the services and delete their containers and networks"
    );
    assert_eq!(
        phrase("docker compose down -v --rmi all"),
        "stop the services and delete their containers, networks, volumes and images"
    );
    assert_eq!(category("docker compose down"), Some(Category::Delete));
    assert_eq!(
        phrase("docker compose ps"),
        "list the containers of the services"
    );
    assert_eq!(
        phrase("docker compose ps -q web"),
        "list the containers of the service `web`"
    );
    assert_eq!(
        phrase("docker compose logs --tail 100 web"),
        "show the last 100 log lines of the service `web`"
    );
    assert_eq!(
        phrase("docker compose logs -f --since 5m"),
        "follow the logs of the services since `5m`"
    );
    assert_eq!(
        phrase("docker compose exec -T db psql -U app"),
        "run `psql -U app` in the service `db`"
    );
    assert_eq!(
        phrase("docker compose run --rm web pytest -x"),
        "run `pytest -x` in a new container of the service `web`"
    );
    assert_eq!(files("docker compose exec web cat /etc/hosts"), none());
    assert_eq!(
        phrase("docker compose restart web"),
        "restart the service `web`"
    );
    assert_eq!(phrase("docker compose stop"), "stop the services");
    assert_eq!(
        phrase("docker compose build web worker"),
        "build the images of the services `web` and `worker`"
    );
    assert_eq!(
        phrase("docker compose pull"),
        "pull the images of the services"
    );
    assert_eq!(category("docker compose pull"), Some(Category::Fetch));
    assert_eq!(
        phrase("docker compose config"),
        "show the Compose configuration"
    );
    assert_eq!(
        phrase("docker compose config --services"),
        "list the Compose services"
    );
    assert_eq!(phrase("docker compose ls"), "list the Compose projects");
    assert_eq!(
        phrase("docker compose rm -f web"),
        "delete the stopped containers of the service `web`"
    );
    assert_eq!(short("docker compose up -d"), "docker compose up");
    assert_eq!(short("docker-compose up -d"), "docker compose up");
    unknown("docker compose frobnicate");
}

#[test]
fn compose_files_are_read() {
    let f = files("docker compose -f deploy/compose.yml --env-file .env.prod up -d");
    assert_eq!(
        f.read,
        ["/srv/app/deploy/compose.yml", "/srv/app/.env.prod"]
    );
    assert_eq!(
        phrase("docker compose -f deploy/compose.yml -p app logs web"),
        "show the logs of the service `web` of the project `app`"
    );
    assert_eq!(
        phrase("docker compose --dry-run up -d"),
        "show what `docker compose up -d` would do"
    );
    assert_eq!(
        category("docker compose --dry-run down"),
        Some(Category::Other)
    );
    assert_eq!(
        phrase("docker compose down --dry-run"),
        "show what `docker compose down --dry-run` would do"
    );
}

#[test]
fn incomplete_commands_never_fail() {
    for cmd in [
        "docker",
        "docker -H",
        "docker run",
        "docker run --name",
        "docker run -v",
        "docker exec",
        "docker exec -u",
        "docker cp",
        "docker cp web:",
        "docker compose",
        "docker compose -f",
        "docker compose exec",
        "docker logs --tail",
        "docker network",
        "docker system",
        "docker image",
        "docker build -f",
        "docker run --mount",
    ] {
        let _ = step(cmd);
    }
}

// ------------------------------------------------------------------ review findings

#[test]
fn options_of_run_must_all_be_known() {
    // `--net` is a hidden alias of `--network` (it takes a value).
    let f = files("docker run --net host -v /etc:/host alpine ls /host");
    assert_eq!(f.read, ["/etc"]);
    assert_eq!(
        phrase("docker run --net host -v /etc:/host alpine ls /host"),
        "run `ls /host` in a new container from `alpine`, with /etc mounted"
    );
    // An option not in the table: the image can't be told, so no description.
    unknown("podman run --frobnicate web -v /srv/data:/data alpine sh");
    // podman's own options are in its table.
    assert_eq!(
        phrase("podman run --pod web -v /srv/data:/data alpine sh"),
        "run `sh` in a new container from `alpine`, with /srv/data mounted"
    );
    unknown("docker run --pod web -v /srv/data:/data alpine sh");
    unknown("docker exec --frobnicate x web ls");
    unknown("docker compose run --frobnicate x web ls");
}

#[test]
fn compose_config_output_file() {
    assert_eq!(
        phrase("docker compose config --services -o services.txt"),
        "write the Compose services to services.txt"
    );
    assert_eq!(
        files("docker compose config --services -o services.txt").written,
        ["/srv/app/services.txt"]
    );
    assert_eq!(
        category("docker compose config --volumes --output vols.txt"),
        Some(Category::Write)
    );
}

#[test]
fn compose_run_entrypoint() {
    assert_eq!(
        phrase("docker compose run --entrypoint 'rm -rf /data' web"),
        "run `rm -rf /data` in a new container of the service `web`"
    );
    assert_eq!(
        phrase("docker compose run --entrypoint sh web -c 'ls /'"),
        "run `sh -c ls /` in a new container of the service `web`"
    );
}

#[test]
fn build_exports_with_key_value_outputs() {
    assert_eq!(
        files("docker build -o type=local,dest=./dist .").written,
        ["/srv/app/dist"]
    );
    assert_eq!(
        files("docker buildx build --output type=tar,dest=out.tar .").written,
        ["/srv/app/out.tar"]
    );
    assert_eq!(
        files("docker build --output=type=docker .").written,
        Vec::<String>::new()
    );
    assert_eq!(
        category("docker buildx build --output type=image,name=r.example.com/app,push=true ."),
        Some(Category::Send)
    );
}

// ------------------------------------------------------------------ option tables

#[test]
fn every_option_must_be_known() {
    // An option outside the subcommand's table may take a value: the operands can't be
    // told apart.
    unknown("docker rm --bogus 5 web");
    unknown("docker compose logs --bogus 5 web");
    unknown("docker volume rm --bogus x data");
    unknown("docker ps --bogus");
    unknown("docker compose up --bogus");
    unknown("docker inspect web --bogus");
    // `-t` is podman's `--time`; docker's rm has none.
    unknown("docker rm -t 5 web");
    // Options of the tool go before the subcommand.
    unknown("docker ps -H tcp://192.0.2.5:2375");
    unknown("docker compose up -f deploy/compose.yml");
}

#[test]
fn podman_has_options_of_its_own() {
    assert_eq!(
        phrase("podman rm --time 5 web"),
        "delete the container `web`"
    );
    assert_eq!(phrase("podman rm -t 5 web"), "delete the container `web`");
    assert_eq!(phrase("podman stop -t 5 web"), "stop the container `web`");
    // podman's stop has no `--signal`, docker's has.
    unknown("podman stop -s KILL web");
    assert_eq!(
        phrase("docker stop -s KILL web"),
        "stop the container `web`"
    );
    // podman's `-n` of logs is `--names`; its `--tail` has no short form.
    assert_eq!(
        phrase("podman logs -n web"),
        "show the logs of the container `web`"
    );
    unknown("podman logs -n 5 web");
    assert_eq!(
        phrase("podman logs --tail 5 web"),
        "show the last 5 log lines of the container `web`"
    );
    assert_eq!(
        phrase("docker logs -n 5 web"),
        "show the last 5 log lines of the container `web`"
    );
    // podman's `images -n` is `--noheading`.
    assert_eq!(phrase("podman images -n"), "list the images");
    assert_eq!(
        phrase("podman ps --sort names"),
        "list the running containers"
    );
    assert_eq!(
        phrase("podman inspect -t image app"),
        "show the details of the image `app`"
    );
    unknown("docker inspect -t image app");
}

#[test]
fn podman_options_that_widen_what_is_changed() {
    assert_eq!(
        phrase("podman rm -af"),
        "delete all containers (even if running)"
    );
    assert_eq!(category("podman rm -a"), Some(Category::Delete));
    assert_eq!(
        phrase("podman rm --depend web"),
        "delete the container `web` and the containers that depend on it"
    );
    assert_eq!(phrase("podman stop -a"), "stop all containers");
    assert_eq!(phrase("podman start --all"), "start all containers");
    assert_eq!(phrase("podman kill --all"), "kill all containers");
    assert_eq!(phrase("podman rmi -a"), "delete all images");
    assert_eq!(phrase("podman volume rm -a"), "delete all Podman volumes");
    assert_eq!(
        phrase("podman volume rm -f data"),
        "delete the Podman volume `data` and the containers that use it"
    );
    assert_eq!(
        phrase("podman network rm -f backend"),
        "delete the Podman network `backend` and the containers that use it"
    );
    // docker's `-f` only ignores a missing network.
    assert_eq!(
        phrase("docker network rm -f backend"),
        "delete the Docker network `backend`"
    );
    assert_eq!(phrase("podman logout -a"), "log out of all registries");
    assert_eq!(
        phrase("podman wait --condition running web"),
        "wait for the container `web` to be `running`"
    );
    // Which containers `--latest`, `--cidfile` and `--filter` select is not read.
    unknown("podman rm -l");
    unknown("podman stop --latest");
    unknown("podman rm --cidfile web.cid");
    unknown("podman stop --filter name=web");
    unknown("podman exec -l ls");
    // `docker rm -l` removes a link, not the container.
    unknown("docker rm -l web/db");
    // `ps -l` lists the latest container.
    assert_eq!(phrase("podman ps -l"), "list the latest created container");
}

#[test]
fn podman_commands_that_differ() {
    // `podman builder prune` is `podman image prune`.
    assert_eq!(
        phrase("podman builder prune -f"),
        "delete the dangling images"
    );
    assert_eq!(phrase("podman buildx prune -a"), "delete all unused images");
    assert_eq!(
        phrase("podman system prune -f"),
        "delete unused Podman data (stopped containers, unused pods, unused networks, dangling images)"
    );
    assert_eq!(
        phrase("podman system prune -a --volumes --build"),
        "delete unused Podman data (stopped containers, unused pods, unused networks, unused images, build containers, unused volumes)"
    );
    // podman searches the registries it is configured with.
    assert_eq!(
        phrase("podman search alpine"),
        "search the image registries for `alpine`"
    );
    // podman's diff compares containers or images.
    assert_eq!(phrase("podman diff web"), "show the changed files of `web`");
    // Commands podman doesn't have.
    unknown("podman buildx ls");
    unknown("podman buildx du");
    unknown("podman context show");
    // The compose provider podman runs (docker-compose or podman-compose) is not known.
    unknown("podman compose up -d");
    unknown("podman-compose up -d");
}

#[test]
fn podman_options_naming_files() {
    // Files read or written here are file targets; options this handler doesn't read
    // leave the command unknown.
    let f = files("podman run --rm --pidfile app.pid --env-file .env --hosts-file hosts app");
    assert_eq!(f.read, ["/srv/app/.env", "/srv/app/hosts"]);
    assert_eq!(f.written, ["/srv/app/app.pid"]);
    let f = files("podman build --ignorefile .ignore --logfile build.log -t app .");
    assert_eq!(f.read, ["/srv/app/.ignore", "/srv/app"]);
    assert_eq!(f.written, ["/srv/app/build.log"]);
    unknown("podman run --rootfs /srv/root sh");
    unknown("podman run --replace --name web nginx");
    unknown("podman run --rmi alpine true");
    unknown("podman build -v /srv/cache:/cache .");
    unknown("podman push --digestfile app.digest app");
    unknown("podman commit --iidfile app.iid web");
    unknown("podman login --authfile auth.json registry.example.com");
    unknown("podman --out ps.txt ps");
}

#[test]
fn podman_global_options() {
    // Some of podman's global options may follow the subcommand.
    assert_eq!(
        phrase("podman ps --log-level=error"),
        "list the running containers"
    );
    assert_eq!(
        phrase("podman --root /srv/storage images"),
        "list the images"
    );
    unknown("podman ps --remote");
    unknown("podman -H tcp://192.0.2.5:2375 ps");
    // A remote service mounts its own paths.
    assert_eq!(files("podman --remote run --rm -v /data:/data app"), none());
    assert_eq!(
        files("podman --url ssh://web1/run/podman.sock run --rm -v /data:/data app"),
        none()
    );
    assert_eq!(files("podman -c web1 run --rm -v /data:/data app"), none());
    assert_eq!(phrase("podman ps -h"), "show the help of `podman ps`");
    assert_eq!(phrase("podman --version"), "print the podman version");
}

#[test]
fn option_forms() {
    // `--opt=value`, attached and `=` forms of short options.
    assert_eq!(
        phrase("docker ps -n 5"),
        "list the last 5 created containers"
    );
    assert_eq!(
        phrase("docker ps -n5"),
        "list the last 5 created containers"
    );
    assert_eq!(
        phrase("docker ps -n=5"),
        "list the last 5 created containers"
    );
    assert_eq!(
        phrase("docker ps --last=5"),
        "list the last 5 created containers"
    );
    assert_eq!(
        phrase("docker logs -fn 20 web"),
        "follow the last 20 log lines of the container `web`"
    );
    // Options after operands, and `--` before them.
    assert_eq!(
        phrase("docker rm web -f"),
        "delete the container `web` (even if running)"
    );
    assert_eq!(
        phrase("docker rm -f -- web"),
        "delete the container `web` (even if running)"
    );
    assert_eq!(phrase("docker rm -- -f"), "delete the container `-f`");
    // A value missing at the end.
    unknown("docker logs web --tail");
    unknown("docker stop web -t");
    // Booleans with a value: read, or unknown when it is none.
    assert_eq!(
        phrase("docker rm --force=false web"),
        "delete the container `web`"
    );
    assert_eq!(
        phrase("docker rm -f --force=false web"),
        "delete the container `web`"
    );
    assert_eq!(
        phrase("docker rm --force=true web"),
        "delete the container `web` (even if running)"
    );
    assert_eq!(
        phrase("docker rm -f=1 web"),
        "delete the container `web` (even if running)"
    );
    unknown("docker rm --force=maybe web");
    assert_eq!(
        phrase("docker run -d=false --rm=false alpine"),
        "start a container from `alpine`"
    );
    assert_eq!(
        phrase("docker run --detach=true alpine"),
        "start a container from `alpine` in the background"
    );
    // The command of a container keeps its options.
    assert_eq!(
        phrase("docker run alpine ls --bogus"),
        "run `ls --bogus` in a new container from `alpine`"
    );
    assert_eq!(
        phrase("docker run -- alpine ls"),
        "run `ls` in a new container from `alpine`"
    );
    // `docker top C` passes what follows to ps.
    assert_eq!(
        phrase("docker top web -ef"),
        "list the processes of the container `web`"
    );
    unknown("docker top --bogus web");
    // Hidden aliases docker accepts.
    assert_eq!(
        phrase("docker run --net=host alpine"),
        "start a container from `alpine`"
    );
}

#[test]
fn compose_options() {
    assert_eq!(
        phrase("docker compose up --no-start"),
        "create the containers of the services"
    );
    assert_eq!(
        category("docker compose up --no-start"),
        Some(Category::Other)
    );
    assert_eq!(
        phrase("docker compose up -d --remove-orphans"),
        "start the services in the background, deleting the containers of services not in the Compose file"
    );
    assert_eq!(
        phrase("docker compose down --remove-orphans"),
        "stop the services and delete their containers and networks, and the containers of services not in the Compose file"
    );
    assert_eq!(
        phrase("docker compose kill --remove-orphans"),
        "kill the services, deleting the containers of services not in the Compose file"
    );
    assert_eq!(
        category("docker compose kill --remove-orphans"),
        Some(Category::Delete)
    );
    assert_eq!(
        phrase("docker compose rm -fv web"),
        "delete the stopped containers of the service `web` and their anonymous volumes"
    );
    assert_eq!(
        phrase("docker compose build --print"),
        "show the build definition of the services"
    );
    assert_eq!(
        phrase("docker compose build --check web"),
        "check the build of the service `web`"
    );
    // exec passes stdin unless detached or `--interactive=false`.
    assert_eq!(
        files("docker compose exec -T db psql -U app < dump.sql").read,
        ["/srv/app/dump.sql"]
    );
    assert_eq!(
        files("docker compose exec --interactive=false db psql < dump.sql"),
        none()
    );
    assert_eq!(
        phrase("docker compose exec --no-TTY db psql"),
        "run `psql` in the service `db`"
    );
    assert_eq!(
        phrase("docker compose logs web --tail=5"),
        "show the last 5 log lines of the service `web`"
    );
    assert_eq!(
        phrase("docker compose --no-ansi ps"),
        "list the containers of the services"
    );
    assert_eq!(
        phrase("docker compose ps --services"),
        "list the containers of the services"
    );
}

#[test]
fn legacy_builder() {
    assert_eq!(
        phrase("DOCKER_BUILDKIT=0 docker build --force-rm -t app ."),
        "build the image `app` from the current folder"
    );
    unknown("DOCKER_BUILDKIT=0 docker build --push -t app .");
}

// ------------------------------------------------------------------ review findings 2

#[test]
fn compose_orphans_are_deleted() {
    assert_eq!(
        category("docker compose create --remove-orphans"),
        Some(Category::Delete)
    );
    assert_eq!(
        category("docker compose up --no-start --remove-orphans"),
        Some(Category::Delete)
    );
    assert_eq!(category("docker compose create"), Some(Category::Other));
}

#[test]
fn podman_force_deletes_containers_too() {
    assert_eq!(
        phrase("podman volume rm -af"),
        "delete all Podman volumes and the containers that use them"
    );
    assert_eq!(
        phrase("podman rmi -f app"),
        "delete the image `app` and the containers that use it"
    );
    assert_eq!(
        phrase("podman rmi -af"),
        "delete all images and the containers that use them"
    );
    // docker's `-f` untags; containers stay.
    assert_eq!(phrase("docker rmi -f app"), "delete the image `app`");
    // `--external` cleans up leftovers instead of the unused data.
    assert_eq!(
        phrase("podman system prune --external"),
        "delete the leftovers of containers and layers Podman no longer knows"
    );
    unknown("podman system prune --external --volumes");
    assert_eq!(
        phrase("podman image prune --external --build-cache"),
        "delete the dangling images (also those used by external containers) and the persistent build cache"
    );
}

#[test]
fn a_bare_switch_after_false_turns_it_on() {
    assert_eq!(
        files("docker compose exec --interactive=false -i db psql < dump.sql").read,
        ["/srv/app/dump.sql"]
    );
    assert_eq!(
        phrase("docker rm --force=false -f web"),
        "delete the container `web` (even if running)"
    );
}

#[test]
fn podman_file_options() {
    // `none` and `image` are keywords of `--hosts-file`.
    assert_eq!(
        files("podman run --rm --hosts-file none app").read,
        Vec::<String>::new()
    );
    assert_eq!(
        files("podman run --rm --hosts-file=image app").read,
        Vec::<String>::new()
    );
    // `--decryption-key KEY:PASSPHRASE`: the key is the file.
    assert_eq!(
        files("podman run --rm --decryption-key key.pem:secret app").read,
        ["/srv/app/key.pem"]
    );
    assert_eq!(
        files("podman build --decryption-key=key.pem:secret .").read,
        ["/srv/app/key.pem", "/srv/app"]
    );
    // `--chrootdirs` names folders inside the container.
    assert_eq!(
        files("podman run --rm --chrootdirs /srv/jail app").read,
        Vec::<String>::new()
    );
}

#[test]
fn build_secret_ssh_context_and_cache_targets() {
    let f = files(
        "docker build \
         --secret id=tok,src=secrets/token.txt \
         --secret id=other,source=./other.key \
         --secret id=envonly,env=MY_TOKEN \
         --secret type=env,id=env2,src=MY_ENV \
         --ssh default \
         --ssh github=keys/id_ed25519,keys/extra \
         --build-context docs=./docs \
         --build-context base=docker-image://alpine:3.20 \
         --build-context stage=target:builder \
         --build-context repo=https://example.com/repo.git \
         --build-context oci=oci-layout://./oci \
         --cache-from type=local,src=./cache-in \
         --cache-from type=registry,ref=example.com/app:cache \
         --cache-to type=local,dest=./cache-out,mode=max \
         --cache-to type=inline \
         -t app .",
    );
    assert_eq!(
        f.read,
        [
            "/srv/app/secrets/token.txt",
            "/srv/app/other.key",
            "/srv/app/keys/id_ed25519",
            "/srv/app/keys/extra",
            "/srv/app/docs",
            "/srv/app/oci",
            "/srv/app/cache-in",
            "/srv/app",
        ]
    );
    assert_eq!(f.written, ["/srv/app/cache-out"]);
    assert_eq!(
        files("podman build --secret id=s,src=s.txt --cache-to type=local,dest=out .").written,
        ["/srv/app/out"]
    );
    assert_eq!(
        files("podman build --secret id=s,src=s.txt .").read,
        ["/srv/app/s.txt", "/srv/app"]
    );
    assert_eq!(
        files("docker compose build --ssh default=keys/id_ed25519 web").read,
        ["/srv/app/keys/id_ed25519"]
    );
}

#[test]
fn run_refuses_splittable_or_dynamic_option_words() {
    unknown("docker run $OPTS alpine echo hi");
    unknown("docker run --rm $OPTS alpine echo hi");
    unknown("docker run ${OPTS} alpine");
    unknown("docker run $(opts) alpine echo hi");
    unknown("docker run {a,b} echo hi");
    unknown("docker create $OPTS alpine");
    unknown("docker exec $OPTS web ls");
    unknown("docker compose run $OPTS web ls");
    unknown("docker compose exec $OPTS web ls");
    unknown("podman run $OPTS alpine sh");
    // A literal prefix cannot become an option; `--` ends option parsing.
    assert_eq!(
        phrase("docker run --rm myrepo/app:$TAG pytest"),
        "run `pytest` in a new container from `myrepo/app:$TAG`"
    );
    assert_eq!(
        phrase("docker run -- \"$IMG\" echo hi"),
        "run `echo hi` in a new container from `$IMG`"
    );
}
