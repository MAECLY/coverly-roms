"""Started by scripts/dev/analyze-card.sh, which checks the computer first."""

import os
import sys

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))

from cardcheck.disks import PhysicalDisks  # noqa: E402
from cardcheck.session import Session  # noqa: E402
from cardcheck.ui import Interrupts  # noqa: E402

if __name__ == "__main__":
    if len(sys.argv) > 1:
        sys.exit("Este programa no admite opciones.")
    results = os.path.join(os.path.expanduser("~"), "Coverly-analisis-de-tarjetas")
    sys.exit(Session(PhysicalDisks(), Interrupts(), results).run())
