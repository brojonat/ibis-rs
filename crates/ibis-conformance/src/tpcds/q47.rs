// SPDX-License-Identifier: Apache-2.0
// Adapted from Ibis (https://github.com/ibis-project/ibis), Copyright 2015 Ibis developers.
// Modified for ibis-rs; see NOTICE at the repository root.

//! TPC-DS queries 47 to 59.

use ibis_core::prelude::*;
use ibis_core::{JoinPred, Result, Table};

use super::{DAYS, Query, Tpcds, all, days_between, strs};

pub const QUERIES: [(&str, Query); 13] = [
    ("ds47", ds47),
    ("ds48", ds48),
    ("ds49", ds49),
    ("ds50", ds50),
    ("ds51", ds51),
    ("ds52", ds52),
    ("ds53", ds53),
    ("ds54", ds54),
    ("ds55", ds55),
    ("ds56", ds56),
    ("ds57", ds57),
    ("ds58", ds58),
    ("ds59", ds59),
];

/// Queries 47 and 57: the sales of a brand at one outlet (`outlet` names
/// its columns) by month of 1999, beside the month before and the month
/// after, for the months that are more than a tenth off the year's mean.
fn beside_neighbours(monthly: Table, outlet: &[&str]) -> Result<Table> {
    let brand: Vec<&str> = ["i_category", "i_brand"].into_iter().chain(outlet.iter().copied()).collect();
    let year: Vec<&str> = brand.iter().copied().chain(["d_year"]).collect();
    let v1 = monthly.mutate([
        col("sum_sales").mean().over(WindowSpec::new().partition_by(year.clone())).name("avg_monthly_sales"),
        rank().over(WindowSpec::new().partition_by(brand.clone()).order_by(["d_year", "d_moy"])).name("rn"),
    ])?;
    let (v1_lag, v1_lead) = (v1.view(), v1.view());
    let on = |other: &Table, offset: i64| -> Vec<JoinPred> {
        let mut on: Vec<JoinPred> = brand.iter().map(|key| JoinPred::from(*key)).collect();
        on.push(v1.col("rn").eq(other.col("rn") + offset).into());
        on
    };
    let mut columns: Vec<Expr> = year.iter().map(|c| v1.col(c)).collect();
    columns.extend([
        v1.col("d_moy"),
        v1.col("avg_monthly_sales"),
        v1.col("sum_sales"),
        v1_lag.col("sum_sales").name("psum"),
        v1_lead.col("sum_sales").name("nsum"),
    ]);
    v1.inner_join(&v1_lag, on(&v1_lag, 1))?.inner_join(&v1_lead, on(&v1_lead, -1))?.select(columns)?.filter([
        col("d_year").eq(1999),
        col("avg_monthly_sales").gt(0),
        col("avg_monthly_sales")
            .gt(0)
            .ifelse(
                (col("sum_sales") - col("avg_monthly_sales")).abs() / col("avg_monthly_sales"),
                null(DataType::Float64),
            )
            .gt(0.1),
    ])
}

/// The months queries 47 and 57 read: 1999, and the one on either side.
fn around_1999() -> Expr {
    col("d_year").eq(1999)
        | (col("d_year").eq(1999 - 1) & col("d_moy").eq(12))
        | (col("d_year").eq(1999 + 1) & col("d_moy").eq(1))
}

pub fn ds47(db: &Tpcds) -> Result<Table> {
    let monthly = db
        .item
        .inner_join(&db.store_sales, [("i_item_sk", "ss_item_sk")])?
        .inner_join(&db.date_dim, [("ss_sold_date_sk", "d_date_sk")])?
        .inner_join(&db.store, [("ss_store_sk", "s_store_sk")])?
        .filter([around_1999()])?
        .group_by(["i_category", "i_brand", "s_store_name", "s_company_name", "d_year", "d_moy"])
        .agg([col("ss_sales_price").sum().name("sum_sales")])?;
    let v2 = beside_neighbours(monthly, &["s_store_name", "s_company_name"])?;
    let mut keys = vec![asc(col("sum_sales") - col("avg_monthly_sales"))];
    keys.extend(all(&v2).into_iter().map(asc));
    Ok(v2.order_by(keys)?.limit(100, 0))
}

pub fn ds48(db: &Tpcds) -> Result<Table> {
    let household = |marital: &str, education: &str, low: f64, high: f64| {
        col("cd_marital_status").eq(lit(marital))
            & col("cd_education_status").eq(lit(education))
            & col("ss_sales_price").between(low, high)
    };
    let profit = |states: [&str; 3], low: i64, high: i64| {
        col("ca_country").eq(lit("United States"))
            & col("ca_state").isin(strs(&states))
            & col("ss_net_profit").between(low, high)
    };
    db.store_sales
        .inner_join(&db.store, [("ss_store_sk", "s_store_sk")])?
        .inner_join(&db.date_dim.filter([col("d_year").eq(2000)])?, [("ss_sold_date_sk", "d_date_sk")])?
        .inner_join(&db.customer_demographics, [("ss_cdemo_sk", "cd_demo_sk")])?
        .inner_join(&db.customer_address, [("ss_addr_sk", "ca_address_sk")])?
        .filter([
            household("M", "4 yr Degree", 100.00, 150.00)
                | household("D", "2 yr Degree", 50.00, 100.00)
                | household("S", "College", 150.00, 200.00),
            profit(["CO", "OH", "TX"], 0, 2000)
                | profit(["OR", "MN", "KY"], 150, 3000)
                | profit(["VA", "CA", "MS"], 50, 25000),
        ])?
        .aggregate([col("ss_quantity").sum().name("total")])
}

pub fn ds49(db: &Tpcds) -> Result<Table> {
    let date_dim = &db.date_dim;
    // the ten best and worst items of a channel by what was returned of them
    let ranked = |channel: &str, sales: &Table, returns: &Table, s: &str, r: &str, on: &str, amt: &str| {
        let (sold, returned) = (|column: &str| format!("{s}_{column}"), |column: &str| format!("{r}_{column}"));
        let total =
            |column: String| col(&column).fill_null(0).sum().cast(DataType::Decimal { precision: 15, scale: 4 });
        let top = |by: &str| rank().over(WindowSpec::new().range(None, Some(0)).order_by([by])) + 1;
        sales
            .left_join(
                returns,
                [(sold(on).as_str(), returned(on).as_str()), (sold("item_sk").as_str(), returned("item_sk").as_str())],
            )?
            .inner_join(date_dim, [(sold("sold_date_sk").as_str(), "d_date_sk")])?
            .filter([
                col(&returned(amt)).gt(10000),
                col(&sold("net_profit")).gt(1),
                col(&sold("net_paid")).gt(0),
                col(&sold("quantity")).gt(0),
                col("d_year").eq(2001),
                col("d_moy").eq(12),
            ])?
            .group_by([col(&sold("item_sk")).name("item")])
            .agg([
                (total(returned("return_quantity")) / total(sold("quantity"))).name("return_ratio"),
                (total(returned(amt)) / total(sold("net_paid"))).name("currency_ratio"),
            ])?
            .mutate([top("return_ratio").name("return_rank"), top("currency_ratio").name("currency_rank")])?
            .filter([col("return_rank").le(10) | col("currency_rank").le(10)])?
            // the channel first
            .select([
                lit(channel).name("channel"),
                col("item"),
                col("return_ratio"),
                col("currency_ratio"),
                col("return_rank"),
                col("currency_rank"),
            ])
    };
    let web = ranked("web", &db.web_sales, &db.web_returns, "ws", "wr", "order_number", "return_amt")?;
    let catalog =
        ranked("catalog", &db.catalog_sales, &db.catalog_returns, "cs", "cr", "order_number", "return_amount")?;
    let store = ranked("store", &db.store_sales, &db.store_returns, "ss", "sr", "ticket_number", "return_amt")?;
    Ok(web
        .union(&catalog, false)?
        .union(&store, false)?
        .drop(&["currency_ratio"])?
        // the first column, the fourth, the fifth and the second
        .order_by(["channel", "return_rank", "currency_rank", "item"].map(|c| asc(c).nulls_first()))?
        .limit(100, 0))
}

pub fn ds50(db: &Tpcds) -> Result<Table> {
    let keys = [
        "s_store_name",
        "s_company_id",
        "s_street_number",
        "s_street_name",
        "s_street_type",
        "s_suite_number",
        "s_city",
        "s_county",
        "s_state",
        "s_zip",
    ];
    Ok(db
        .store_sales
        .inner_join(
            &db.store_returns,
            [
                ("ss_ticket_number", "sr_ticket_number"),
                ("ss_item_sk", "sr_item_sk"),
                ("ss_customer_sk", "sr_customer_sk"),
            ],
        )?
        .inner_join(&db.store, [("ss_store_sk", "s_store_sk")])?
        .inner_join(&db.date_dim, [("ss_sold_date_sk", "d_date_sk")])?
        .inner_join(
            &db.date_dim.view().filter([col("d_year").eq(2001), col("d_moy").eq(8)])?,
            [("sr_returned_date_sk", "d_date_sk")],
        )?
        .group_by(keys)
        .agg(days_between("ss_sold_date_sk", "sr_returned_date_sk"))?
        // every column that is not a number of days
        .order_by(keys)?
        .limit(100, 0))
}

pub fn ds51(db: &Tpcds) -> Result<Table> {
    // Ibis's `cumulative_window(group_by="item_sk", order_by="d_date")`
    let cumulative = || WindowSpec::new().partition_by(["item_sk"]).order_by(["d_date"]).rows(None, Some(0));
    let by_day = |sales: &Table, prefix: &str| -> Result<Table> {
        let c = |column: &str| col(&format!("{prefix}_{column}"));
        sales
            .inner_join(&db.date_dim, [(format!("{prefix}_sold_date_sk").as_str(), "d_date_sk")])?
            .filter([col("d_month_seq").between(1200, 1200 + 11), c("item_sk").notnull()])?
            .group_by([c("item_sk").name("item_sk"), col("d_date").name("d_date")])
            .agg([c("sales_price").sum().name("total_sales_price")])?
            .mutate([col("total_sales_price").sum().over(cumulative()).name("cume_sales")])
    };
    let (web_v1, store_v1) = (by_day(&db.web_sales, "ws")?, by_day(&db.store_sales, "ss")?);
    Ok(web_v1
        .join(
            &store_v1,
            [web_v1.col("item_sk").eq(store_v1.col("item_sk")), web_v1.col("d_date").eq(store_v1.col("d_date"))],
            JoinKind::Outer,
        )?
        .select([
            coalesce([web_v1.col("item_sk"), store_v1.col("item_sk")]).name("item_sk"),
            coalesce([web_v1.col("d_date"), store_v1.col("d_date")]).name("d_date"),
            web_v1.col("cume_sales").name("web_sales"),
            store_v1.col("cume_sales").name("store_sales"),
        ])?
        .mutate([
            col("web_sales").max().over(cumulative()).name("web_cumulative"),
            col("store_sales").max().over(cumulative()).name("store_cumulative"),
        ])?
        .filter([col("web_cumulative").gt(col("store_cumulative"))])?
        .order_by([asc("item_sk").nulls_first(), asc("d_date").nulls_first()])?
        .limit(100, 0))
}

pub fn ds52(db: &Tpcds) -> Result<Table> {
    Ok(db
        .date_dim
        .inner_join(&db.store_sales, [("d_date_sk", "ss_sold_date_sk")])?
        .inner_join(&db.item, [("ss_item_sk", "i_item_sk")])?
        .filter([col("i_manager_id").eq(1), col("d_moy").eq(11), col("d_year").eq(2000)])?
        .group_by([col("d_year"), col("i_brand").name("brand"), col("i_brand_id").name("brand_id")])
        .agg([col("ss_ext_sales_price").sum().name("ext_price")])?
        // `brand_id` before `brand`
        .select(["d_year", "brand_id", "brand", "ext_price"])?
        .order_by([asc("d_year"), desc("ext_price"), asc("brand_id")])?
        .limit(100, 0))
}

pub fn ds53(db: &Tpcds) -> Result<Table> {
    let of = |categories: [&str; 3], classes: [&str; 4], brands: [&str; 4]| {
        col("i_category").isin(strs(&categories))
            & col("i_class").isin(strs(&classes))
            & col("i_brand").isin(strs(&brands))
    };
    Ok(db
        .item
        .inner_join(&db.store_sales, [("i_item_sk", "ss_item_sk")])?
        .inner_join(&db.date_dim, [("ss_sold_date_sk", "d_date_sk")])?
        .inner_join(&db.store, [("ss_store_sk", "s_store_sk")])?
        .filter([
            col("d_month_seq").isin((0..12).map(|month| 1200 + month)),
            of(
                ["Books", "Children", "Electronics"],
                ["personal", "portable", "reference", "self-help"],
                ["scholaramalgamalg #14", "scholaramalgamalg #7", "exportiunivamalg #9", "scholaramalgamalg #9"],
            ) | of(
                ["Women", "Music", "Men"],
                ["accessories", "classical", "fragrances", "pants"],
                ["amalgimporto #1", "edu packscholar #1", "exportiimporto #1", "importoamalg #1"],
            ),
        ])?
        .group_by(["i_manufact_id", "d_qoy"])
        .agg([col("ss_sales_price").sum().name("sum_sales")])?
        .drop(&["d_qoy"])?
        .mutate([col("sum_sales")
            .mean()
            .over(WindowSpec::new().partition_by(["i_manufact_id"]))
            .name("avg_quarterly_sales")])?
        .filter([col("avg_quarterly_sales")
            .gt(0)
            .ifelse(
                (col("sum_sales") - col("avg_quarterly_sales")).abs() / col("avg_quarterly_sales"),
                null(DataType::Float64),
            )
            .gt(0.1)])?
        .order_by(["avg_quarterly_sales", "sum_sales", "i_manufact_id"])?
        .limit(100, 0))
}

pub fn ds54(db: &Tpcds) -> Result<Table> {
    let date_dim = &db.date_dim;
    let sales = |t: &Table, prefix: &str| {
        t.select([
            col(&format!("{prefix}_sold_date_sk")).name("sold_date_sk"),
            col(&format!("{prefix}_bill_customer_sk")).name("customer_sk"),
            col(&format!("{prefix}_item_sk")).name("item_sk"),
        ])
    };
    let cs_or_ws_sales = sales(&db.catalog_sales, "cs")?.union(&sales(&db.web_sales, "ws")?, false)?;
    let my_customers = cs_or_ws_sales
        .inner_join(&db.item, [("item_sk", "i_item_sk")])?
        .inner_join(date_dim, [("sold_date_sk", "d_date_sk")])?
        .inner_join(&db.customer, [("customer_sk", "c_customer_sk")])?
        .filter([
            col("i_category").eq(lit("Women")),
            col("i_class").eq(lit("maternity")),
            col("d_moy").eq(12),
            col("d_year").eq(1998),
        ])?
        .select(["c_customer_sk", "c_current_addr_sk"])?
        .distinct();
    let month_after = |months: i64| -> Result<Expr> {
        date_dim
            .view()
            .filter([col("d_year").eq(1998), col("d_moy").eq(12)])?
            .select([(col("d_month_seq") + months).name("d_month_seq")])?
            .distinct()
            .as_scalar()
    };
    let my_revenue = my_customers
        .inner_join(&db.store_sales, [("c_customer_sk", "ss_customer_sk")])?
        .inner_join(&db.customer_address, [("c_current_addr_sk", "ca_address_sk")])?
        .inner_join(&db.store, [("ca_county", "s_county"), ("ca_state", "s_state")])?
        .inner_join(date_dim, [("ss_sold_date_sk", "d_date_sk")])?
        .filter([col("d_month_seq").between(month_after(1)?, month_after(3)?)])?
        .group_by(["c_customer_sk"])
        .agg([col("ss_ext_sales_price").sum().name("revenue")])?;
    let segments = my_revenue.select([(col("revenue") / 50).round(None).cast(DataType::Int32).name("SEGMENT")])?;
    Ok(segments
        .group_by([col("SEGMENT"), (col("SEGMENT") * 50).name("segment_base")])
        .agg([count().name("num_customers")])?
        .relocate(["segment_base"], "num_customers")?
        .order_by([asc("SEGMENT").nulls_first(), asc("num_customers").nulls_first(), asc("segment_base")])?
        .limit(100, 0))
}

pub fn ds55(db: &Tpcds) -> Result<Table> {
    Ok(db
        .date_dim
        .inner_join(&db.store_sales, [("d_date_sk", "ss_sold_date_sk")])?
        .inner_join(&db.item, [("ss_item_sk", "i_item_sk")])?
        .filter([col("i_manager_id").eq(28), col("d_moy").eq(11), col("d_year").eq(1999)])?
        .group_by([col("i_brand").name("brand"), col("i_brand_id").name("brand_id")])
        .agg([col("ss_ext_sales_price").sum().name("ext_price")])?
        // `brand_id` before `brand`
        .select(["brand_id", "brand", "ext_price"])?
        .order_by([desc("ext_price"), asc("brand_id")])?
        .limit(100, 0))
}

pub fn ds56(db: &Tpcds) -> Result<Table> {
    let item = &db.item;
    let colored = item.filter([col("i_color").isin(strs(&["slate", "blanched", "burnished"]))])?;
    let total = |sales: &Table, prefix: &str, addr: &str| -> Result<Table> {
        sales
            .inner_join(&db.date_dim, [(format!("{prefix}_sold_date_sk").as_str(), "d_date_sk")])?
            .inner_join(&db.customer_address, [(format!("{prefix}_{addr}").as_str(), "ca_address_sk")])?
            .inner_join(item, [(format!("{prefix}_item_sk").as_str(), "i_item_sk")])?
            .filter([
                col("ca_gmt_offset").eq(-5),
                col("d_moy").eq(2),
                col("d_year").eq(2001),
                col("i_item_id").isin_col(colored.col("i_item_id")),
            ])?
            .group_by(["i_item_id"])
            .agg([col(&format!("{prefix}_ext_sales_price")).sum().name("total_sales")])
    };
    let (ss, cs, ws) = (
        total(&db.store_sales, "ss", "addr_sk")?,
        total(&db.catalog_sales, "cs", "bill_addr_sk")?,
        total(&db.web_sales, "ws", "bill_addr_sk")?,
    );
    Ok(ss
        .union(&cs, false)?
        .union(&ws, false)?
        .group_by(["i_item_id"])
        .agg([col("total_sales").sum().name("total_sales")])?
        .order_by([asc("total_sales").nulls_first(), asc("i_item_id").nulls_first()])?
        .limit(100, 0))
}

pub fn ds57(db: &Tpcds) -> Result<Table> {
    let monthly = db
        .item
        .inner_join(&db.catalog_sales, [("i_item_sk", "cs_item_sk")])?
        .inner_join(&db.date_dim, [("cs_sold_date_sk", "d_date_sk")])?
        .inner_join(&db.call_center, [("cs_call_center_sk", "cc_call_center_sk")])?
        .filter([around_1999()])?
        .group_by(["i_category", "i_brand", "cc_name", "d_year", "d_moy"])
        .agg([col("cs_sales_price").sum().name("sum_sales")])?;
    let v2 = beside_neighbours(monthly, &["cc_name"])?;
    let mut keys = vec![asc(col("sum_sales") - col("avg_monthly_sales")).nulls_first()];
    // the second column to the tenth: all but the first, of nine
    keys.extend(all(&v2).into_iter().skip(1).map(asc));
    Ok(v2.order_by(keys)?.limit(100, 0))
}

pub fn ds58(db: &Tpcds) -> Result<Table> {
    let date_dim = &db.date_dim;
    let week = date_dim.filter([col("d_date").eq(date("2000-01-03"))])?;
    let days = date_dim.filter([col("d_week_seq").isin_col(week.col("d_week_seq"))])?;
    let items = |sales: &Table, prefix: &str| -> Result<Table> {
        sales
            .inner_join(&db.item, [(format!("{prefix}_item_sk").as_str(), "i_item_sk")])?
            .inner_join(date_dim, [(format!("{prefix}_sold_date_sk").as_str(), "d_date_sk")])?
            .filter([col("d_date").isin_col(days.col("d_date"))])?
            .group_by([col("i_item_id").name("item_id")])
            .agg([col(&format!("{prefix}_ext_sales_price")).sum().name(&format!("{prefix}_item_rev"))])
    };
    let (ss_items, cs_items, ws_items) =
        (items(&db.store_sales, "ss")?, items(&db.catalog_sales, "cs")?, items(&db.web_sales, "ws")?);
    let near = |a: &str, b: &str| col(a).between(lit(0.9) * col(b), lit(1.1) * col(b));
    let average = || (col("ss_item_rev") + col("cs_item_rev") + col("ws_item_rev")) / 3;
    let dev = |rev: &str| col(rev) / average() * 100;
    Ok(ss_items
        .inner_join(&cs_items, ["item_id"])?
        .inner_join(&ws_items, ["item_id"])?
        .filter([
            near("ss_item_rev", "cs_item_rev"),
            near("ss_item_rev", "ws_item_rev"),
            near("cs_item_rev", "ss_item_rev"),
            near("cs_item_rev", "ws_item_rev"),
            near("ws_item_rev", "ss_item_rev"),
            near("ws_item_rev", "cs_item_rev"),
        ])?
        .select([
            col("item_id"),
            col("ss_item_rev"),
            dev("ss_item_rev").name("ss_dev"),
            col("cs_item_rev"),
            dev("cs_item_rev").name("cs_dev"),
            col("ws_item_rev"),
            dev("ws_item_rev").name("ws_dev"),
            average().name("average"),
        ])?
        .order_by([asc("item_id").nulls_first(), asc("ss_item_rev").nulls_first()])?
        .limit(100, 0))
}

pub fn ds59(db: &Tpcds) -> Result<Table> {
    let abbr = |day: &str| day[..3].to_lowercase();
    let wss = db
        .store_sales
        .inner_join(&db.date_dim, [("ss_sold_date_sk", "d_date_sk")])?
        .group_by(["d_week_seq", "ss_store_sk"])
        .agg(DAYS.map(|day| {
            col("ss_sales_price")
                .sum()
                .filter_where(col("d_day_name").eq(lit(day)))
                .name(&format!("{}_sales", abbr(day)))
        }))?;
    // a year of weeks, every column with `suffix` after its name
    let year = |from: i64, suffix: &str| -> Result<Table> {
        let weeks = wss
            .inner_join(&db.store, [("ss_store_sk", "s_store_sk")])?
            .inner_join(&db.date_dim, ["d_week_seq"])?
            .filter([col("d_month_seq").between(from, from + 11)])?;
        weeks.select(all(&weeks).into_iter().map(|c| {
            let name = format!("{}{suffix}", c.output_name());
            c.name(&name)
        }))
    };
    let (y, x) = (year(1212, "1")?, year(1212 + 12, "2")?);
    let mut columns = vec![col("s_store_name1"), col("s_store_id1"), col("d_week_seq1")];
    columns.extend(DAYS.map(|day| {
        let day = abbr(day);
        (col(&format!("{day}_sales1")) / col(&format!("{day}_sales2"))).name(&format!("{day}_sales_ratio"))
    }));
    Ok(y.inner_join(
        &x,
        [JoinPred::from(("s_store_id1", "s_store_id2")), y.col("d_week_seq1").eq(x.col("d_week_seq2") - 52).into()],
    )?
    .select(columns)?
    // every column that is not a ratio
    .order_by(["s_store_name1", "s_store_id1", "d_week_seq1"].map(|c| asc(c).nulls_first()))?
    .limit(100, 0))
}
