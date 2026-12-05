// SPDX-License-Identifier: Apache-2.0
// Adapted from Ibis (https://github.com/ibis-project/ibis), Copyright 2015 Ibis developers.
// Modified for ibis-rs; see NOTICE at the repository root.

//! TPC-DS queries 60 to 66.

use ibis_core::prelude::*;
use ibis_core::{JoinPred, Result, Table};

use super::{MONTHS, Query, Tpcds, all, days_between, first, strs};

pub const QUERIES: [(&str, Query); 7] =
    [("ds60", ds60), ("ds61", ds61), ("ds62", ds62), ("ds63", ds63), ("ds64", ds64), ("ds65", ds65), ("ds66", ds66)];

pub fn ds60(db: &Tpcds) -> Result<Table> {
    let item = &db.item;
    let music = item.filter([col("i_category").eq(lit("Music"))])?;
    let total = |sales: &Table, prefix: &str, addr: &str| -> Result<Table> {
        sales
            .inner_join(&db.date_dim, [(format!("{prefix}_sold_date_sk").as_str(), "d_date_sk")])?
            .inner_join(&db.customer_address, [(format!("{prefix}_{addr}").as_str(), "ca_address_sk")])?
            .inner_join(item, [(format!("{prefix}_item_sk").as_str(), "i_item_sk")])?
            .filter([
                col("i_item_id").isin_col(music.col("i_item_id")),
                col("d_year").eq(1998),
                col("d_moy").eq(9),
                col("ca_gmt_offset").eq(-5),
            ])?
            .group_by(["i_item_id"])
            .agg([col(&format!("{prefix}_ext_sales_price")).sum().name("total_sales")])
    };
    let (ss, cs, ws) = (
        total(&db.store_sales, "ss", "addr_sk")?,
        total(&db.catalog_sales, "cs", "bill_addr_sk")?,
        total(&db.web_sales, "ws", "bill_addr_sk")?,
    );
    let totals = ss
        .union(&cs, false)?
        .union(&ws, false)?
        .group_by(["i_item_id"])
        .agg([col("total_sales").sum().name("total_sales")])?;
    Ok(totals.order_by(all(&totals))?.limit(100, 0))
}

pub fn ds61(db: &Tpcds) -> Result<Table> {
    let sold = |promoted: bool| -> Result<Table> {
        let mut sales = db.store_sales.inner_join(&db.store, [("ss_store_sk", "s_store_sk")])?;
        let mut filters = vec![col("ca_gmt_offset").eq(-5), col("i_category").eq(lit("Jewelry"))];
        if promoted {
            sales = sales.inner_join(&db.promotion, [("ss_promo_sk", "p_promo_sk")])?;
            filters.push(
                col("p_channel_dmail").eq(lit("Y"))
                    | col("p_channel_email").eq(lit("Y"))
                    | col("p_channel_tv").eq(lit("Y")),
            );
        }
        filters.extend([col("s_gmt_offset").eq(-5), col("d_year").eq(1998), col("d_moy").eq(11)]);
        sales
            .inner_join(&db.date_dim, [("ss_sold_date_sk", "d_date_sk")])?
            .inner_join(&db.customer, [("ss_customer_sk", "c_customer_sk")])?
            .inner_join(&db.customer_address, [("c_current_addr_sk", "ca_address_sk")])?
            .inner_join(&db.item, [("ss_item_sk", "i_item_sk")])?
            .filter(filters)?
            .aggregate([col("ss_ext_sales_price").sum().name(if promoted { "promotions" } else { "total" })])
    };
    let (promotional_sales, all_sales) = (sold(true)?, sold(false)?);
    let decimal = |column: &str| col(column).cast(DataType::Decimal { precision: 15, scale: 4 });
    Ok(promotional_sales
        .cross_join(&all_sales)?
        .mutate([(decimal("promotions") / decimal("total") * 100).name("perc_promotions")])?
        .order_by(["promotions", "total"])?
        .limit(100, 0))
}

pub fn ds62(db: &Tpcds) -> Result<Table> {
    let keys = ["w_substr", "sm_type", "web_name"];
    db.web_sales
        .inner_join(
            &db.warehouse.mutate([first(col("w_warehouse_name"), 20).name("w_substr")])?,
            [("ws_warehouse_sk", "w_warehouse_sk")],
        )?
        .inner_join(&db.ship_mode, [("ws_ship_mode_sk", "sm_ship_mode_sk")])?
        .inner_join(&db.web_site, [("ws_web_site_sk", "web_site_sk")])?
        .inner_join(&db.date_dim, [("ws_ship_date_sk", "d_date_sk")])?
        .filter([col("d_month_seq").between(1200, 1200 + 11)])?
        .group_by(keys)
        .agg(days_between("ws_sold_date_sk", "ws_ship_date_sk"))?
        // every column that is not a number of days
        .order_by(keys.map(|key| asc(key).nulls_first()))
}

pub fn ds63(db: &Tpcds) -> Result<Table> {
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
            col("d_month_seq").isin(1200..1212),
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
        .group_by(["i_manager_id", "d_moy"])
        .agg([col("ss_sales_price").sum().name("sum_sales")])?
        .drop(&["d_moy"])?
        .mutate([col("sum_sales")
            .mean()
            .over(WindowSpec::new().partition_by(["i_manager_id"]))
            .name("avg_monthly_sales")])?
        .filter([col("avg_monthly_sales")
            .gt(0)
            .ifelse(
                (col("sum_sales") - col("avg_monthly_sales")).abs() / col("avg_monthly_sales"),
                null(DataType::Float64),
            )
            .gt(0.1)])?
        .order_by(["i_manager_id", "avg_monthly_sales", "sum_sales"])?
        .limit(100, 0))
}

pub fn ds64(db: &Tpcds) -> Result<Table> {
    let (catalog_returns, date_dim, store, customer, item) =
        (&db.catalog_returns, &db.date_dim, &db.store, &db.customer, &db.item);
    let refund = || (col("cr_refunded_cash") + col("cr_reversed_charge") + col("cr_store_credit")).sum();
    let cs_ui = db
        .catalog_sales
        .inner_join(
            catalog_returns,
            [
                col("cs_item_sk").eq(catalog_returns.col("cr_item_sk")),
                col("cs_order_number").eq(catalog_returns.col("cr_order_number")),
            ],
        )?
        .group_by(["cs_item_sk"])
        .having([col("cs_ext_list_price").sum().gt(lit(2) * refund())])
        .agg([col("cs_ext_list_price").sum().name("sale"), refund().name("refund")])?;
    let d1 = date_dim.mutate([col("d_year").name("syear")])?;
    let d2 = date_dim.view().mutate([col("d_year").name("fsyear")])?;
    let d3 = date_dim.view().mutate([col("d_year").name("s2year")])?;
    let (cd1, cd2) = (&db.customer_demographics, db.customer_demographics.view());
    let (hd1, hd2) = (&db.household_demographics, db.household_demographics.view());
    let (ad1, ad2) = (&db.customer_address, db.customer_address.view());
    let (ib1, ib2) = (&db.income_band, db.income_band.view());
    let colors = ["purple", "burlywood", "indian", "spring", "floral", "medium"];
    let cross_sales = db
        .store_sales
        .inner_join(&db.store_returns, [("ss_item_sk", "sr_item_sk"), ("ss_ticket_number", "sr_ticket_number")])?
        .inner_join(&cs_ui, [col("ss_item_sk").eq(cs_ui.col("cs_item_sk"))])?
        .inner_join(customer, [col("ss_customer_sk").eq(customer.col("c_customer_sk"))])?
        .inner_join(&d1, [col("ss_sold_date_sk").eq(d1.col("d_date_sk"))])?
        .inner_join(&d2, [col("c_first_sales_date_sk").eq(d2.col("d_date_sk"))])?
        .inner_join(&d3, [col("c_first_shipto_date_sk").eq(d3.col("d_date_sk"))])?
        .inner_join(store, [col("ss_store_sk").eq(store.col("s_store_sk"))])?
        .inner_join(cd1, [col("ss_cdemo_sk").eq(cd1.col("cd_demo_sk"))])?
        .inner_join(
            &cd2,
            [
                col("c_current_cdemo_sk").eq(cd2.col("cd_demo_sk")),
                col("cd_marital_status").ne(cd2.col("cd_marital_status")),
            ],
        )?
        .inner_join(&db.promotion, [col("ss_promo_sk").eq(db.promotion.col("p_promo_sk"))])?
        .inner_join(hd1, [col("ss_hdemo_sk").eq(hd1.col("hd_demo_sk"))])?
        .inner_join(&hd2, [col("c_current_hdemo_sk").eq(hd2.col("hd_demo_sk"))])?
        .inner_join(ad1, [col("ss_addr_sk").eq(ad1.col("ca_address_sk"))])?
        .inner_join(&ad2, [col("c_current_addr_sk").eq(ad2.col("ca_address_sk"))])?
        .inner_join(ib1, [hd1.col("hd_income_band_sk").eq(ib1.col("ib_income_band_sk"))])?
        .inner_join(&ib2, [hd2.col("hd_income_band_sk").eq(ib2.col("ib_income_band_sk"))])?
        .inner_join(
            item,
            [
                col("ss_item_sk").eq(item.col("i_item_sk")),
                item.col("i_color").isin(strs(&colors)),
                item.col("i_current_price").between(64, 74),
                item.col("i_current_price").between(65, 79),
            ],
        )?
        .group_by([
            col("i_product_name").name("product_name"),
            col("i_item_sk").name("item_sk"),
            col("s_zip").name("store_zip"),
            col("s_store_name").name("store_name"),
            ad1.col("ca_street_number").name("b_street_number"),
            ad1.col("ca_street_name").name("b_street_name"),
            ad1.col("ca_city").name("b_city"),
            ad1.col("ca_zip").name("b_zip"),
            ad2.col("ca_street_number").name("c_street_number"),
            ad2.col("ca_street_name").name("c_street_name"),
            ad2.col("ca_city").name("c_city"),
            ad2.col("ca_zip").name("c_zip"),
            col("syear").name("syear"),
            col("fsyear").name("fsyear"),
            col("s2year").name("s2year"),
        ])
        .agg([
            count().name("cnt"),
            col("ss_wholesale_cost").sum().name("s1"),
            col("ss_list_price").sum().name("s2"),
            col("ss_coupon_amt").sum().name("s3"),
        ])?;
    let (cs1, cs2) = (&cross_sales, cross_sales.view());
    cs1.inner_join(
        &cs2,
        [
            JoinPred::from(("item_sk", "item_sk")),
            col("syear").eq(1999).into(),
            cs2.col("syear").eq(2000).into(),
            cs2.col("cnt").le(col("cnt")).into(),
            col("store_name").eq(cs2.col("store_name")).into(),
            col("store_zip").eq(cs2.col("store_zip")).into(),
        ],
    )?
    .order_by([cs1.col("product_name"), cs1.col("store_name"), cs2.col("cnt"), cs1.col("s1"), cs2.col("s2")])?
    .select([
        col("product_name"),
        col("store_name"),
        col("store_zip"),
        col("b_street_number"),
        col("b_street_name"),
        col("b_city"),
        col("b_zip"),
        col("c_street_number"),
        col("c_street_name"),
        col("c_city"),
        col("c_zip"),
        cs1.col("syear").name("cs1syear"),
        cs1.col("cnt").name("cs1cnt"),
        cs1.col("s1").name("s11"),
        cs1.col("s2").name("s21"),
        cs1.col("s3").name("s31"),
        cs2.col("s1").name("s12"),
        cs2.col("s2").name("s22"),
        cs2.col("s3").name("s32"),
        // the second year's own, after `s32`
        cs2.col("syear").name("syear"),
        cs2.col("cnt").name("cnt"),
    ])
}

pub fn ds65(db: &Tpcds) -> Result<Table> {
    let sa = db
        .store_sales
        .inner_join(
            &db.date_dim.filter([col("d_month_seq").between(1176, 1176 + 11)])?,
            [("ss_sold_date_sk", "d_date_sk")],
        )?
        .group_by(["ss_store_sk", "ss_item_sk"])
        .agg([col("ss_sales_price").sum().name("revenue")])?;
    let sb = sa.group_by(["ss_store_sk"]).agg([col("revenue").mean().name("ave")])?;
    let sc = sa.view();
    Ok(sb
        .inner_join(&sc, [JoinPred::from("ss_store_sk"), sc.col("revenue").le(lit(0.1) * sb.col("ave")).into()])?
        .inner_join(&db.store, [("ss_store_sk", "s_store_sk")])?
        .inner_join(&db.item, [("ss_item_sk", "i_item_sk")])?
        .select([
            col("s_store_name"),
            col("i_item_desc"),
            sc.col("revenue"),
            col("i_current_price"),
            col("i_wholesale_cost"),
            col("i_brand"),
        ])?
        .order_by([asc("s_store_name").nulls_first(), asc("i_item_desc").nulls_first()])?
        .limit(100, 0))
}

pub fn ds66(db: &Tpcds) -> Result<Table> {
    let (warehouse, date_dim, time_dim, ship_mode) = (&db.warehouse, &db.date_dim, &db.time_dim, &db.ship_mode);
    let places = ["w_warehouse_name", "w_warehouse_sq_ft", "w_city", "w_county", "w_state", "w_country"];
    let agg_sales_net_by_month = |sales: &Table, ns: &str, sold: &str, net: &str| -> Result<Table> {
        let c = |column: &str| sales.col(&format!("{ns}_{column}"));
        let quantity = || col(&format!("{ns}_quantity"));
        let by_month = |amount: &str, kind: &str| {
            let amount = col(&format!("{ns}_{amount}"));
            MONTHS
                .iter()
                .zip(1..)
                .map(|(month, i): (_, i64)| {
                    let total = (amount.clone() * quantity()).sum().filter_where(col("d_moy").eq(i)).fill_null(0);
                    total.name(&format!("{month}_{kind}"))
                })
                .collect::<Vec<_>>()
        };
        let by_month_and_place = sales
            .inner_join(warehouse, [c("warehouse_sk").eq(warehouse.col("w_warehouse_sk"))])?
            .inner_join(date_dim, [c("sold_date_sk").eq(date_dim.col("d_date_sk"))])?
            .inner_join(time_dim, [c("sold_time_sk").eq(time_dim.col("t_time_sk"))])?
            .inner_join(ship_mode, [c("ship_mode_sk").eq(ship_mode.col("sm_ship_mode_sk"))])?
            .filter([
                col("d_year").eq(2001),
                col("t_time").between(30838, 30838 + 28800),
                col("sm_carrier").isin(strs(&["DHL", "BARIAN"])),
            ])?
            .group_by(places.into_iter().chain(["d_year"]).collect::<Vec<_>>())
            .agg(by_month(sold, "sales").into_iter().chain(by_month(net, "net")).collect::<Vec<_>>())?
            .mutate([lit("DHL,BARIAN").name("ship_carriers")])?;
        // `d_year` as `year_`
        let renamed = all(&by_month_and_place).into_iter().map(|column| match column.output_name().as_str() {
            "d_year" => column.name("year_"),
            _ => column,
        });
        by_month_and_place.select(renamed.collect::<Vec<_>>())
    };
    let sum_of = |suffix: &str, per_sq_foot: bool| {
        MONTHS
            .iter()
            .map(|month| {
                let sales = col(&format!("{month}_{suffix}"));
                match per_sq_foot {
                    true => (sales / col("w_warehouse_sq_ft")).sum().name(&format!("{month}_sales_per_sq_foot")),
                    false => sales.sum().name(&format!("{month}_{suffix}")),
                }
            })
            .collect::<Vec<_>>()
    };
    let mut metrics = sum_of("sales", false);
    metrics.extend(sum_of("sales", true));
    metrics.extend(sum_of("net", false));
    Ok(agg_sales_net_by_month(&db.web_sales, "ws", "ext_sales_price", "net_paid")?
        .union(&agg_sales_net_by_month(&db.catalog_sales, "cs", "sales_price", "net_paid_inc_tax")?, false)?
        .group_by(places.into_iter().chain(["ship_carriers", "year_"]).collect::<Vec<_>>())
        .agg(metrics)?
        .order_by([asc("w_warehouse_name").nulls_first()])?
        .limit(100, 0))
}
