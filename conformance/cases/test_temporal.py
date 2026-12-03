# SPDX-License-Identifier: Apache-2.0
# Adapted from Ibis (https://github.com/ibis-project/ibis), Copyright 2015 Ibis developers.
# Modified for ibis-rs; see NOTICE at the repository root.

"""ibis/backends/tests/test_temporal.py

Ported so far: field extraction, truncation, literals and constructors,
strftime with a literal format, timestamps and dates moved by intervals, ISO
years, numbers as timestamps, deltas of dates and timestamps, buckets,
strings read by a format, timestamps given a time zone, times of day.
test_now and test_today (and their _from_projection twins) have no one right
answer and are procedures. No golden, because Python Ibis on DuckDB can't
produce one: test_timestamp_extract_epoch_seconds (its result doesn't fit
the int32 Ibis declares), test_integer_to_timestamp (DuckDB has two of its
four units), and what gives an interval (test_interval_literal and the two
differences of test_temporal_binop); those are procedures on the Rust side
(`crates/ibis-conformance/src/moments.rs`), and so is test_time_literal,
which also asks the engine for the name of the type. Not yet:
test_timestamp_precision_output[ns], which needs a timestamp finer than a
microsecond.

Tests with several assertions become `name#1`, `name#2`.
"""

from __future__ import annotations

import datetime
import operator

import ibis
import ibis.expr.datatypes as dt
import numpy as np
import pandas as pd

from cases import Registry, column, scalar, table

r = Registry("test_temporal")

for attr in ["year", "month", "day"]:
    r.add(f"test_date_extract[date-{attr}]", column(lambda t, attr=attr: getattr(t.timestamp_col.date(), attr)()))
    r.add(
        f"test_date_extract[cast-{attr}]", column(lambda t, attr=attr: getattr(t.timestamp_col.cast("date"), attr)())
    )

for attr in ["year", "month", "day", "day_of_year", "quarter", "hour", "minute", "second"]:
    r.add(f"test_timestamp_extract[{attr}]", column(lambda t, attr=attr: getattr(t.timestamp_col, attr)()))

VALUE = "2015-09-01 14:48:05.359"
r.params(
    "test_timestamp_extract_literal",
    {
        "year": scalar(lambda: ibis.timestamp(VALUE).year()),
        "month": scalar(lambda: ibis.timestamp(VALUE).month()),
        "day": scalar(lambda: ibis.timestamp(VALUE).day()),
        "hour": scalar(lambda: ibis.timestamp(VALUE).hour()),
        "minute": scalar(lambda: ibis.timestamp(VALUE).minute()),
        "second": scalar(lambda: ibis.timestamp(VALUE).second()),
        "millisecond": scalar(lambda: ibis.timestamp(VALUE).millisecond()),
        "day_of_week_index": scalar(lambda: ibis.timestamp(VALUE).day_of_week.index()),
        "day_of_week_full_name": scalar(lambda: ibis.timestamp(VALUE).day_of_week.full_name()),
    },
)

r.add("test_timestamp_extract_microseconds", column(lambda t: t.timestamp_col.microsecond()))
r.add("test_timestamp_extract_milliseconds", column(lambda t: t.timestamp_col.millisecond()))
r.add("test_timestamp_extract_week_of_year", column(lambda t: t.timestamp_col.week_of_year()))

TRUNCATE = {
    "year": "Y", "quarter": "Q", "month": "M", "W-W": "W", "D-D": "D", "h-h": "h", "m-min": "m", "s-s": "s",
    "ms-ms": "ms", "us-us": "us",
}  # fmt: skip
for pid, unit in TRUNCATE.items():
    r.add(f"test_timestamp_truncate[{pid}]", column(lambda t, unit=unit: t.timestamp_col.truncate(unit)))
# DuckDB does not round to the nanosecond. Ibis's test expects pandas's
# `floor("ns")`, which for these timestamps is the column as it is.
r.add("test_timestamp_truncate[ns-ns]", column(lambda t: t.timestamp_col))
for unit in ["Y", "Q", "M", "D", "W"]:
    r.add(f"test_date_truncate[{unit}]", column(lambda t, unit=unit: t.timestamp_col.date().truncate(unit)))

r.add(
    "test_strftime[literal_format_str]", column(lambda t: t.timestamp_col.strftime("%Y%m%d")),
)

DAYS = {
    "sunday": "2017-01-01", "monday": "2017-01-02", "tuesday": "2017-01-03", "wednesday": "2017-01-04",
    "thursday": "2017-01-05", "friday": "2017-01-06", "saturday": "2017-01-07",
}  # fmt: skip
for pid, date in DAYS.items():
    r.add(
        f"test_day_of_week_scalar[{pid}]#1",
        scalar(lambda date=date: ibis.literal(date).cast(dt.date).day_of_week.index()),
    )
    r.add(
        f"test_day_of_week_scalar[{pid}]#2",
        scalar(lambda date=date: ibis.literal(date).cast(dt.date).day_of_week.full_name()),
    )

r.add("test_day_of_week_column#1", column(lambda t: t.timestamp_col.day_of_week.index()))
r.add("test_day_of_week_column#2", column(lambda t: t.timestamp_col.day_of_week.full_name()))
r.params(
    "test_day_of_week_column_group_by",
    {
        "day_of_week_index": table(
            lambda t: t.group_by("string_col").aggregate(
                day_of_week_result=t.timestamp_col.day_of_week.index().count()
            )
        ),
        "day_of_week_full_name": table(
            lambda t: t.group_by("string_col").aggregate(
                day_of_week_result=t.timestamp_col.day_of_week.full_name().length().sum()
            )
        ),
    },
)

r.add("test_date_literal", scalar(lambda: ibis.date(2022, 2, 4)))
r.add("test_timestamp_literal", scalar(lambda: ibis.timestamp(2022, 2, 4, 16, 20, 0)))
r.add(
    "test_date_column_from_ymd",
    table(
        lambda t: t.select(
            "id", ibis.date(t.timestamp_col.year(), t.timestamp_col.month(), t.timestamp_col.day()).name("timestamp_col")
        )
    ),
)


def _from_ymdhms(t):
    c = t.timestamp_col
    return t.select(
        "id", ibis.timestamp(c.year(), c.month(), c.day(), c.hour(), c.minute(), c.second()).name("timestamp_col")
    )


r.add("test_timestamp_column_from_ymdhms", table(_from_ymdhms))
r.add("test_date_scalar_from_iso", scalar(lambda: ibis.date(ibis.literal("2022-02-24"))))
r.add(
    "test_date_column_from_iso",
    column(lambda t: ibis.date(t.year.cast("string") + "-" + t.month.cast("string").lpad(2, "0") + "-13")),
)

# The second half of each id is the pandas class Ibis's test builds the
# expected column with.
INTERVAL_UNITS = {
    "Y-DateOffset": "Y", "Q-DateOffset": "Q", "M-DateOffset": "M", "W-DateOffset": "W", "D-DateOffset": "D",
    "h-Timedelta": "h", "m-Timedelta": "m", "s-Timedelta": "s", "ms-Timedelta": "ms", "us-Timedelta": "us",
}  # fmt: skip
for pid, unit in INTERVAL_UNITS.items():
    r.add(
        f"test_integer_to_interval_timestamp[{pid}]",
        column(lambda t, unit=unit: t.timestamp_col + t.int_col.as_interval(unit)),
    )


def _date_col(t):
    month = t.date_string_col[:2]
    day = t.date_string_col[3:5]
    year = t.date_string_col[6:8]
    return ("20" + year + "-" + month + "-" + day).cast("date")


for unit in ["Y", "Q", "M", "W", "D"]:
    r.add(
        f"test_integer_to_interval_date[{unit}]", column(lambda t, unit=unit: _date_col(t) + t.int_col.as_interval(unit))
    )

r.params(
    "test_temporal_binop",
    {
        "timestamp-add-interval": column(lambda t: t.timestamp_col + ibis.interval(days=4)),
        "timestamp-add-interval-binop": column(
            lambda t: t.timestamp_col + (ibis.interval(days=4) - ibis.interval(days=2))
        ),
        "timestamp-add-interval-binop-different-units": column(
            lambda t: t.timestamp_col + (ibis.interval(days=4) + ibis.interval(hours=2))
        ),
        "timestamp-subtract-interval": column(lambda t: t.timestamp_col - ibis.interval(days=17)),
        "date-add-interval": column(lambda t: t.timestamp_col.date() + ibis.interval(days=4)),
        "date-subtract-interval": column(lambda t: t.timestamp_col.date() - ibis.interval(days=14)),
    },
)

TIMEDELTAS = {
    "large-days": "36500D", "weeks": "5W", "three-days": "3D", "two-hours": "2h", "three-minutes": "3m",
    "ten-seconds": "10s",
}  # fmt: skip
for pid, delta in TIMEDELTAS.items():
    r.add(
        f"test_temporal_binop_pandas_timedelta[{pid}-plus]",
        column(lambda t, delta=delta: t.timestamp_col + pd.Timedelta(delta)),
    )
    r.add(
        f"test_temporal_binop_pandas_timedelta[{pid}-minus]",
        column(lambda t, delta=delta: t.timestamp_col - pd.Timedelta(delta)),
    )

r.add(
    "test_interval_add_cast_scalar",
    column(lambda t: t.timestamp_col.date() + ibis.literal(10).cast("interval('D')")),
)
r.add(
    "test_interval_add_cast_column",
    table(lambda t: t.select("id", (t.timestamp_col.date() + t.bigint_col.cast("interval('D')")).name("tmp"))),
)

r.add("test_extract_iso_year[timestamp]", column(lambda t: t.timestamp_col.iso_year()))
r.add("test_extract_iso_year[date]", column(lambda t: t.timestamp_col.date().iso_year()))
r.add("test_iso_year_does_not_match_date_year", scalar(lambda: ibis.date("2022-01-01").iso_year()))
r.add(
    "test_timestamp_extract_milliseconds_with_big_value",
    scalar(lambda: ibis.timestamp("2021-01-01 01:30:59.333456").millisecond()),
)

r.add("test_integer_cast_to_timestamp_column", column(lambda t: t.int_col.cast("timestamp")))
r.add("test_integer_cast_to_timestamp_scalar", table(lambda t: t.aggregate(tmp=t.int_col.min().cast("timestamp"))))
for dtype in ["timestamp", "timestamp(1)", "timestamp(3)", "timestamp(6)"]:
    r.add(
        f"test_subsecond_cast_to_timestamp[{dtype}]",
        scalar(lambda dtype=dtype: ibis.literal("1699109238.5").cast(float).cast(dtype)),
    )



def _strftime_by_column(t):
    t = t.mutate(suffix=ibis.literal("%d"))
    return t.select("id", formatted=t.timestamp_col.strftime("%Y%m" + t.suffix))


r.add("test_strftime[column_format_str]", table(_strftime_by_column))


def _string_as_time(t):
    t = t.mutate(time_string_col=t.timestamp_col.truncate("s").time().cast(str))
    return t.select("id", time=t.time_string_col.as_time("%H:%M:%S"))


r.add("test_string_as_time", table(_string_as_time))
r.params(
    "test_extract_time_from_timestamp",
    {
        "second": scalar(lambda: ibis.timestamp(datetime.datetime(2023, 1, 7, 13, 20, 5, 0)).time()),
        "subsecond": scalar(lambda: ibis.timestamp(datetime.datetime(2023, 1, 7, 13, 20, 5, 561021)).time()),
    },
)
r.add("test_delta[time]", scalar(lambda: ibis.time("23:59:59").delta(ibis.time("01:58:00"), unit="hour")))

r.add("test_big_timestamp", scalar(lambda: ibis.timestamp("2419-10-11 10:10:25")))
r.add("test_large_timestamp", scalar(lambda: ibis.timestamp("4567-01-01 00:00:00")))
r.params(
    "test_timestamp_precision_output",
    {
        "ms": scalar(lambda: ibis.literal("2023-01-07 13:20:05.561").cast(dt.Timestamp(scale=3))),
        "us": scalar(lambda: ibis.literal("2023-01-07 13:20:05.561021").cast(dt.Timestamp(scale=6))),
    },
)

DATES = {"simple": "2017-12-31", "large": "9999-01-02", "small": "0001-07-17", "medium": "2150-01-01"}
for pid, value in DATES.items():
    r.add(f"test_date_scalar[identity-{pid}]", scalar(lambda value=value: ibis.date(value)))
    r.add(
        f"test_date_scalar[fromstring-{pid}]",
        scalar(lambda value=value: ibis.date(datetime.date.fromisoformat(value))),
    )

r.add("test_simple_unix_date_offset", scalar(lambda: ibis.date("2023-04-07").epoch_days()))
r.params(
    "test_delta",
    {
        "date": scalar(lambda: ibis.date("1992-10-01").delta(ibis.date("1992-09-30"), unit="day")),
        "timestamp": scalar(
            lambda: ibis.timestamp("1992-10-01 01:58:00").delta(ibis.timestamp("1992-09-30 23:59:59"), unit="hour")
        ),
    },
)

DATE = datetime.date(2010, 11, 1)


def _built_date(t):
    return (
        t.year.cast("string") + "-" + t.month.cast("string").lpad(2, "0") + "-" + (t.int_col + 1).cast("string").lpad(2, "0")
    ).cast("date")


r.params(
    "test_timestamp_date_comparison",
    {
        "column_date": column(lambda t: _built_date(t) == DATE),
        "date_column": column(lambda t: ibis.literal(DATE) == _built_date(t)),
    },
)

BUCKETS = {
    "milliseconds": {"milliseconds": 50}, "seconds": {"seconds": 2}, "minutes": {"minutes": 5}, "hours": {"hours": 2},
    "days": {"days": 2},
}  # fmt: skip
for pid, width in BUCKETS.items():
    r.add(f"test_timestamp_bucket[{pid}]", column(lambda t, width=width: t.timestamp_col.bucket(**width)))
for pid, minutes in {"pos": 2, "neg": -2}.items():
    r.add(
        f"test_timestamp_bucket_offset[{pid}]",
        column(lambda t, minutes=minutes: t.timestamp_col.bucket(minutes=5, offset=ibis.interval(minutes=minutes))),
    )

# date_string_col is mm/dd/yy. The [pyspark_format] ids pass Java's pattern
# through to the engine and are not applicable: patterns here are C's.
r.add("test_string_as_timestamp[mysql_format]", column(lambda t: t.date_string_col.as_timestamp("%m/%d/%y")))
r.add("test_string_as_date[mysql_format]", column(lambda t: t.date_string_col.as_date("%m/%d/%y")))

# A column given the zone UTC, against a moment with that zone and against
# one without (numpy's has none).
for op in ["gt", "ge", "lt", "le", "eq", "ne"]:
    r.add(
        f"test_timestamp_comparison_filter[{op}]",
        table(
            lambda t, op=op: t.filter(
                getattr(operator, op)(
                    t.timestamp_col.cast("timestamp('UTC')"), pd.Timestamp("20100302", tz="UTC").to_pydatetime()
                )
            )
        ),
    )
    r.add(
        f"test_timestamp_comparison_filter_numpy[{op}]",
        table(
            lambda t, op=op: t.filter(
                getattr(operator, op)(
                    t.timestamp_col.cast("timestamp('UTC')"), np.datetime64("2010-03-02 00:00:00.000123")
                )
            )
        ),
    )

for pid, zone in {"name": "Europe/London", "iso": "PST8PDT"}.items():
    r.add(
        f"test_timestamp_with_timezone_literal[{pid}]",
        scalar(lambda zone=zone: ibis.timestamp(2022, 2, 4, 16, 20, 0).cast(dt.Timestamp(timezone=zone))),
    )
