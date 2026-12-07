# /// script
# requires-python = ">=3.11"
# dependencies = [
#   "ibis-framework[duckdb]==12.*",
#   "duckdb==1.4.*",
#   "pyarrow",
#   "pytest",
#   "python-dateutil",
# ]
# ///
"""Run Ibis's own TPC-DS queries on Python Ibis and keep the results.

The query expressions are imported from Ibis's test suite
(ibis/backends/tests/tpc/ds/test_queries.py), and run on DuckDB over the
data of bench/tpcds_data.py. Each result is written to
conformance/golden/tpcds/dsNN.parquet: what the Rust port of the query
must return.

Nine of the 99 are not written in Ibis (they need ROLLUP, and their tests
there are expected failures). For those the result is that of the
benchmark's SQL as Ibis ships it (ibis/backends/tests/tpc/queries/duckdb/ds),
which is what Ibis's tests compare every query with.

stdout: one JSON object per query:
  {"query": "ds01", "rows": 100, "source": "ibis", "error": null}

Usage: gen_tpcds.py [--sf 0.45] [QUERY_SUBSTRING]
"""

from __future__ import annotations

import argparse
import json
import sys
from pathlib import Path

import ibis
import pyarrow as pa
import pyarrow.parquet as pq

ROOT = Path(__file__).resolve().parent.parent


def unwrap(f):
    """The undecorated query function behind Ibis's @tpc_test wrapper."""
    while hasattr(f, "__wrapped__"):
        f = f.__wrapped__
    return f


def main() -> int:
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument("--sf", default="0.45")
    ap.add_argument("filter", nargs="?", default="")
    args = ap.parse_args()

    from ibis.backends.tests.tpc.ds import test_queries as tq

    data = ROOT / "ci" / "tpcds" / ("sf" + args.sf.replace(".", "_")) / "tpcds.duckdb"
    con = ibis.duckdb.connect(str(data), read_only=True)
    tables = {t: con.table(t) for t in con.list_tables()}
    out = ROOT / "conformance" / "golden" / "tpcds"
    out.mkdir(parents=True, exist_ok=True)
    failed = False
    for n in range(1, 100):
        name = f"ds{n:02d}"
        if args.filter not in name:
            continue
        fn = unwrap(getattr(tq, f"test_{n:02d}"))
        rec = {"query": name, "rows": None, "source": "ibis", "error": None}
        try:
            params = fn.__code__.co_varnames[: fn.__code__.co_argcount]
            try:
                expr = fn(**{p: tables[p] for p in params})
            except (NotImplementedError, AttributeError):
                # not written in Ibis: the benchmark's own SQL
                sql = Path(tq.__file__).parent.parent / "queries" / "duckdb" / "ds" / f"{n:02d}.sql"
                expr = con.sql(sql.read_text().strip().rstrip(";"))
                rec["source"] = "sql"
            # to_pandas, as Ibis's own TPC tests do
            result = con.to_pandas(expr)
            rec["rows"] = len(result)
            rec["schema"] = [f"{k}: {v}" for k, v in expr.schema().items()]
            pq.write_table(pa.Table.from_pandas(result, preserve_index=False), out / f"{name}.parquet")
        except Exception as e:  # report and keep going: one query shouldn't sink the run
            failed = True
            rec["error"] = f"{type(e).__name__}: {e}"[:300]
        print(json.dumps(rec), flush=True)
    return 1 if failed else 0


if __name__ == "__main__":
    sys.exit(main())
