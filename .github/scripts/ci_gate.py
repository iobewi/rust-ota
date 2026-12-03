#!/usr/bin/env python3
"""Fail the automatic CI gate unless the host suite succeeded."""
import os
import sys


def main(env=os.environ):
    host = env.get("HOST")
    if host != "success":
        print(f"CI gate refused: host {host or 'missing'}", file=sys.stderr)
        return 1
    print("CI gate: host tests succeeded.")
    return 0


if __name__ == "__main__":
    sys.exit(main())
