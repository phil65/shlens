__version__: str

def analyze(source: str, cwd: str | None = None) -> str:
    """Parse `source`; the flow and all views as one JSON string."""

def schema() -> str:
    """The JSON Schema of the flow and its views, as a JSON string."""

def cli_main(argv: list[str]) -> int:
    """Run the `shlens` command line with `argv`; returns the exit code."""
