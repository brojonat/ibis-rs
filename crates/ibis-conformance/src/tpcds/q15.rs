// SPDX-License-Identifier: Apache-2.0
// Adapted from Ibis (https://github.com/ibis-project/ibis), Copyright 2015 Ibis developers.
// Modified for ibis-rs; see NOTICE at the repository root.

//! TPC-DS queries 15 to 30.

use ibis_core::prelude::*;
use ibis_core::{JoinPred, Result, Table};

use super::{Query, Tpcds, first, n, nulls_first, strs, without};

pub const QUERIES: [(&str, Query); 14] = [
    ("ds15", ds15),
    ("ds16", ds16),
    ("ds17", ds17),
    ("ds19", ds19),
    ("ds20", ds20),
    ("ds21", ds21),
    ("ds23", ds23),
    ("ds24", ds24),
    ("ds25", ds25),
    ("ds26", ds26),
    ("ds27", ds27),
    ("ds28", ds28),
    ("ds29", ds29),
    ("ds30", ds30),
];

pub fn ds15(db: &Tpcds) -> Result<Table> {
    let zips = ["85669", "86197", "88274", "83405", "86475", "85392", "85460", "80348", "81792"];
    Ok(db
        .catalog_sales
        .inner_join(&db.customer, [("cs_bill_customer_sk", "c_customer_sk")])?
        .inner_join(&db.customer_address, [("c_current_addr_sk", "ca_address_sk")])?
        .inner_join(&db.date_dim, [("cs_sold_date_sk", "d_date_sk")])?
        .filter([
            first(col("ca_zip"), 5).isin(strs(&zips))
                | col("ca_state").isin(strs(&["CA", "WA", "GA"]))
                | col("cs_sales_price").gt(500),
            col("d_qoy").eq(2),
            col("d_year").eq(2001),
        ])?
        .group_by(["ca_zip"])
        .agg([col("cs_sales_price").sum().name("total_sales_price")])?
        .order_by([asc("ca_zip").nulls_first()])?
        .limit(100, 0))
}

pub fn ds16(db: &Tpcds) -> Result<Table> {
    let (catalog_sales, catalog_returns) = (&db.catalog_sales, &db.catalog_returns);
    let t = catalog_sales
        .inner_join(&db.date_dim, [("cs_ship_date_sk", "d_date_sk")])?
        .inner_join(&db.customer_address, [("cs_ship_addr_sk", "ca_address_sk")])?
        .inner_join(&db.call_center, [("cs_call_center_sk", "cc_call_center_sk")])?;
    let others = catalog_sales.view();
    let other_warehouses = others.filter([
        t.col("cs_order_number").eq(others.col("cs_order_number")),
        t.col("cs_warehouse_sk").ne(others.col("cs_warehouse_sk")),
    ])?;
    let returns = catalog_returns.filter([t.col("cs_order_number").eq(catalog_returns.col("cr_order_number"))])?;
    Ok(t.filter([
        col("d_date").between(date("2002-02-01"), date("2002-04-02")),
        col("ca_state").eq(lit("GA")),
        col("cc_county").eq(lit("Williamson County")),
        n(&other_warehouses)?.gt(0),
        n(&returns)?.eq(0),
    ])?
    .aggregate([
        col("cs_order_number").nunique().name("order count"),
        col("cs_ext_ship_cost").sum().name("total shipping cost"),
        col("cs_net_profit").sum().name("total net profit"),
    ])?
    .order_by(["order count"])?
    .limit(100, 0))
}

pub fn ds17(db: &Tpcds) -> Result<Table> {
    let date_dim = &db.date_dim;
    let (d1, d2, d3) = (date_dim, date_dim.view(), date_dim.view());
    let quarters = ["2001Q1", "2001Q2", "2001Q3"];
    // of a quantity: how many, their mean, their deviation, and the two as a ratio
    let stats = |table: &str, column: &str| {
        let q = || col(column);
        [
            q().count().name(&format!("{table}_quantitycount")),
            q().mean().name(&format!("{table}_quantityave")),
            q().std().name(&format!("{table}_quantitystdev")),
            (q().std() / q().mean()).name(&format!("{table}_quantitycov")),
        ]
    };
    let mut metrics = stats("store_sales", "ss_quantity").to_vec();
    metrics.extend(stats("store_returns", "sr_return_quantity"));
    metrics.extend(stats("catalog_sales", "cs_quantity"));
    Ok(db
        .store_sales
        .inner_join(
            &db.store_returns,
            [
                ("ss_customer_sk", "sr_customer_sk"),
                ("ss_item_sk", "sr_item_sk"),
                ("ss_ticket_number", "sr_ticket_number"),
            ],
        )?
        .inner_join(&db.catalog_sales, [("sr_customer_sk", "cs_bill_customer_sk"), ("sr_item_sk", "cs_item_sk")])?
        .inner_join(&db.item, [("ss_item_sk", "i_item_sk")])?
        .inner_join(&db.store, [("ss_store_sk", "s_store_sk")])?
        .inner_join(
            &d1.filter([col("d_quarter_name").eq(lit("2001Q1"))])?.select(["d_date_sk"])?,
            [("ss_sold_date_sk", "d_date_sk")],
        )?
        // ideally we wouldn't need this but an integrity conflict results otherwise
        .drop(&["d_date_sk"])?
        .inner_join(
            &d2.filter([col("d_quarter_name").isin(strs(&quarters))])?.select(["d_date_sk"])?,
            [("sr_returned_date_sk", "d_date_sk")],
        )?
        .inner_join(
            &d3.filter([col("d_quarter_name").isin(strs(&quarters))])?.select(["d_date_sk"])?,
            [("cs_sold_date_sk", "d_date_sk")],
        )?
        .group_by(["i_item_id", "i_item_desc", "s_state"])
        .agg(metrics)?
        .order_by(["i_item_id", "i_item_desc", "s_state"])?
        .limit(100, 0))
}

pub fn ds19(db: &Tpcds) -> Result<Table> {
    let store = &db.store;
    Ok(db
        .date_dim
        .inner_join(&db.store_sales, [("d_date_sk", "ss_sold_date_sk")])?
        .inner_join(&db.item, [("ss_item_sk", "i_item_sk")])?
        .inner_join(&db.customer, [("ss_customer_sk", "c_customer_sk")])?
        .inner_join(&db.customer_address, [("c_current_addr_sk", "ca_address_sk")])?
        .inner_join(
            store,
            [
                JoinPred::from(("ss_store_sk", "s_store_sk")),
                first(col("ca_zip"), 5).ne(first(store.col("s_zip"), 5)).into(),
            ],
        )?
        .filter([col("i_manager_id").eq(8), col("d_moy").eq(11), col("d_year").eq(1998)])?
        .group_by([
            col("i_brand_id").name("brand_id"),
            col("i_brand").name("brand"),
            col("i_manufact_id").name("i_manufact_id"),
            col("i_manufact").name("i_manufact"),
        ])
        .agg([col("ss_ext_sales_price").sum().name("ext_price")])?
        .order_by([desc("ext_price"), asc("brand"), asc("brand_id"), asc("i_manufact_id"), asc("i_manufact")])?
        .limit(100, 0))
}

pub fn ds20(db: &Tpcds) -> Result<Table> {
    let keys = ["i_category", "i_class", "i_item_id", "i_item_desc", "revenueratio"];
    Ok(db
        .catalog_sales
        .inner_join(
            &db.item.filter([col("i_category").isin(strs(&["Sports", "Books", "Home"]))])?,
            [("cs_item_sk", "i_item_sk")],
        )?
        .inner_join(
            &db.date_dim.filter([col("d_date").between(date("1999-02-22"), date("1999-03-24"))])?,
            [("cs_sold_date_sk", "d_date_sk")],
        )?
        .group_by(["i_item_id", "i_item_desc", "i_category", "i_class", "i_current_price"])
        .agg([col("cs_ext_sales_price").sum().name("itemrevenue")])?
        .mutate([(col("itemrevenue") * 100.0000
            / col("itemrevenue").sum().over(WindowSpec::new().partition_by(["i_class"])))
        .name("revenueratio")])?
        .order_by(keys.map(|key| asc(key).nulls_first()))?
        .limit(100, 0))
}

pub fn ds21(db: &Tpcds) -> Result<Table> {
    let on_hand = || col("inv_quantity_on_hand").sum();
    Ok(db
        .inventory
        .inner_join(&db.warehouse, [("inv_warehouse_sk", "w_warehouse_sk")])?
        .inner_join(&db.item.filter([col("i_current_price").between(0.99, 1.49)])?, [("inv_item_sk", "i_item_sk")])?
        .inner_join(
            &db.date_dim.filter([col("d_date").between(date("2000-02-10"), date("2000-04-10"))])?,
            [("inv_date_sk", "d_date_sk")],
        )?
        .group_by(["w_warehouse_name", "i_item_id"])
        .agg([
            on_hand().filter_where(col("d_date").lt(date("2000-03-11"))).name("inv_before"),
            on_hand().filter_where(col("d_date").ge(date("2000-03-11"))).name("inv_after"),
        ])?
        .filter([col("inv_before")
            .gt(0)
            .ifelse((col("inv_after") * 1.000) / col("inv_before"), null(DataType::Float64))
            .between(2.000 / 3.000, 3.000 / 2.000)])?
        .order_by([asc("w_warehouse_name").nulls_first(), asc("i_item_id").nulls_first()])?
        .limit(100, 0))
}

pub fn ds23(db: &Tpcds) -> Result<Table> {
    let (store_sales, date_dim, item, customer) = (&db.store_sales, &db.date_dim, &db.item, &db.customer);
    let years = [2000, 2000 + 1, 2000 + 2, 2000 + 3];
    let paid = || col("ss_quantity") * col("ss_sales_price");
    let frequent_ss_items = store_sales
        .inner_join(date_dim, [("ss_sold_date_sk", "d_date_sk")])?
        .inner_join(&item.mutate([first(col("i_item_desc"), 30).name("itemdesc")])?, [("ss_item_sk", "i_item_sk")])?
        .filter([col("d_year").isin(years)])?
        .group_by([col("itemdesc"), col("i_item_sk").name("item_sk"), col("d_date").name("solddate")])
        .having([count().gt(4)])
        .agg([count().name("cnt")])?;
    let max_store_sales = store_sales
        .inner_join(customer, [("ss_customer_sk", "c_customer_sk")])?
        .inner_join(date_dim, [("ss_sold_date_sk", "d_date_sk")])?
        .filter([col("d_year").isin(years)])?
        .group_by(["c_customer_sk"])
        .agg([paid().sum().name("csales")])?
        .aggregate([col("csales").max().name("tpcds_cmax")])?;
    let best_ss_customer = store_sales
        .inner_join(customer, [("ss_customer_sk", "c_customer_sk")])?
        .cross_join(&max_store_sales)?
        .group_by(["c_customer_sk"])
        .having([paid().sum().gt(lit(50.0 / 100.0) * col("tpcds_cmax").max())])
        .agg([paid().sum().name("ssales")])?;
    let total_sales = |sales: &Table, prefix: &str| -> Result<Table> {
        let c = |column: &str| format!("{prefix}_{column}");
        let bill_customer_sk = c("bill_customer_sk");
        sales
            .inner_join(customer, [(bill_customer_sk.as_str(), "c_customer_sk")])?
            .inner_join(date_dim, [(c("sold_date_sk").as_str(), "d_date_sk")])?
            .inner_join(&frequent_ss_items, [(c("item_sk").as_str(), "item_sk")])?
            .inner_join(&best_ss_customer, [(bill_customer_sk.as_str(), "c_customer_sk")])?
            .filter([col("d_year").eq(2000), col("d_moy").eq(2)])?
            .group_by(["c_last_name", "c_first_name"])
            .agg([(col(&c("quantity")) * col(&c("list_price"))).sum().name("sales")])
    };
    let sales = total_sales(&db.catalog_sales, "cs")?.union(&total_sales(&db.web_sales, "ws")?, false)?;
    Ok(nulls_first(&sales)?.limit(100, 0))
}

pub fn ds24(db: &Tpcds) -> Result<Table> {
    let customer_address = &db.customer_address;
    let ssales = db
        .store_sales
        .inner_join(&db.store_returns, [("ss_ticket_number", "sr_ticket_number"), ("ss_item_sk", "sr_item_sk")])?
        .inner_join(&db.store.filter([col("s_market_id").eq(8)])?, [("ss_store_sk", "s_store_sk")])?
        .inner_join(&db.item, [("ss_item_sk", "i_item_sk")])?
        .inner_join(&db.customer, [("ss_customer_sk", "c_customer_sk")])?
        .inner_join(
            customer_address,
            [
                JoinPred::from(("c_current_addr_sk", "ca_address_sk")),
                col("c_birth_country").ne(customer_address.col("ca_country").upper()).into(),
                col("s_zip").eq(customer_address.col("ca_zip")).into(),
            ],
        )?
        .group_by([
            "c_last_name",
            "c_first_name",
            "s_store_name",
            "ca_state",
            "s_state",
            "i_color",
            "i_current_price",
            "i_manager_id",
            "i_units",
            "i_size",
        ])
        .agg([col("ss_net_paid").sum().name("netpaid")])?;
    let mean = ssales.aggregate([col("netpaid").mean().name("mean")])?.as_scalar()?;
    ssales
        .filter([col("i_color").eq(lit("peach"))])?
        .group_by(["c_last_name", "c_first_name", "s_store_name"])
        .having([col("netpaid").sum().gt(mean * 0.05)])
        .agg([col("netpaid").sum().name("paid")])?
        // every column but `paid`
        .order_by(["c_last_name", "c_first_name", "s_store_name"])
}

pub fn ds25(db: &Tpcds) -> Result<Table> {
    let date_dim = db.date_dim.filter([col("d_year").eq(2001)])?;
    let sold = db
        .store_sales
        .inner_join(
            &db.store_returns,
            [
                ("ss_customer_sk", "sr_customer_sk"),
                ("ss_ticket_number", "sr_ticket_number"),
                ("ss_item_sk", "sr_item_sk"),
            ],
        )?
        .inner_join(&db.store, [("ss_store_sk", "s_store_sk")])?
        .inner_join(&db.item, [("ss_item_sk", "i_item_sk")])?
        .inner_join(&db.catalog_sales, [("sr_customer_sk", "cs_bill_customer_sk"), ("sr_item_sk", "cs_item_sk")])?
        .inner_join(&date_dim.filter([col("d_moy").eq(4)])?, [("ss_sold_date_sk", "d_date_sk")])?;
    Ok(without(&sold, |name| name.starts_with("d_"))?
        .inner_join(&date_dim.view().filter([col("d_moy").between(4, 10)])?, [("sr_returned_date_sk", "d_date_sk")])?
        .inner_join(&date_dim.view().filter([col("d_moy").between(4, 10)])?, [("cs_sold_date_sk", "d_date_sk")])?
        .group_by(["i_item_id", "i_item_desc", "s_store_id", "s_store_name"])
        .agg([
            col("ss_net_profit").sum().name("store_sales_profit"),
            col("sr_net_loss").sum().name("store_returns_loss"),
            col("cs_net_profit").sum().name("catalog_sales_profit"),
        ])?
        // every column that is not a profit or a loss
        .order_by(["i_item_id", "i_item_desc", "s_store_id", "s_store_name"])?
        .limit(100, 0))
}

pub fn ds26(db: &Tpcds) -> Result<Table> {
    Ok(db
        .catalog_sales
        .inner_join(&db.date_dim.filter([col("d_year").eq(2000)])?, [("cs_sold_date_sk", "d_date_sk")])?
        .inner_join(&db.item, [("cs_item_sk", "i_item_sk")])?
        .inner_join(
            &db.customer_demographics.filter([
                col("cd_gender").eq(lit("M")),
                col("cd_marital_status").eq(lit("S")),
                col("cd_education_status").eq(lit("College")),
            ])?,
            [("cs_bill_cdemo_sk", "cd_demo_sk")],
        )?
        .inner_join(
            &db.promotion.filter([col("p_channel_email").eq(lit("N")) | col("p_channel_event").eq(lit("N"))])?,
            [("cs_promo_sk", "p_promo_sk")],
        )?
        .group_by(["i_item_id"])
        .agg([
            col("cs_quantity").mean().name("agg1"),
            col("cs_list_price").mean().name("agg2"),
            col("cs_coupon_amt").mean().name("agg3"),
            col("cs_sales_price").mean().name("agg4"),
        ])?
        .order_by(["i_item_id"])?
        .limit(100, 0))
}

pub fn ds27(db: &Tpcds) -> Result<Table> {
    let results = db
        .store_sales
        .inner_join(&db.customer_demographics, [("ss_cdemo_sk", "cd_demo_sk")])?
        .inner_join(&db.date_dim, [("ss_sold_date_sk", "d_date_sk")])?
        .inner_join(&db.store, [("ss_store_sk", "s_store_sk")])?
        .inner_join(&db.item, [("ss_item_sk", "i_item_sk")])?
        .filter([
            col("cd_gender").eq(lit("M")),
            col("cd_marital_status").eq(lit("S")),
            col("cd_education_status").eq(lit("College")),
            col("d_year").eq(2002),
            col("s_state").eq(lit("TN")),
        ])?
        .select([
            col("i_item_id"),
            col("s_state"),
            lit(0).name("g_state"),
            col("ss_quantity").name("agg1"),
            col("ss_list_price").name("agg2"),
            col("ss_coupon_amt").name("agg3"),
            col("ss_sales_price").name("agg4"),
        ])?;
    // the mean of each `agg` column, under its name
    let means = || (1..=4).map(|i| col(&format!("agg{i}")).mean().name(&format!("agg{i}"))).collect::<Vec<_>>();
    let no_state = || null(DataType::String).name("s_state");
    Ok(results
        .group_by(["i_item_id", "s_state", "g_state"])
        .agg(means())?
        .union(&results.group_by([col("i_item_id"), no_state(), lit(1).name("g_state")]).agg(means())?, false)?
        .union(
            &results
                .group_by([null(DataType::String).name("i_item_id"), no_state(), lit(1).name("g_state")])
                .agg(means())?,
            false,
        )?
        .order_by([asc("i_item_id").nulls_first(), asc("s_state").nulls_first()])?
        .limit(100, 0))
}

pub fn ds28(db: &Tpcds) -> Result<Table> {
    let quantity = [(0, 5), (6, 10), (11, 15), (16, 20), (21, 25), (26, 30)];
    let list_price = [8, 90, 142, 135, 122, 154].map(|lower| (lower, lower + 10));
    let coupon_amt = [459, 2323, 12214, 6071, 836, 7326].map(|lower| (lower, lower + 1000));
    let wholesale_cost = [57, 31, 79, 38, 17, 7].map(|lower| (lower, lower + 20));
    let mut buckets = (0..6).map(|i| {
        let within = |column: &str, (lower, upper): (i64, i64)| col(column).between(lower, upper);
        db.store_sales
            .filter([
                within("ss_quantity", quantity[i]),
                within("ss_list_price", list_price[i])
                    | within("ss_coupon_amt", coupon_amt[i])
                    | within("ss_wholesale_cost", wholesale_cost[i]),
            ])?
            .aggregate([
                col("ss_list_price").mean().name(&format!("B{}_LP", i + 1)),
                col("ss_list_price").count().name(&format!("B{}_CNT", i + 1)),
                col("ss_list_price").nunique().name(&format!("B{}_CNTD", i + 1)),
            ])
    });
    let first = buckets.next().expect("six buckets")?;
    Ok(buckets.try_fold(first, |all, bucket| all.cross_join(&bucket?))?.limit(100, 0))
}

pub fn ds29(db: &Tpcds) -> Result<Table> {
    let date_dim = &db.date_dim;
    let dates = |name: &str, of: Vec<Expr>| date_dim.filter(of)?.select([col("d_date_sk").name(name)]);
    let d1 = dates("d1_date_sk", vec![col("d_moy").eq(9), col("d_year").eq(1999)])?;
    let d2 = dates("d2_date_sk", vec![col("d_moy").between(9, 9 + 3), col("d_year").eq(1999)])?;
    let d3 = dates("d3_date_sk", vec![col("d_year").isin([1999, 1999 + 1, 1999 + 2])])?;
    Ok(db
        .store_sales
        .inner_join(
            &db.store_returns,
            [
                ("ss_customer_sk", "sr_customer_sk"),
                ("ss_item_sk", "sr_item_sk"),
                ("ss_ticket_number", "sr_ticket_number"),
            ],
        )?
        .inner_join(&db.item, [("ss_item_sk", "i_item_sk")])?
        .inner_join(&db.store, [("ss_store_sk", "s_store_sk")])?
        .inner_join(&db.catalog_sales, [("sr_customer_sk", "cs_bill_customer_sk"), ("sr_item_sk", "cs_item_sk")])?
        .inner_join(&d1, [("ss_sold_date_sk", "d1_date_sk")])?
        .inner_join(&d2, [("sr_returned_date_sk", "d2_date_sk")])?
        .inner_join(&d3, [("cs_sold_date_sk", "d3_date_sk")])?
        .group_by(["i_item_id", "i_item_desc", "s_store_id", "s_store_name"])
        .agg([
            col("ss_quantity").sum().name("store_sales_quantity"),
            col("sr_return_quantity").sum().name("store_returns_quantity"),
            col("cs_quantity").sum().name("catalog_sales_quantity"),
        ])?
        // every column that is not a quantity
        .order_by(["i_item_id", "i_item_desc", "s_store_id", "s_store_name"])?
        .limit(100, 0))
}

pub fn ds30(db: &Tpcds) -> Result<Table> {
    let customer_address = &db.customer_address;
    let customer_total_return = db
        .web_returns
        .inner_join(&db.date_dim.filter([col("d_year").eq(2002)])?, [("wr_returned_date_sk", "d_date_sk")])?
        .inner_join(customer_address, [("wr_returning_addr_sk", "ca_address_sk")])?
        .group_by([col("wr_returning_customer_sk").name("ctr_customer_sk"), col("ca_state").name("ctr_state")])
        .agg([col("wr_return_amt").sum().name("ctr_total_return")])?;
    let (ctr1, ctr2) = (&customer_total_return, customer_total_return.view());
    let mean = ctr2.filter([ctr1.col("ctr_state").eq(ctr2.col("ctr_state"))])?.col("ctr_total_return").mean();
    let found = ctr1
        .filter([ctr1.col("ctr_total_return").gt(mean * 1.2)])?
        .inner_join(&db.customer, [("ctr_customer_sk", "c_customer_sk")])?
        .inner_join(
            &customer_address.filter([col("ca_state").eq(lit("GA"))])?,
            [("c_current_addr_sk", "ca_address_sk")],
        )?
        .select([
            "c_customer_id",
            "c_salutation",
            "c_first_name",
            "c_last_name",
            "c_preferred_cust_flag",
            "c_birth_day",
            "c_birth_month",
            "c_birth_year",
            "c_birth_country",
            "c_login",
            "c_email_address",
            "c_last_review_date_sk",
            "ctr_total_return",
        ])?;
    nulls_first(&found)
}
