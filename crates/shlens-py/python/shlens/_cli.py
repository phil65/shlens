"""The `shlens` command: the Rust command line, compiled into the package."""

import sys

from ._shlens import cli_main


def main() -> None:
    """Run the command line with `sys.argv` and exit with its exit code."""
    sys.exit(cli_main(sys.argv))
