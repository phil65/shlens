# Rust

```bash
cargo add shlens
```

--8<-- "README.md:rust"

`shlens::parse_with(command, Some("/repo"))` also takes the directory the command starts in, which
resolves the paths in `files()`.

Parsing is synchronous and returns a `Flow`, not a `Result`. All types implement serde's `Serialize`;
the JSON is the same in every language. The full API reference is on
[docs.rs/shlens](https://docs.rs/shlens).
