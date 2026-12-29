"""Installing a plug-in out of a repository on GitHub, in BAE's real window (Windows): market_online.py's `repository`.

    python tools/windows/market_github.py path/to/bae.exe out_folder project.aep [owner/name@tag]

What goes wrong is tried with addresses that are there for everybody. What is right needs a repository with the
example `com.example.vignette`; without one only the rest is tried. Needs to be run as administrator, for the firewall.
"""

import functools
import os
import sys

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from market_online import repository, windows  # noqa: E402
from plugin_market import connection  # noqa: E402

if __name__ == "__main__":
    sys.stdout.reconfigure(encoding="utf-8", errors="replace")
    good = sys.argv[4] if len(sys.argv) > 4 else os.environ.get("BAE_TRY_REPOSITORY")
    try:
        windows(*(os.path.abspath(a) for a in sys.argv[1:4]), functools.partial(repository, good=good))
    finally:
        connection(True)
