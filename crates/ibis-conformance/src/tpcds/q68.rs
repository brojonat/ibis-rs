// SPDX-License-Identifier: Apache-2.0
// Adapted from Ibis (https://github.com/ibis-project/ibis), Copyright 2015 Ibis developers.
// Modified for ibis-rs; see NOTICE at the repository root.

//! TPC-DS queries 68 to 79.

use ibis_core::prelude::*;
use ibis_core::{JoinPred, Result, Table};

use super::{Query, Tpcds, first, n, strs};

pub const QUERIES: [(&str, Query); 10] = [
    ("ds68", ds68),
    ("ds69", ds69),
    ("ds71", ds71),
    ("ds72", ds72),
    ("ds73", ds73),
    ("ds74", ds74),
    ("ds75", ds75),
    ("ds76", ds76),
    ("ds78", ds78),
    ("ds79", ds79),
];

/// `x` where it is not NULL, and 0 where it is (Ibis `x.coalesce(0)`).
fn or_zero(x: Expr) -> Expr {
    coalesce([x, lit(0)])
}

pub fn ds68(db: &Tpcds) -> Result<Table> {
    let customer_address = &db.customer_address;
    Ok(db
        .store_sales
        .inner_join(&db.date_dim, [("ss_sold_date_sk", "d_date_sk")])?
        .inner_join(&db.store, [("ss_store_sk", "s_store_sk")])?
        .inner_join(&db.household_demographics, [("ss_hdemo_sk", "hd_demo_sk")])?
        .inner_join(customer_address, [("ss_addr_sk", "ca_address_sk")])?
        .filter([
            col("d_dom").between(1, 2),
            col("hd_dep_count").eq(4) | col("hd_vehicle_count").eq(3),
            col("d_year").isin([1999, 1999 + 1, 1999 + 2]),
            col("s_city").isin(strs(&["Fairview", "Midway"])),
        ])?
        .group_by([
            col("ss_ticket_number"),
            col("ss_customer_sk"),
            col("ss_addr_sk"),
            col("ca_city").name("bought_city"),
        ])
        .agg([
            col("ss_ext_sales_price").sum().name("extended_price"),
            col("ss_ext_list_price").sum().name("list_price"),
            col("ss_ext_tax").sum().name("extended_tax"),
        ])?
        .drop(&["ss_addr_sk"])?
        .inner_join(&db.customer, [("ss_customer_sk", "c_customer_sk")])?
        .inner_join(
            customer_address,
            [
                JoinPred::from(("c_current_addr_sk", "ca_address_sk")),
                col("bought_city").ne(customer_address.col("ca_city")).into(),
            ],
        )?
        .select([
            "c_last_name",
            "c_first_name",
            "ca_city",
            "bought_city",
            "ss_ticket_number",
            "extended_price",
            "extended_tax",
            "list_price",
        ])?
        .order_by([asc("c_last_name").nulls_first(), asc("ss_ticket_number").nulls_first()])?
        .limit(100, 0))
}

pub fn ds69(db: &Tpcds) -> Result<Table> {
    let t = db
        .customer
        .inner_join(&db.customer_address, [("c_current_addr_sk", "ca_address_sk")])?
        .inner_join(&db.customer_demographics, [("c_current_cdemo_sk", "cd_demo_sk")])?;
    let bought = |sales: &Table, sold: &str, by: &str| -> Result<Expr> {
        let rows = sales.inner_join(&db.date_dim, [(sold, "d_date_sk")])?.filter([
            sales.col(by).eq(t.col("c_customer_sk")),
            col("d_year").eq(2001),
            col("d_moy").between(4, 4 + 2),
        ])?;
        n(&rows)
    };
    let keys = ["cd_gender", "cd_marital_status", "cd_education_status", "cd_purchase_estimate", "cd_credit_rating"];
    Ok(t.filter([
        col("ca_state").isin(strs(&["KY", "GA", "NM"])),
        bought(&db.store_sales, "ss_sold_date_sk", "ss_customer_sk")?.gt(0),
        bought(&db.web_sales, "ws_sold_date_sk", "ws_bill_customer_sk")?.eq(0),
        bought(&db.catalog_sales, "cs_sold_date_sk", "cs_ship_customer_sk")?.eq(0),
    ])?
    .group_by(keys)
    .agg([count().name("cnt1"), count().name("cnt2"), count().name("cnt3")])?
    .relocate(["cnt1"], "cd_education_status")?
    .relocate(["cnt2"], "cd_purchase_estimate")?
    .relocate(["cnt3"], "cd_credit_rating")?
    .order_by(keys)?
    .limit(100, 0))
}

pub fn ds71(db: &Tpcds) -> Result<Table> {
    let sold = |sales: &Table, prefix: &str| -> Result<Table> {
        let c = |column: &str| col(&format!("{prefix}_{column}"));
        sales
            .inner_join(&db.date_dim, [(format!("{prefix}_sold_date_sk").as_str(), "d_date_sk")])?
            .filter([col("d_moy").eq(11), col("d_year").eq(1999)])?
            .select([
                c("ext_sales_price").name("ext_price"),
                c("sold_date_sk").name("sold_date_sk"),
                c("item_sk").name("sold_item_sk"),
                c("sold_time_sk").name("time_sk"),
            ])
    };
    let sales = sold(&db.web_sales, "ws")?
        .union(&sold(&db.catalog_sales, "cs")?, false)?
        .union(&sold(&db.store_sales, "ss")?, false)?;
    db.item
        .inner_join(&sales, [("i_item_sk", "sold_item_sk")])?
        .inner_join(&db.time_dim, [("time_sk", "t_time_sk")])?
        .filter([
            col("i_manager_id").eq(1),
            col("t_meal_time").eq(lit("breakfast")) | col("t_meal_time").eq(lit("dinner")),
        ])?
        .group_by(["i_brand", "i_brand_id", "t_hour", "t_minute"])
        .agg([col("ext_price").sum().name("ext_price")])?
        // without the `i_` of the names, and `brand_id` before `brand`
        .select([
            col("i_brand_id").name("brand_id"),
            col("i_brand").name("brand"),
            col("t_hour"),
            col("t_minute"),
            col("ext_price"),
        ])?
        .order_by([desc("ext_price").nulls_first(), asc("brand_id").nulls_first(), asc("t_hour").nulls_first()])
}

pub fn ds72(db: &Tpcds) -> Result<Table> {
    let (inventory, warehouse, item, promotion, catalog_returns) =
        (&db.inventory, &db.warehouse, &db.item, &db.promotion, &db.catalog_returns);
    let (customer_demographics, household_demographics) = (&db.customer_demographics, &db.household_demographics);
    let (d1, d2, d3) = (&db.date_dim, db.date_dim.view(), db.date_dim.view());
    Ok(db
        .catalog_sales
        .inner_join(inventory, [col("cs_item_sk").eq(inventory.col("inv_item_sk"))])?
        .inner_join(warehouse, [col("inv_warehouse_sk").eq(warehouse.col("w_warehouse_sk"))])?
        .inner_join(item, [col("cs_item_sk").eq(item.col("i_item_sk"))])?
        .inner_join(customer_demographics, [col("cs_bill_cdemo_sk").eq(customer_demographics.col("cd_demo_sk"))])?
        .inner_join(household_demographics, [col("cs_bill_hdemo_sk").eq(household_demographics.col("hd_demo_sk"))])?
        .inner_join(d1, [col("cs_sold_date_sk").eq(d1.col("d_date_sk"))])?
        .inner_join(&d2, [col("inv_date_sk").eq(d2.col("d_date_sk")), col("d_week_seq").eq(d2.col("d_week_seq"))])?
        .inner_join(
            &d3,
            [
                col("cs_ship_date_sk").eq(d3.col("d_date_sk")),
                d3.col("d_date").epoch_days().gt(col("d_date").epoch_days() + 5),
            ],
        )?
        .left_join(promotion, [col("cs_promo_sk").eq(promotion.col("p_promo_sk"))])?
        .left_join(
            catalog_returns,
            [col("cs_item_sk").eq(catalog_returns.col("cr_item_sk"))
                & col("cs_order_number").eq(catalog_returns.col("cr_order_number"))],
        )?
        .filter([
            col("inv_quantity_on_hand").lt(col("cs_quantity")),
            col("hd_buy_potential").eq(lit(">10000")),
            d1.col("d_year").eq(1999),
            col("cd_marital_status").eq(lit("D")),
        ])?
        .group_by([col("i_item_desc"), col("w_warehouse_name"), d1.col("d_week_seq")])
        .agg([
            col("p_promo_sk").isnull().ifelse(1, 0).sum().name("no_promo"),
            (!col("p_promo_sk").isnull()).ifelse(1, 0).sum().name("promo"),
            count().name("total_cnt"),
        ])?
        .order_by([
            desc("total_cnt").nulls_first(),
            asc("i_item_desc").nulls_first(),
            asc("w_warehouse_name").nulls_first(),
            asc("d_week_seq").nulls_first(),
        ])?
        .limit(100, 0))
}

pub fn ds73(db: &Tpcds) -> Result<Table> {
    let (date_dim, store, hd, customer) = (&db.date_dim, &db.store, &db.household_demographics, &db.customer);
    let counties = ["Orange County", "Bronx County", "Franklin Parish", "Williamson County"];
    db.store_sales
        .inner_join(
            date_dim,
            [
                col("ss_sold_date_sk").eq(date_dim.col("d_date_sk")),
                date_dim.col("d_dom").between(1, 2),
                date_dim.col("d_year").isin([1999, 2000, 2001]),
            ],
        )?
        .inner_join(
            store,
            [col("ss_store_sk").eq(store.col("s_store_sk")), store.col("s_county").isin(strs(&counties))],
        )?
        .inner_join(
            hd,
            [
                col("ss_hdemo_sk").eq(hd.col("hd_demo_sk")),
                hd.col("hd_buy_potential").isin(strs(&["Unknown", ">10000"])),
                hd.col("hd_vehicle_count").gt(0),
                hd.col("hd_vehicle_count")
                    .gt(0)
                    .ifelse(hd.col("hd_dep_count") * 1.000 / hd.col("hd_vehicle_count"), null(DataType::Float64))
                    .gt(1),
            ],
        )?
        .group_by(["ss_ticket_number", "ss_customer_sk"])
        .agg([count().name("cnt")])?
        .inner_join(customer, [col("ss_customer_sk").eq(customer.col("c_customer_sk")), col("cnt").between(1, 5)])?
        .order_by([desc("cnt"), asc("c_last_name")])?
        .select(["c_last_name", "c_first_name", "c_salutation", "c_preferred_cust_flag", "ss_ticket_number", "cnt"])
}

pub fn ds74(db: &Tpcds) -> Result<Table> {
    let (customer, date_dim) = (&db.customer, &db.date_dim);
    let by_year = |sales: &Table, sale_type: &str, by: &str, sold: &str, paid: &str| -> Result<Table> {
        customer
            .inner_join(sales, [col("c_customer_sk").eq(sales.col(by))])?
            .inner_join(date_dim, [col(sold).eq(date_dim.col("d_date_sk")), date_dim.col("d_year").isin([2001, 2002])])?
            .mutate([lit(sale_type).name("sale_type")])?
            .group_by([
                col("c_customer_id").name("customer_id"),
                col("c_first_name").name("customer_first_name"),
                col("c_last_name").name("customer_last_name"),
                col("d_year").name("year_"),
            ])
            .agg([col(paid).sum().name("year_total"), col("sale_type").first().name("sale_type")])
    };
    let year_total = by_year(&db.store_sales, "s", "ss_customer_sk", "ss_sold_date_sk", "ss_net_paid")?
        .union(&by_year(&db.web_sales, "w", "ws_bill_customer_sk", "ws_sold_date_sk", "ws_net_paid")?, false)?;
    // the customers with sales of one kind in both years, and the second year's over the first's
    let years = |first: Table, second: Table, sale_type: &str, ratio: &str| -> Result<Table> {
        first
            .filter([col("sale_type").eq(lit(sale_type)), col("year_").eq(2001), col("year_total").gt(0)])?
            .inner_join(
                &second,
                [
                    col("customer_id").eq(second.col("customer_id")),
                    second.col("sale_type").eq(lit(sale_type)),
                    second.col("year_").eq(2002),
                    second.col("year_total").gt(0),
                ],
            )?
            .mutate([(second.col("year_total") / first.col("year_total")).name(ratio)])
    };
    let ts_years = years(year_total.clone(), year_total.view(), "s", "ts_year_ratio")?;
    let tw_years = years(year_total.view(), year_total.view(), "w", "tw_year_ratio")?;
    Ok(ts_years
        .inner_join(
            &tw_years,
            [
                col("customer_id").eq(tw_years.col("customer_id")),
                tw_years.col("tw_year_ratio").gt(col("ts_year_ratio")),
            ],
        )?
        .select(["customer_id", "customer_first_name", "customer_last_name"])?
        .order_by([asc("customer_id").nulls_first()])?
        .limit(100, 0))
}

pub fn ds75(db: &Tpcds) -> Result<Table> {
    let (item, date_dim) = (&db.item, &db.date_dim);
    let sales = |sales: &Table, s: &str, number: &str, returns: &Table, r: &str, amount: &str| -> Result<Table> {
        let (sold, returned) = (|c: &str| col(&format!("{s}_{c}")), |c: &str| returns.col(&format!("{r}_{c}")));
        sales
            .inner_join(item, [sold("item_sk").eq(item.col("i_item_sk"))])?
            .inner_join(date_dim, [sold("sold_date_sk").eq(date_dim.col("d_date_sk"))])?
            .left_join(returns, [sold(number).eq(returned(number)), sold("item_sk").eq(returned("item_sk"))])?
            .filter([col("i_category").eq(lit("Books"))])?
            .select([
                col("d_year"),
                col("i_brand_id"),
                col("i_class_id"),
                col("i_category_id"),
                col("i_manufact_id"),
                (sold("quantity") - or_zero(returned("return_quantity"))).name("sales_cnt"),
                (sold("ext_sales_price")
                    - coalesce([returned(amount), lit_as(0.0, DataType::Decimal { precision: 7, scale: 2 })]))
                .name("sales_amt"),
            ])
    };
    let keys = ["i_brand_id", "i_class_id", "i_category_id", "i_manufact_id"];
    let all_sales = sales(&db.catalog_sales, "cs", "order_number", &db.catalog_returns, "cr", "return_amount")?
        .union(&sales(&db.store_sales, "ss", "ticket_number", &db.store_returns, "sr", "return_amt")?, true)?
        .union(&sales(&db.web_sales, "ws", "order_number", &db.web_returns, "wr", "return_amt")?, true)?
        .group_by(std::iter::once("d_year").chain(keys).collect::<Vec<_>>())
        .agg([col("sales_cnt").sum().name("sales_cnt"), col("sales_amt").sum().name("sales_amt")])?;
    let (curr_yr, prev_yr) = (&all_sales, all_sales.view());
    let decimal = |x: Expr| x.cast(DataType::Decimal { precision: 17, scale: 2 });
    let mut on: Vec<JoinPred> = keys.iter().map(|key| JoinPred::from(*key)).collect();
    on.extend([
        curr_yr.col("d_year").eq(2002).into(),
        prev_yr.col("d_year").eq(2001).into(),
        (decimal(col("sales_cnt")) / decimal(prev_yr.col("sales_cnt"))).lt(0.9).into(),
    ]);
    Ok(curr_yr
        .inner_join(&prev_yr, on)?
        .select([
            // the two years first
            prev_yr.col("d_year").name("prev_year"),
            curr_yr.col("d_year").name("year_"),
            col("i_brand_id"),
            col("i_class_id"),
            col("i_category_id"),
            col("i_manufact_id"),
            prev_yr.col("sales_cnt").name("prev_yr_cnt"),
            curr_yr.col("sales_cnt").name("curr_yr_cnt"),
            (curr_yr.col("sales_cnt") - prev_yr.col("sales_cnt")).name("sales_cnt_diff"),
            (curr_yr.col("sales_amt") - prev_yr.col("sales_amt")).name("sales_amt_diff"),
        ])?
        .order_by(["sales_cnt_diff", "sales_amt_diff"])?
        .limit(100, 0))
}

pub fn ds76(db: &Tpcds) -> Result<Table> {
    let (item, date_dim) = (&db.item, &db.date_dim);
    let sales = |sales: &Table, prefix: &str, channel: &str, absent: &str| -> Result<Table> {
        let c = |column: &str| col(&format!("{prefix}_{column}"));
        sales
            .inner_join(item, [col(absent).isnull(), c("item_sk").eq(item.col("i_item_sk"))])?
            .inner_join(date_dim, [c("sold_date_sk").eq(date_dim.col("d_date_sk"))])?
            .select([
                // the channel and the column first
                lit(channel).name("channel"),
                lit(absent).name("col_name"),
                col("d_year"),
                col("d_qoy"),
                col("i_category"),
                c("ext_sales_price").name("ext_sales_price"),
            ])
    };
    let store = sales(&db.store_sales, "ss", "store", "ss_store_sk")?;
    let web = sales(&db.web_sales, "ws", "web", "ws_ship_customer_sk")?;
    let catalog = sales(&db.catalog_sales, "cs", "catalog", "cs_ship_addr_sk")?;
    let keys = ["channel", "col_name", "d_year", "d_qoy", "i_category"];
    Ok(store
        .union(&web, false)?
        .union(&catalog, false)?
        .group_by(keys)
        .agg([count().name("sales_cnt"), col("ext_sales_price").sum().name("sales_amt")])?
        .order_by(keys.map(|key| asc(key).nulls_first()))?
        .limit(100, 0))
}

pub fn ds78(db: &Tpcds) -> Result<Table> {
    // what was sold and not returned, by year, item and customer
    let kept = |sales: &Table, returns: &Table, s: &str, r: &str, number: &str, customer: &str| -> Result<Table> {
        let (sold, returned) = (|c: &str| format!("{s}_{c}"), |c: &str| format!("{r}_{c}"));
        sales
            .left_join(
                returns,
                [
                    (sold(number).as_str(), returned(number).as_str()),
                    (sold("item_sk").as_str(), returned("item_sk").as_str()),
                ],
            )?
            .inner_join(
                &db.date_dim,
                [
                    JoinPred::from((sold("sold_date_sk").as_str(), "d_date_sk")),
                    returns.col(&returned(number)).isnull().into(),
                ],
            )?
            .group_by([
                col("d_year").name(&sold("sold_year")),
                col(&sold("item_sk")).name(&sold("item_sk")),
                col(&sold(customer)).name(&sold("customer_sk")),
            ])
            .agg([
                col(&sold("quantity")).sum().name(&sold("qty")),
                col(&sold("wholesale_cost")).sum().name(&sold("wc")),
                col(&sold("sales_price")).sum().name(&sold("sp")),
            ])
    };
    let ws = kept(&db.web_sales, &db.web_returns, "ws", "wr", "order_number", "bill_customer_sk")?;
    let cs = kept(&db.catalog_sales, &db.catalog_returns, "cs", "cr", "order_number", "bill_customer_sk")?;
    let ss = kept(&db.store_sales, &db.store_returns, "ss", "sr", "ticket_number", "customer_sk")?;
    let other = |column: &str| or_zero(col(&format!("ws_{column}"))) + or_zero(col(&format!("cs_{column}")));
    Ok(ss
        .left_join(
            &ws,
            [("ss_sold_year", "ws_sold_year"), ("ss_item_sk", "ws_item_sk"), ("ss_customer_sk", "ws_customer_sk")],
        )?
        .left_join(
            &cs,
            [("ss_sold_year", "cs_sold_year"), ("ss_item_sk", "cs_item_sk"), ("ss_customer_sk", "cs_customer_sk")],
        )?
        .filter([col("ss_sold_year").eq(2000), or_zero(col("ws_qty")).gt(0) | or_zero(col("cs_qty")).gt(0)])?
        .mutate([
            ((col("ss_qty") * 1.00) / other("qty")).round(Some(2)).name("ratio"),
            col("ss_qty").name("store_qty"),
            col("ss_wc").name("store_wholesale_cost"),
            col("ss_sp").name("store_sales_price"),
            other("qty").name("other_chan_qty"),
            other("wc").name("other_chan_wholesale_cost"),
            other("sp").name("other_chan_sales_price"),
        ])?
        .order_by([
            asc("ss_sold_year"),
            asc("ss_item_sk"),
            asc("ss_customer_sk"),
            desc("ss_qty"),
            desc("ss_wc"),
            desc("ss_sp"),
            asc("other_chan_qty"),
            asc("other_chan_wholesale_cost"),
            asc("other_chan_sales_price"),
            asc("ratio"),
        ])?
        .select([
            "ss_sold_year",
            "ss_item_sk",
            "ss_customer_sk",
            "ratio",
            "store_qty",
            "store_wholesale_cost",
            "store_sales_price",
            "other_chan_qty",
            "other_chan_wholesale_cost",
            "other_chan_sales_price",
        ])?
        .limit(100, 0))
}

pub fn ds79(db: &Tpcds) -> Result<Table> {
    Ok(db
        .store_sales
        .inner_join(&db.date_dim, [("ss_sold_date_sk", "d_date_sk")])?
        .inner_join(&db.store, [("ss_store_sk", "s_store_sk")])?
        .inner_join(&db.household_demographics, [("ss_hdemo_sk", "hd_demo_sk")])?
        .filter([
            col("hd_dep_count").eq(6) | col("hd_vehicle_count").gt(2),
            col("d_dow").eq(1),
            col("d_year").between(1999, 1999 + 2),
            col("s_number_employees").between(200, 295),
        ])?
        .group_by(["ss_ticket_number", "ss_customer_sk", "ss_addr_sk", "s_city"])
        .agg([col("ss_coupon_amt").sum().name("amt"), col("ss_net_profit").sum().name("profit")])?
        .inner_join(&db.customer, [("ss_customer_sk", "c_customer_sk")])?
        .select([
            col("c_last_name"),
            col("c_first_name"),
            first(col("s_city"), 30).name("s_city_substr"),
            col("ss_ticket_number"),
            col("amt"),
            col("profit"),
        ])?
        .order_by([
            asc("c_last_name").nulls_first(),
            asc("c_first_name").nulls_first(),
            asc("s_city_substr").nulls_first(),
            asc("profit").nulls_first(),
            asc("ss_ticket_number"),
        ])?
        .limit(100, 0))
}
