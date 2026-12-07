// SPDX-License-Identifier: Apache-2.0
// Adapted from Ibis (https://github.com/ibis-project/ibis), Copyright 2015 Ibis developers.
// Modified for ibis-rs; see NOTICE at the repository root.

//! The nine TPC-DS queries that total their groups with `ROLLUP`, which
//! Ibis's test file leaves unwritten (`raise NotImplementedError()`). They
//! are written from the SQL Ibis compares its queries with
//! (ibis/backends/tests/tpc/queries/duckdb/ds/NN.sql), in the shape of the
//! SQL. Two things are SQL's and not Ibis's here: `rank()` counts from 1
//! (so `+ 1`), and the mean of a decimal is a float.

use ibis_core::prelude::*;
use ibis_core::{Result, Table};

use super::{Query, Tpcds, nulls_first, strs};

pub const QUERIES: [(&str, Query); 9] = [
    ("ds05", ds05),
    ("ds14", ds14),
    ("ds18", ds18),
    ("ds22", ds22),
    ("ds67", ds67),
    ("ds70", ds70),
    ("ds77", ds77),
    ("ds80", ds80),
    ("ds86", ds86),
];

/// `x` where it is not NULL, and 0 where it is.
fn or_zero(x: Expr) -> Expr {
    coalesce([x, lit(0)])
}

/// The three channels of queries 5, 77 and 80 one under the other, and
/// their totals by channel and overall.
fn by_channel(channels: [Table; 3]) -> Result<Table> {
    let [store, catalog, web] = channels;
    store.union(&catalog, false)?.union(&web, false)?.rollup(["channel", "id"]).agg([
        col("sales").sum().name("sales"),
        col("returns_").sum().name("returns_"),
        col("profit").sum().name("profit"),
    ])
}

pub fn ds05(db: &Tpcds) -> Result<Table> {
    let zero = || lit(0).cast(DataType::Decimal { precision: 7, scale: 2 });
    let in_range = || col("d_date").between(date("2000-08-23"), date("2000-09-06"));
    // sales and returns as rows of one shape: (place, date, sales_price, profit, return_amt, net_loss)
    let sold = |t: &Table, place: &str, date: &str, price: &str, profit: &str| {
        t.select([
            col(place).name("place_sk"),
            col(date).name("date_sk"),
            col(price).name("sales_price"),
            col(profit).name("profit"),
            zero().name("return_amt"),
            zero().name("net_loss"),
        ])
    };
    let returned = |t: &Table, place: &str, date: &str, amount: &str, loss: &str| {
        t.select([
            col(place).name("place_sk"),
            col(date).name("date_sk"),
            zero().name("sales_price"),
            zero().name("profit"),
            col(amount).name("return_amt"),
            col(loss).name("net_loss"),
        ])
    };
    let channel = |name: &str, prefix: &str, rows: Table, place: &Table, place_sk: &str, id: &str| -> Result<Table> {
        rows.inner_join(&db.date_dim, [("date_sk", "d_date_sk")])?
            .inner_join(place, [("place_sk", place_sk)])?
            .filter([in_range()])?
            .group_by([id])
            .agg([
                col("sales_price").sum().name("sales"),
                col("profit").sum().name("profit"),
                col("return_amt").sum().name("returns_"),
                col("net_loss").sum().name("profit_loss"),
            ])?
            .select([
                lit(name).name("channel"),
                lit(prefix).concat([col(id)]).name("id"),
                col("sales"),
                col("returns_"),
                (col("profit") - col("profit_loss")).name("profit"),
            ])
    };
    let store = sold(&db.store_sales, "ss_store_sk", "ss_sold_date_sk", "ss_ext_sales_price", "ss_net_profit")?.union(
        &returned(&db.store_returns, "sr_store_sk", "sr_returned_date_sk", "sr_return_amt", "sr_net_loss")?,
        false,
    )?;
    let catalog =
        sold(&db.catalog_sales, "cs_catalog_page_sk", "cs_sold_date_sk", "cs_ext_sales_price", "cs_net_profit")?
            .union(
                &returned(
                    &db.catalog_returns,
                    "cr_catalog_page_sk",
                    "cr_returned_date_sk",
                    "cr_return_amount",
                    "cr_net_loss",
                )?,
                false,
            )?;
    let web_returned = db
        .web_returns
        .left_join(&db.web_sales, [("wr_item_sk", "ws_item_sk"), ("wr_order_number", "ws_order_number")])?;
    let web = sold(&db.web_sales, "ws_web_site_sk", "ws_sold_date_sk", "ws_ext_sales_price", "ws_net_profit")?.union(
        &returned(&web_returned, "ws_web_site_sk", "wr_returned_date_sk", "wr_return_amt", "wr_net_loss")?,
        false,
    )?;
    Ok(by_channel([
        channel("store channel", "store", store, &db.store, "s_store_sk", "s_store_id")?,
        channel(
            "catalog channel",
            "catalog_page",
            catalog,
            &db.catalog_page,
            "cp_catalog_page_sk",
            "cp_catalog_page_id",
        )?,
        channel("web channel", "web_site", web, &db.web_site, "web_site_sk", "web_site_id")?,
    ])?
    .order_by([asc("channel").nulls_first(), asc("id").nulls_first()])?
    .limit(100, 0))
}

pub fn ds14(db: &Tpcds) -> Result<Table> {
    let (item, date_dim) = (&db.item, &db.date_dim);
    let years = || col("d_year").between(1999, 1999 + 2);
    let sales = [(&db.store_sales, "ss"), (&db.catalog_sales, "cs"), (&db.web_sales, "ws")];
    // the brands, classes and categories sold in all three channels
    let sold = |(t, prefix): (&Table, &str)| -> Result<Table> {
        t.inner_join(item, [(format!("{prefix}_item_sk").as_str(), "i_item_sk")])?
            .inner_join(date_dim, [(format!("{prefix}_sold_date_sk").as_str(), "d_date_sk")])?
            .filter([years()])?
            .select([
                col("i_brand_id").name("brand_id"),
                col("i_class_id").name("class_id"),
                col("i_category_id").name("category_id"),
            ])
    };
    let sq1 = sold(sales[0])?.intersect(&sold(sales[1])?, true)?.intersect(&sold(sales[2])?, true)?;
    let cross_items = item
        .inner_join(
            &sq1,
            [
                col("i_brand_id").eq(sq1.col("brand_id")),
                col("i_class_id").eq(sq1.col("class_id")),
                col("i_category_id").eq(sq1.col("category_id")),
            ],
        )?
        .select([col("i_item_sk").name("ss_item_sk")])?;
    let listed = |(t, prefix): (&Table, &str)| -> Result<Table> {
        t.inner_join(date_dim, [(format!("{prefix}_sold_date_sk").as_str(), "d_date_sk")])?.filter([years()])?.select([
            col(&format!("{prefix}_quantity")).name("quantity"),
            col(&format!("{prefix}_list_price")).name("list_price"),
        ])
    };
    let average_sales = listed(sales[0])?
        .union(&listed(sales[1])?, false)?
        .union(&listed(sales[2])?, false)?
        .aggregate([(col("quantity") * col("list_price")).mean().cast(DataType::Float64).name("average_sales")])?
        .as_scalar()?;
    let channel = |name: &str, (t, prefix): (&Table, &str)| -> Result<Table> {
        let item_sk = format!("{prefix}_item_sk");
        let listed = || (col(&format!("{prefix}_quantity")) * col(&format!("{prefix}_list_price"))).sum();
        t.inner_join(item, [(item_sk.as_str(), "i_item_sk")])?
            .inner_join(date_dim, [(format!("{prefix}_sold_date_sk").as_str(), "d_date_sk")])?
            .filter([
                col(&item_sk).isin_col(cross_items.col("ss_item_sk")),
                col("d_year").eq(1999 + 2),
                col("d_moy").eq(11),
            ])?
            .group_by(["i_brand_id", "i_class_id", "i_category_id"])
            .having([listed().gt(average_sales.clone())])
            .agg([listed().name("sales"), count().name("number_sales")])?
            .mutate([lit(name).name("channel")])
    };
    let keys = ["channel", "i_brand_id", "i_class_id", "i_category_id"];
    Ok(channel("store", sales[0])?
        .union(&channel("catalog", sales[1])?, false)?
        .union(&channel("web", sales[2])?, false)?
        .rollup(keys)
        .agg([col("sales").sum().name("sum_sales"), col("number_sales").sum().name("sum_number_sales")])?
        .order_by(keys.map(|key| asc(key).nulls_first()))?
        .limit(100, 0))
}

pub fn ds18(db: &Tpcds) -> Result<Table> {
    let (cd1, cd2) = (&db.customer_demographics, db.customer_demographics.view());
    // SQL's `avg(cast(x AS decimal(12, 2)))`, which is a float
    let avg = |x: Expr, name: &str| {
        x.cast(DataType::Decimal { precision: 12, scale: 2 }).mean().cast(DataType::Float64).name(name)
    };
    Ok(db
        .catalog_sales
        .inner_join(&db.date_dim, [("cs_sold_date_sk", "d_date_sk")])?
        .inner_join(&db.item, [("cs_item_sk", "i_item_sk")])?
        .inner_join(cd1, [("cs_bill_cdemo_sk", "cd_demo_sk")])?
        .inner_join(&db.customer, [("cs_bill_customer_sk", "c_customer_sk")])?
        .inner_join(&cd2, [("c_current_cdemo_sk", "cd_demo_sk")])?
        .inner_join(&db.customer_address, [("c_current_addr_sk", "ca_address_sk")])?
        .filter([
            cd1.col("cd_gender").eq(lit("F")),
            cd1.col("cd_education_status").eq(lit("Unknown")),
            col("c_birth_month").isin([1, 6, 8, 9, 12, 2]),
            col("d_year").eq(1998),
            col("ca_state").isin(strs(&["MS", "IN", "ND", "OK", "NM", "VA", "MS"])),
        ])?
        .rollup(["i_item_id", "ca_country", "ca_state", "ca_county"])
        .agg([
            avg(col("cs_quantity"), "agg1"),
            avg(col("cs_list_price"), "agg2"),
            avg(col("cs_coupon_amt"), "agg3"),
            avg(col("cs_sales_price"), "agg4"),
            avg(col("cs_net_profit"), "agg5"),
            avg(col("c_birth_year"), "agg6"),
            avg(cd1.col("cd_dep_count"), "agg7"),
        ])?
        .order_by(["ca_country", "ca_state", "ca_county", "i_item_id"].map(|key| asc(key).nulls_first()))?
        .limit(100, 0))
}

pub fn ds22(db: &Tpcds) -> Result<Table> {
    let keys = ["i_product_name", "i_brand", "i_class", "i_category"];
    Ok(db
        .inventory
        .inner_join(&db.date_dim, [("inv_date_sk", "d_date_sk")])?
        .inner_join(&db.item, [("inv_item_sk", "i_item_sk")])?
        .filter([col("d_month_seq").between(1200, 1200 + 11)])?
        .rollup(keys)
        .agg([col("inv_quantity_on_hand").mean().name("qoh")])?
        .order_by(std::iter::once("qoh").chain(keys).map(|key| asc(key).nulls_first()).collect::<Vec<_>>())?
        .limit(100, 0))
}

pub fn ds67(db: &Tpcds) -> Result<Table> {
    let dw1 = db
        .store_sales
        .inner_join(&db.date_dim, [("ss_sold_date_sk", "d_date_sk")])?
        .inner_join(&db.store, [("ss_store_sk", "s_store_sk")])?
        .inner_join(&db.item, [("ss_item_sk", "i_item_sk")])?
        .filter([col("d_month_seq").between(1200, 1200 + 11)])?
        .rollup(["i_category", "i_class", "i_brand", "i_product_name", "d_year", "d_qoy", "d_moy", "s_store_id"])
        .agg([or_zero(col("ss_sales_price") * col("ss_quantity")).sum().name("sumsales")])?;
    let by_category = WindowSpec::new().partition_by(["i_category"]).order_by([desc("sumsales")]);
    let dw2 = dw1.mutate([(rank().over(by_category) + 1).name("rk")])?.filter([col("rk").le(100)])?;
    Ok(nulls_first(&dw2)?.limit(100, 0))
}

/// Queries 70 and 86: totals by an outer and an inner key, each ranked
/// among the totals of its level under the same outer key.
fn ranked_in_hierarchy(sales: &Table, outer: &str, inner: &str, total: Expr) -> Result<Table> {
    let totals = sales.rollup([outer, inner]).agg([
        total.name("total_sum"),
        grouping(outer).name("ibis_outer"),
        grouping(inner).name("ibis_inner"),
    ])?;
    let no_name = || null(DataType::String);
    let parent = col("ibis_inner").eq(0).ifelse(col(outer), no_name());
    totals
        .mutate([(col("ibis_outer") + col("ibis_inner")).name("lochierarchy")])?
        .mutate([(rank()
            .over(WindowSpec::new().partition_by([col("lochierarchy"), parent]).order_by([desc("total_sum")]))
            + 1)
        .name("rank_within_parent")])?
        .select(["total_sum", outer, inner, "lochierarchy", "rank_within_parent"])
}

pub fn ds70(db: &Tpcds) -> Result<Table> {
    let in_year = || col("d_month_seq").between(1200, 1200 + 11);
    let profit = || col("ss_net_profit").sum();
    let sales = db
        .store_sales
        .inner_join(&db.date_dim, [("ss_sold_date_sk", "d_date_sk")])?
        .inner_join(&db.store, [("ss_store_sk", "s_store_sk")])?;
    let tmp1 =
        db.store_sales
            .inner_join(&db.store, [("ss_store_sk", "s_store_sk")])?
            .inner_join(&db.date_dim, [("ss_sold_date_sk", "d_date_sk")])?
            .filter([in_year()])?
            .group_by(["s_state"])
            .agg([profit().name("profit")])?
            .mutate([(rank().over(WindowSpec::new().partition_by(["s_state"]).order_by([desc("profit")])) + 1)
                .name("ranking")])?
            .filter([col("ranking").le(5)])?;
    let sales = sales.filter([in_year(), col("s_state").isin_col(tmp1.col("s_state"))])?;
    let state = col("lochierarchy").eq(0).ifelse(col("s_state"), null(DataType::String));
    Ok(ranked_in_hierarchy(&sales, "s_state", "s_county", profit())?
        .order_by([desc("lochierarchy"), asc(state), asc("rank_within_parent")])?
        .limit(100, 0))
}

pub fn ds77(db: &Tpcds) -> Result<Table> {
    let in_range = || col("d_date").between(date("2000-08-23"), date("2000-09-22"));
    // a table's rows of the month by `key`, with the two sums the SQL names
    let by = |t: &Table, date: &str, place: Option<(&Table, &str, &str)>, key: &str, sums: [(&str, &str); 2]| {
        let mut rows = t.inner_join(&db.date_dim, [(date, "d_date_sk")])?;
        if let Some((place, mine, theirs)) = place {
            rows = rows.inner_join(place, [(mine, theirs)])?;
        }
        rows.filter([in_range()])?.group_by([key]).agg(sums.map(|(column, name)| col(column).sum().name(name)))
    };
    let (store, web_page) =
        (Some((&db.store, "ss_store_sk", "s_store_sk")), Some((&db.web_page, "ws_web_page_sk", "wp_web_page_sk")));
    let ss = by(
        &db.store_sales,
        "ss_sold_date_sk",
        store,
        "s_store_sk",
        [("ss_ext_sales_price", "sales"), ("ss_net_profit", "profit")],
    )?;
    let sr = by(
        &db.store_returns,
        "sr_returned_date_sk",
        Some((&db.store, "sr_store_sk", "s_store_sk")),
        "s_store_sk",
        [("sr_return_amt", "returns_"), ("sr_net_loss", "profit_loss")],
    )?;
    let cs = by(
        &db.catalog_sales,
        "cs_sold_date_sk",
        None,
        "cs_call_center_sk",
        [("cs_ext_sales_price", "sales"), ("cs_net_profit", "profit")],
    )?;
    let cr = by(
        &db.catalog_returns,
        "cr_returned_date_sk",
        None,
        "cr_call_center_sk",
        [("cr_return_amount", "returns_"), ("cr_net_loss", "profit_loss")],
    )?;
    let ws = by(
        &db.web_sales,
        "ws_sold_date_sk",
        web_page,
        "wp_web_page_sk",
        [("ws_ext_sales_price", "sales"), ("ws_net_profit", "profit")],
    )?;
    let wr = by(
        &db.web_returns,
        "wr_returned_date_sk",
        Some((&db.web_page, "wr_web_page_sk", "wp_web_page_sk")),
        "wp_web_page_sk",
        [("wr_return_amt", "returns_"), ("wr_net_loss", "profit_loss")],
    )?;
    // sales beside the returns of the same place, where there were any
    let with_returns = |name: &str, sales: &Table, returns: &Table, key: &str| {
        sales.left_join(returns, [sales.col(key).eq(returns.col(key))])?.select([
            lit(name).name("channel"),
            sales.col(key).name("id"),
            col("sales"),
            or_zero(col("returns_")).name("returns_"),
            (col("profit") - or_zero(col("profit_loss"))).name("profit"),
        ])
    };
    let catalog = cs.cross_join(&cr)?.select([
        lit("catalog channel").name("channel"),
        col("cs_call_center_sk").name("id"),
        col("sales"),
        col("returns_"),
        (col("profit") - col("profit_loss")).name("profit"),
    ])?;
    Ok(by_channel([
        with_returns("store channel", &ss, &sr, "s_store_sk")?,
        catalog,
        with_returns("web channel", &ws, &wr, "wp_web_page_sk")?,
    ])?
    .order_by([asc("channel").nulls_first(), asc("id").nulls_first(), desc("returns_")])?
    .limit(100, 0))
}

pub fn ds80(db: &Tpcds) -> Result<Table> {
    struct Channel<'a> {
        name: &'a str,
        prefix: &'a str,
        sales: &'a Table,
        returns: &'a Table,
        /// the prefixes of the two tables' columns, and the key they share besides the item
        columns: (&'a str, &'a str, &'a str),
        place: (&'a Table, &'a str, &'a str, &'a str),
        returned: &'a str,
    }
    let channel = |c: Channel| -> Result<Table> {
        let (s, r, number) = c.columns;
        let (place, place_fk, place_sk, id) = c.place;
        let (sold, back) = (|column: &str| format!("{s}_{column}"), |column: &str| format!("{r}_{column}"));
        c.sales
            .left_join(
                c.returns,
                [(sold("item_sk").as_str(), back("item_sk").as_str()), (sold(number).as_str(), back(number).as_str())],
            )?
            .inner_join(&db.date_dim, [(sold("sold_date_sk").as_str(), "d_date_sk")])?
            .inner_join(place, [(sold(place_fk).as_str(), place_sk)])?
            .inner_join(&db.item, [(sold("item_sk").as_str(), "i_item_sk")])?
            .inner_join(&db.promotion, [(sold("promo_sk").as_str(), "p_promo_sk")])?
            .filter([
                col("d_date").between(date("2000-08-23"), date("2000-09-22")),
                col("i_current_price").gt(50),
                col("p_channel_tv").eq(lit("N")),
            ])?
            .group_by([id])
            .agg([
                col(&sold("ext_sales_price")).sum().name("sales"),
                or_zero(col(&back(c.returned))).sum().name("returns_"),
                (col(&sold("net_profit")) - or_zero(col(&back("net_loss")))).sum().name("profit"),
            ])?
            .select([
                lit(c.name).name("channel"),
                lit(c.prefix).concat([col(id)]).name("id"),
                col("sales"),
                col("returns_"),
                col("profit"),
            ])
    };
    Ok(by_channel([
        channel(Channel {
            name: "store channel",
            prefix: "store",
            sales: &db.store_sales,
            returns: &db.store_returns,
            columns: ("ss", "sr", "ticket_number"),
            place: (&db.store, "store_sk", "s_store_sk", "s_store_id"),
            returned: "return_amt",
        })?,
        channel(Channel {
            name: "catalog channel",
            prefix: "catalog_page",
            sales: &db.catalog_sales,
            returns: &db.catalog_returns,
            columns: ("cs", "cr", "order_number"),
            place: (&db.catalog_page, "catalog_page_sk", "cp_catalog_page_sk", "cp_catalog_page_id"),
            returned: "return_amount",
        })?,
        channel(Channel {
            name: "web channel",
            prefix: "web_site",
            sales: &db.web_sales,
            returns: &db.web_returns,
            columns: ("ws", "wr", "order_number"),
            place: (&db.web_site, "web_site_sk", "web_site_sk", "web_site_id"),
            returned: "return_amt",
        })?,
    ])?
    .order_by([asc("channel").nulls_first(), asc("id").nulls_first()])?
    .limit(100, 0))
}

pub fn ds86(db: &Tpcds) -> Result<Table> {
    let sales = db
        .web_sales
        .inner_join(&db.date_dim, [("ws_sold_date_sk", "d_date_sk")])?
        .inner_join(&db.item, [("ws_item_sk", "i_item_sk")])?
        .filter([col("d_month_seq").between(1200, 1200 + 11)])?;
    let category = col("lochierarchy").eq(0).ifelse(col("i_category"), null(DataType::String));
    Ok(ranked_in_hierarchy(&sales, "i_category", "i_class", col("ws_net_paid").sum())?
        .order_by([
            desc("lochierarchy").nulls_first(),
            asc(category).nulls_first(),
            asc("rank_within_parent").nulls_first(),
        ])?
        .limit(100, 0))
}
