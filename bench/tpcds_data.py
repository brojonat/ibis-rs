# /// script
# requires-python = ">=3.11"
# dependencies = ["duckdb==1.4.*"]
# ///
"""Generate TPC-DS data with DuckDB's dsdgen.

Writes ci/tpcds/sf<SF>/tpcds.duckdb, and leaves it alone if it is already
there. The scale factor Ibis's own suite uses is 0.45: its queries are
written to find rows (or, for ten of them, none) at that size.

Usage: tpcds_data.py [SF]   (default 0.45)
"""

from __future__ import annotations

import sys
from pathlib import Path

import duckdb

ROOT = Path(__file__).resolve().parent.parent


def main(sf: str) -> None:
    out = ROOT / "ci" / "tpcds" / ("sf" + sf.replace(".", "_"))
    duck = out / "tpcds.duckdb"
    if duck.exists():
        return
    out.mkdir(parents=True, exist_ok=True)
    tmp = duck.with_suffix(".tmp")
    tmp.unlink(missing_ok=True)
    print(f"dsdgen sf={sf}", file=sys.stderr)
    con = duckdb.connect(str(tmp))
    con.install_extension("tpcds")
    con.load_extension("tpcds")
    con.execute(f"CALL dsdgen(sf={float(sf)})")
    con.close()
    tmp.rename(duck)


if __name__ == "__main__":
    main(sys.argv[1] if len(sys.argv) > 1 else "0.45")
