#!/usr/bin/env python3
"""Generate an original OHLC fixture; no network, market data or third-party packages."""
import argparse
from datetime import date, timedelta
from pathlib import Path

START = date(2025, 1, 1)
EPOCH = date(1970, 1, 1)
DAYS = 90
DRIFT = (0, 310, 455, 230, 160, -170, -460, -290, -100,
         190, 320, 120, -220, -390, -130)
HEADER = "utc_day,unix_seconds,open_cents,high_cents,low_cents,close_cents"


def dataset():
    state = 5381
    previous = 24000
    rows = [HEADER]

    def step():
        nonlocal state
        state = (1664525 * state + 1013904223) & 0xFFFFFFFF
        return state >> 16

    for index in range(DAYS):
        day = START + timedelta(days=index)
        opened = previous + step() % 241 - 120
        regime = (120, -95, 30)[index // 30]
        drift = DRIFT[index % len(DRIFT)] * (2 if 30 <= index < 60 else 1)
        close = previous + regime + drift + step() % 261 - 130
        # A fixed reversal ensures the demo exercises losing as well as winning fills.
        if index == 3:
            close -= 1350
        high = max(opened, close) + 35 + step() % 261
        low = min(opened, close) - 35 - step() % 241
        time = (day - EPOCH).days * 86400
        rows.append(f"{day},{time},{opened},{high},{low},{close}")
        previous = close
    return ("\n".join(rows) + "\n").encode("ascii")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--check", action="store_true", help="verify the bundled CSV instead of rewriting it")
    args = parser.parse_args()
    fixture = Path(__file__).resolve().parents[1] / "data" / "synthetic-daily.csv"
    if args.check:
        if not fixture.is_file() or fixture.read_bytes() != dataset():
            parser.exit(1, f"Fixture differs from generator output: {fixture}\n")
        print("Synthetic fixture matches generator.")
    else:
        fixture.write_bytes(dataset())


if __name__ == "__main__":
    main()
