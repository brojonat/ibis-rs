// SPDX-License-Identifier: Apache-2.0
// Adapted from Ibis (https://github.com/ibis-project/ibis), Copyright 2015 Ibis developers.
// Modified for ibis-rs; see NOTICE at the repository root.

//! TPC-DS queries 31 to 46.

use ibis_core::prelude::*;
use ibis_core::{JoinPred, Result, Table};

use super::{DAYS, Query, Tpcds, all, first, n, strs};

pub const QUERIES: [(&str, Query); 16] = [
    ("ds31", ds31),
    ("ds32", ds32),
    ("ds33", ds33),
    ("ds34", ds34),
    ("ds35", ds35),
    ("ds36", ds36),
    ("ds37", ds37),
    ("ds38", ds38),
    ("ds39", ds39),
    ("ds40", ds40),
    ("ds41", ds41),
    ("ds42", ds42),
    ("ds43", ds43),
    ("ds44", ds44),
    ("ds45", ds45),
    ("ds46", ds46),
];

pub fn ds31(db: &Tpcds) -> Result<Table> {
    let (date_dim, customer_address) = (&db.date_dim, &db.customer_address);
    let ss = db
        .store_sales
        .inner_join(date_dim, [("ss_sold_date_sk", "d_date_sk")])?
        .inner_join(customer_address, [("ss_addr_sk", "ca_address_sk")])?
        .group_by(["ca_county", "d_qoy", "d_year"])
        .agg([col("ss_ext_sales_price").sum().name("store_sales")])?;
    let ws = db
        .web_sales
        .inner_join(date_dim, [("ws_sold_date_sk", "d_date_sk")])?
        .inner_join(customer_address, [("ws_bill_addr_sk", "ca_address_sk")])?
        .group_by(["ca_county", "d_qoy", "d_year"])
        .agg([col("ws_ext_sales_price").sum().name("web_sales")])?;
    let quarter = |t: &Table, qoy: i64, sales: &str, name: &str| -> Result<Table> {
        let of_2000 = t.filter([col("d_qoy").eq(qoy), col("d_year").eq(2000)])?;
        match name {
            "ss1_store_sales" => of_2000.select([col("ca_county"), col("d_year"), col(sales).name(name)]),
            _ => of_2000.select([col("ca_county"), col(sales).name(name)]),
        }
    };
    let ss1 = quarter(&ss, 1, "store_sales", "ss1_store_sales")?;
    let ss2 = quarter(&ss, 2, "store_sales", "ss2_store_sales")?;
    let ss3 = quarter(&ss, 3, "store_sales", "ss3_store_sales")?;
    let ws1 = quarter(&ws, 1, "web_sales", "ws1_web_sales")?;
    let ws2 = quarter(&ws, 2, "web_sales", "ws2_web_sales")?;
    let ws3 = quarter(&ws, 3, "web_sales", "ws3_web_sales")?;
    let increase = |from: &str, to: &str| (col(to) * 1.0000) / col(from);
    let growth = |from: &str, to: &str| col(from).gt(0).ifelse(increase(from, to), null(DataType::Float64));
    ss1.inner_join(&ss2, ["ca_county"])?
        .inner_join(&ss3, ["ca_county"])?
        .inner_join(&ws1, ["ca_county"])?
        .inner_join(&ws2, ["ca_county"])?
        .inner_join(&ws3, ["ca_county"])?
        .filter([
            growth("ws1_web_sales", "ws2_web_sales").gt(growth("ss1_store_sales", "ss2_store_sales")),
            growth("ws2_web_sales", "ws3_web_sales").gt(growth("ss2_store_sales", "ss3_store_sales")),
        ])?
        .select([
            col("ca_county"),
            col("d_year"),
            increase("ws1_web_sales", "ws2_web_sales").name("web_q1_q2_increase"),
            increase("ss1_store_sales", "ss2_store_sales").name("store_q1_q2_increase"),
            increase("ws2_web_sales", "ws3_web_sales").name("web_q2_q3_increase"),
            increase("ss2_store_sales", "ss3_store_sales").name("store_q2_q3_increase"),
        ])?
        .order_by(["ca_county"])
}

pub fn ds32(db: &Tpcds) -> Result<Table> {
    let (catalog_sales, date_dim) = (&db.catalog_sales, &db.date_dim);
    let in_range = || col("d_date").between(date("2000-01-27"), date("2000-04-26"));
    let t = catalog_sales
        .inner_join(&db.item.filter([col("i_manufact_id").eq(977)])?, [("cs_item_sk", "i_item_sk")])?
        .inner_join(&date_dim.filter([in_range()])?, [("cs_sold_date_sk", "d_date_sk")])?;
    let others = catalog_sales.view();
    let mean = others
        .filter([others.col("cs_item_sk").eq(t.col("i_item_sk"))])?
        .inner_join(&date_dim.view().filter([in_range()])?, [("cs_sold_date_sk", "d_date_sk")])?
        .col("cs_ext_discount_amt")
        .mean();
    Ok(t.filter([t.col("cs_ext_discount_amt").gt(mean * 1.3)])?
        .aggregate([col("cs_ext_discount_amt").sum().name("excess discount amount")])?
        .limit(100, 0))
}

pub fn ds33(db: &Tpcds) -> Result<Table> {
    let item = &db.item;
    let electronic = item.filter([col("i_category").isin(strs(&["Electronics"]))])?;
    let electronics = || col("i_manufact_id").isin_col(electronic.col("i_manufact_id"));
    let dates = db.date_dim.filter([col("d_year").eq(1998), col("d_moy").eq(5)])?;
    let addresses = db.customer_address.filter([col("ca_gmt_offset").eq(-5)])?;
    let total = |sales: &Table, prefix: &str, addr: &str| -> Result<Table> {
        sales
            .inner_join(&dates, [(format!("{prefix}_sold_date_sk").as_str(), "d_date_sk")])?
            .inner_join(&addresses, [(format!("{prefix}_{addr}").as_str(), "ca_address_sk")])?
            .inner_join(item, [(format!("{prefix}_item_sk").as_str(), "i_item_sk")])?
            .filter([electronics()])?
            .group_by(["i_manufact_id"])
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
        .group_by(["i_manufact_id"])
        .agg([col("total_sales").sum().name("total_sales")])?
        .order_by(["total_sales"])?
        .limit(100, 0))
}

pub fn ds34(db: &Tpcds) -> Result<Table> {
    db.store_sales
        .inner_join(
            &db.date_dim.filter([
                col("d_dom").between(1, 3) | col("d_dom").between(25, 28),
                col("d_year").isin([1999, 1999 + 1, 1999 + 2]),
            ])?,
            [("ss_sold_date_sk", "d_date_sk")],
        )?
        .inner_join(&db.store.filter([col("s_county").eq(lit("Williamson County"))])?, [("ss_store_sk", "s_store_sk")])?
        .inner_join(
            &db.household_demographics.filter([
                col("hd_buy_potential").eq(lit(">10000")) | col("hd_buy_potential").eq(lit("Unknown")),
                col("hd_vehicle_count").gt(0),
                col("hd_vehicle_count")
                    .gt(0)
                    .ifelse((col("hd_dep_count") * 1.0000) / col("hd_vehicle_count"), null(DataType::Float64))
                    .gt(1.2),
            ])?,
            [("ss_hdemo_sk", "hd_demo_sk")],
        )?
        .group_by(["ss_ticket_number", "ss_customer_sk"])
        .agg([count().name("cnt")])?
        .inner_join(&db.customer, [("ss_customer_sk", "c_customer_sk")])?
        .filter([col("cnt").between(15, 20)])?
        .select(["c_last_name", "c_first_name", "c_salutation", "c_preferred_cust_flag", "ss_ticket_number", "cnt"])?
        .order_by([
            asc("c_last_name").nulls_first(),
            asc("c_first_name").nulls_first(),
            asc("c_salutation").nulls_first(),
            desc("c_preferred_cust_flag").nulls_first(),
            asc("ss_ticket_number").nulls_first(),
        ])
}

pub fn ds35(db: &Tpcds) -> Result<Table> {
    let dates = db.date_dim.filter([col("d_year").eq(2002), col("d_qoy").lt(4)])?;
    let t = db
        .customer
        .inner_join(&db.customer_address, [("c_current_addr_sk", "ca_address_sk")])?
        .inner_join(&db.customer_demographics, [("c_current_cdemo_sk", "cd_demo_sk")])?;
    let bought = |sales: &Table, by: &str, sold: &str| -> Result<Expr> {
        let rows =
            sales.filter([t.col("c_customer_sk").eq(sales.col(by))])?.inner_join(&dates, [(sold, "d_date_sk")])?;
        Ok(n(&rows)?.gt(0))
    };
    let of = |i: usize, column: &str| {
        [
            count().name(&format!("cnt{i}")),
            col(column).min().name(&format!("min{i}")),
            col(column).max().name(&format!("max{i}")),
            col(column).mean().name(&format!("avg{i}")),
        ]
    };
    let mut metrics = of(1, "cd_dep_count").to_vec();
    metrics.extend(of(2, "cd_dep_employed_count"));
    metrics.extend(of(3, "cd_dep_college_count"));
    let keys =
        ["ca_state", "cd_gender", "cd_marital_status", "cd_dep_count", "cd_dep_employed_count", "cd_dep_college_count"];
    Ok(t.filter([
        bought(&db.store_sales, "ss_customer_sk", "ss_sold_date_sk")?,
        bought(&db.web_sales, "ws_bill_customer_sk", "ws_sold_date_sk")?
            | bought(&db.catalog_sales, "cs_ship_customer_sk", "cs_sold_date_sk")?,
    ])?
    .group_by(keys)
    .agg(metrics)?
    // before `cnt2`, and before `cnt3`
    .relocate(["cd_dep_employed_count"], "avg1")?
    .relocate(["cd_dep_college_count"], "avg2")?
    .order_by(keys.map(|key| asc(key).nulls_first()))?
    .limit(100, 0))
}

pub fn ds36(db: &Tpcds) -> Result<Table> {
    let gross_margin =
        || ((col("ss_net_profit").sum() * 1.0000) / col("ss_ext_sales_price").sum()).name("gross_margin");
    let no_name = |column: &str| null(DataType::String).name(column);
    let results = db
        .store_sales
        .inner_join(&db.date_dim.filter([col("d_year").eq(2001)])?, [("ss_sold_date_sk", "d_date_sk")])?
        .inner_join(&db.item, [("ss_item_sk", "i_item_sk")])?
        .inner_join(&db.store.filter([col("s_state").eq(lit("TN"))])?, [("ss_store_sk", "s_store_sk")])?
        .group_by(["i_category", "i_class"])
        .agg([
            col("ss_net_profit").sum().name("ss_net_profit"),
            col("ss_ext_sales_price").sum().name("ss_ext_sales_price"),
            gross_margin(),
        ])?
        // (constants among the metrics in Ibis, here and below)
        .mutate([lit(0).name("g_category"), lit(0).name("g_class")])?
        .relocate(["i_category", "i_class"], "gross_margin")?;
    let levels = |category: i64, class: i64, hierarchy: i64| {
        [lit(category).name("t_category"), lit(class).name("t_class"), lit(hierarchy).name("lochierarchy")]
    };
    let by_class = results.select(
        [col("gross_margin"), col("i_category"), col("i_class")].into_iter().chain(levels(0, 0, 0)).collect::<Vec<_>>(),
    )?;
    let by_category = results
        .group_by(["i_category"])
        .agg([gross_margin()])?
        .mutate(std::iter::once(no_name("i_class")).chain(levels(0, 1, 1)).collect::<Vec<_>>())?
        .relocate(["i_category"], "gross_margin")?;
    let overall = results
        .aggregate([gross_margin()])?
        .mutate([no_name("i_category"), no_name("i_class")].into_iter().chain(levels(1, 1, 2)).collect::<Vec<_>>())?;
    let parent = col("t_class").eq(0).ifelse(col("i_category"), null(DataType::String));
    Ok(by_class
        .union(&by_category, true)?
        .union(&overall, true)?
        .mutate([(rank()
            .over(WindowSpec::new().partition_by([col("lochierarchy"), parent]).order_by([asc("gross_margin")]))
            + 1) // add one because ibis is 0-indexed
        .name("rank_within_parent")])?
        // `lochierarchy` before the rank, and without the two `t_` columns
        .select(["gross_margin", "i_category", "i_class", "lochierarchy", "rank_within_parent"])?
        .order_by([
            desc("lochierarchy").nulls_first(),
            asc(col("lochierarchy").eq(0).ifelse(col("i_category"), null(DataType::String))).nulls_first(),
            asc("rank_within_parent").nulls_first(),
        ])?
        .limit(100, 0))
}

pub fn ds37(db: &Tpcds) -> Result<Table> {
    Ok(db
        .item
        .inner_join(&db.inventory, [("i_item_sk", "inv_item_sk")])?
        .inner_join(&db.date_dim, [("inv_date_sk", "d_date_sk")])?
        .inner_join(&db.catalog_sales, [("i_item_sk", "cs_item_sk")])?
        .filter([
            col("i_current_price").between(68, 68 + 30),
            col("i_manufact_id").isin([677, 940, 694, 808]),
            col("inv_quantity_on_hand").between(100, 500),
            col("d_date").between(date("2000-02-01"), date("2000-04-01")),
        ])?
        .group_by(["i_item_id", "i_item_desc", "i_current_price"])
        .agg(Vec::<Expr>::new())?
        .order_by(["i_item_id"])?
        .limit(100, 0))
}

pub fn ds38(db: &Tpcds) -> Result<Table> {
    let dates = db.date_dim.filter([col("d_month_seq").between(1200, 1200 + 11)])?;
    let buyers = |sales: &Table, sold: &str, by: &str| -> Result<Table> {
        Ok(sales
            .inner_join(&dates, [(sold, "d_date_sk")])?
            .inner_join(&db.customer, [(by, "c_customer_sk")])?
            .select(["c_last_name", "c_first_name", "d_date"])?
            .distinct())
    };
    Ok(buyers(&db.store_sales, "ss_sold_date_sk", "ss_customer_sk")?
        .intersect(&buyers(&db.catalog_sales, "cs_sold_date_sk", "cs_bill_customer_sk")?, true)?
        .intersect(&buyers(&db.web_sales, "ws_sold_date_sk", "ws_bill_customer_sk")?, true)?
        .aggregate([count().name("cnt")])?
        .limit(100, 0))
}

pub fn ds39(db: &Tpcds) -> Result<Table> {
    let inv = db
        .inventory
        .inner_join(&db.item, [("inv_item_sk", "i_item_sk")])?
        .inner_join(&db.warehouse, [("inv_warehouse_sk", "w_warehouse_sk")])?
        .inner_join(&db.date_dim.filter([col("d_year").eq(2001)])?, [("inv_date_sk", "d_date_sk")])?
        .group_by(["w_warehouse_name", "w_warehouse_sk", "i_item_sk", "d_moy"])
        .agg([
            (col("inv_quantity_on_hand").std() * 1.0000).name("stdev"),
            col("inv_quantity_on_hand").mean().name("mean"),
        ])?
        .filter([col("mean").eq(0).ifelse(0, col("stdev") / col("mean")).gt(1)])?
        .mutate([(col("stdev") / col("mean").nullif(0)).name("cov")])?;
    let inv1 = inv.filter([col("d_moy").eq(1)])?;
    let inv2 = inv.filter([col("d_moy").eq(1 + 1)])?;
    inv1.inner_join(&inv2, ["i_item_sk", "w_warehouse_sk"])?
        .select([
            inv1.col("w_warehouse_sk").name("wsk1"),
            inv1.col("i_item_sk").name("isk1"),
            inv1.col("d_moy").name("dmoy1"),
            inv1.col("mean").name("mean1"),
            inv1.col("cov").name("cov1"),
            inv2.col("w_warehouse_sk").name("w_warehouse_sk"),
            inv2.col("i_item_sk").name("i_item_sk"),
            inv2.col("d_moy").name("d_moy"),
            inv2.col("mean").name("mean"),
            inv2.col("cov").name("cov"),
        ])?
        .order_by(["wsk1", "isk1", "dmoy1", "mean1", "cov1", "d_moy", "mean", "cov"].map(|c| asc(c).nulls_first()))
}

pub fn ds40(db: &Tpcds) -> Result<Table> {
    let paid = || col("cs_sales_price") - col("cr_refunded_cash").fill_null(0);
    Ok(db
        .catalog_sales
        .left_join(&db.catalog_returns, [("cs_order_number", "cr_order_number"), ("cs_item_sk", "cr_item_sk")])?
        .inner_join(&db.warehouse, [("cs_warehouse_sk", "w_warehouse_sk")])?
        .inner_join(&db.item.filter([col("i_current_price").between(0.99, 1.49)])?, [("cs_item_sk", "i_item_sk")])?
        .inner_join(
            &db.date_dim.filter([col("d_date").between(date("2000-02-10"), date("2000-04-10"))])?,
            [("cs_sold_date_sk", "d_date_sk")],
        )?
        .group_by(["w_state", "i_item_id"])
        .agg([
            col("d_date").lt(date("2000-03-11")).ifelse(paid(), 0).sum().name("sales_before"),
            col("d_date").ge(date("2000-03-11")).ifelse(paid(), 0).sum().name("sales_after"),
        ])?
        .order_by(["w_state", "i_item_id"])?
        .limit(100, 0))
}

pub fn ds41(db: &Tpcds) -> Result<Table> {
    let (i1, s) = (db.item.view(), &db.item);
    let kind = |category: &str, colors: [&str; 2], units: [&str; 2], sizes: [&str; 2]| {
        s.col("i_category").eq(lit(category))
            & s.col("i_color").isin(strs(&colors))
            & s.col("i_units").isin(strs(&units))
            & s.col("i_size").isin(strs(&sizes))
    };
    let same_manufact = || i1.col("i_manufact").eq(s.col("i_manufact"));
    let found = s.filter([(same_manufact()
        & (kind("Women", ["powder", "khaki"], ["Ounce", "Oz"], ["medium", "extra large"])
            | kind("Women", ["brown", "honeydew"], ["Bunch", "Ton"], ["N/A", "small"])
            | kind("Men", ["floral", "deep"], ["N/A", "Dozen"], ["petite", "petite"])
            | kind("Men", ["light", "cornflower"], ["Box", "Pound"], ["medium", "extra large"])))
        | (same_manufact()
            & (kind("Women", ["midnight", "snow"], ["Pallet", "Gross"], ["medium", "extra large"])
                | kind("Women", ["cyan", "papaya"], ["Cup", "Dram"], ["N/A", "small"])
                | kind("Men", ["orange", "frosted"], ["Each", "Tbl"], ["petite", "petite"])
                | kind("Men", ["forest", "ghost"], ["Lb", "Bundle"], ["medium", "extra large"])))])?;
    let names = i1
        .filter([col("i_manufact_id").between(738, 738 + 40), n(&found)?.gt(0)])?
        .select(["i_product_name"])?
        .distinct();
    Ok(names.order_by(all(&names))?.limit(100, 0))
}

pub fn ds42(db: &Tpcds) -> Result<Table> {
    Ok(db
        .date_dim
        .filter([col("d_moy").eq(11), col("d_year").eq(2000)])?
        .inner_join(&db.store_sales, [("d_date_sk", "ss_sold_date_sk")])?
        .inner_join(&db.item.filter([col("i_manager_id").eq(1)])?, [("ss_item_sk", "i_item_sk")])?
        .group_by(["d_year", "i_category_id", "i_category"])
        .agg([col("ss_ext_sales_price").sum().name("total_sales")])?
        .order_by([desc("total_sales"), asc("d_year"), asc("i_category_id"), asc("i_category")])?
        .limit(100, 0))
}

pub fn ds43(db: &Tpcds) -> Result<Table> {
    let sales = db
        .date_dim
        .filter([col("d_year").eq(2000)])?
        .inner_join(&db.store_sales, [("d_date_sk", "ss_sold_date_sk")])?
        .inner_join(&db.store.filter([col("s_gmt_offset").eq(-5)])?, [("ss_store_sk", "s_store_sk")])?
        .group_by(["s_store_name", "s_store_id"])
        .agg(DAYS.map(|day| {
            let name = format!("{}_sales", day[..3].to_lowercase());
            col("ss_sales_price").sum().filter_where(col("d_day_name").eq(lit(day))).name(&name)
        }))?;
    Ok(sales.order_by(all(&sales))?.limit(100, 0))
}

pub fn ds44(db: &Tpcds) -> Result<Table> {
    let (store_sales, item) = (&db.store_sales, &db.item);
    let no_address = store_sales
        .filter([col("ss_store_sk").eq(4), col("ss_addr_sk").isnull()])?
        .group_by(["ss_store_sk"])
        .agg([col("ss_net_profit").mean().name("mean")])?
        .drop(&["ss_store_sk"])?
        .as_scalar()?;
    let base = store_sales
        .filter([col("ss_store_sk").eq(4)])?
        .group_by([col("ss_item_sk").name("item_sk")])
        .having([col("ss_net_profit").mean().gt(lit(0.9) * no_address)])
        .agg([col("ss_net_profit").mean().name("rank_col")])?;
    let top = |order: ibis_core::SortKey| {
        base.select([col("item_sk"), (rank().over(WindowSpec::new().order_by([order])) + 1).name("rnk")])?
            .filter([col("rnk").lt(11)])
    };
    let (ascending, descending) = (top(asc("rank_col"))?, top(desc("rank_col"))?);
    let (i1, i2) = (item, item.view());
    Ok(ascending
        .inner_join(&descending, ["rnk"])?
        .inner_join(i1, [ascending.col("item_sk").eq(i1.col("i_item_sk"))])?
        .inner_join(&i2, [descending.col("item_sk").eq(i2.col("i_item_sk"))])?
        .select([
            ascending.col("rnk"),
            i1.col("i_product_name").name("best_performing"),
            i2.col("i_product_name").name("worst_performing"),
        ])?
        .order_by(["rnk"])?
        .limit(100, 0))
}

pub fn ds45(db: &Tpcds) -> Result<Table> {
    let item = &db.item;
    let zips = ["85669", "86197", "88274", "83405", "86475", "85392", "85460", "80348", "81792"];
    let primes = item.view().filter([col("i_item_sk").isin([2, 3, 5, 7, 11, 13, 17, 19, 23, 29])])?;
    Ok(db
        .web_sales
        .inner_join(&db.customer, [("ws_bill_customer_sk", "c_customer_sk")])?
        .inner_join(&db.customer_address, [("c_current_addr_sk", "ca_address_sk")])?
        .inner_join(item, [("ws_item_sk", "i_item_sk")])?
        .inner_join(&db.date_dim, [("ws_sold_date_sk", "d_date_sk")])?
        .filter([
            first(col("ca_zip"), 5).isin(strs(&zips)) | col("i_item_id").isin_col(primes.col("i_item_id")),
            col("d_qoy").eq(2),
            col("d_year").eq(2001),
        ])?
        .group_by(["ca_zip", "ca_city"])
        .agg([col("ws_sales_price").sum().name("total_web_sales")])?
        .order_by(["ca_zip", "ca_city"])?
        .limit(100, 0))
}

pub fn ds46(db: &Tpcds) -> Result<Table> {
    let current_addr = db.customer_address.view();
    Ok(db
        .store_sales
        .inner_join(
            &db.date_dim.filter([col("d_dow").isin([6, 0]), col("d_year").isin([1999, 1999 + 1, 1999 + 2])])?,
            [("ss_sold_date_sk", "d_date_sk")],
        )?
        .inner_join(
            &db.store.filter([col("s_city").isin(strs(&["Fairview", "Midway"]))])?,
            [("ss_store_sk", "s_store_sk")],
        )?
        .inner_join(
            &db.household_demographics.filter([col("hd_dep_count").eq(4) | col("hd_vehicle_count").eq(3)])?,
            [("ss_hdemo_sk", "hd_demo_sk")],
        )?
        .inner_join(&db.customer_address, [("ss_addr_sk", "ca_address_sk")])?
        .group_by([
            col("ss_ticket_number"),
            col("ss_customer_sk"),
            col("ss_addr_sk"),
            col("ca_city").name("bought_city"),
        ])
        .agg([col("ss_coupon_amt").sum().name("amt"), col("ss_net_profit").sum().name("profit")])?
        .drop(&["ss_addr_sk"])?
        .inner_join(&db.customer, [("ss_customer_sk", "c_customer_sk")])?
        .inner_join(
            &current_addr,
            [
                JoinPred::from(("c_current_addr_sk", "ca_address_sk")),
                current_addr.col("ca_city").ne(col("bought_city")).into(),
            ],
        )?
        .select(["c_last_name", "c_first_name", "ca_city", "bought_city", "ss_ticket_number", "amt", "profit"])?
        // every column but `amt` and `profit`
        .order_by(
            ["c_last_name", "c_first_name", "ca_city", "bought_city", "ss_ticket_number"].map(|c| asc(c).nulls_first()),
        )?
        .limit(100, 0))
}
