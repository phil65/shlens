# shlens

See what a shell command does before it runs.

--8<-- "README.md:intro"

## Install

=== "Python"

    ```bash
    pip install shlens   # Python 3.14+, also installs the shlens command
    ```

=== "Command line"

    ```bash
    cargo install shlens-cli   # or, without Rust: uv tool install shlens
    ```

=== "TypeScript"

    ```bash
    npm install shlens
    ```

=== "Rust"

    ```bash
    cargo add shlens
    ```

## Where to go next

- [Examples](examples.md): what shlens says about typical commands, by kind of tool (files, text,
  git, Python, TypeScript, Rust, containers, …).
- [Python](python.md), [command line](cli.md), [TypeScript](typescript.md), [Rust](rust.md): the same
  `parse()` and the same views in each.
- [The views](views.md): steps, data flow, files, summary, text tree and Mermaid, and the fields of a step.
- [Operations](operations.md): which commands are known and what is recorded about each.
