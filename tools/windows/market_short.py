"""The least of the plug-in market in BAE's real window, in a few minutes (Windows): market_online.py's `short`.

    python tools/windows/market_short.py path/to/bae.exe out_folder project.aep
"""

import os
import sys

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from market_online import short, windows  # noqa: E402

if __name__ == "__main__":
    sys.stdout.reconfigure(encoding="utf-8", errors="replace")
    windows(*(os.path.abspath(a) for a in sys.argv[1:4]), short)
