// SPDX-License-Identifier: Apache-2.0
// Adapted from Ibis (https://github.com/ibis-project/ibis), Copyright 2015 Ibis developers.
// Modified for ibis-rs; see NOTICE at the repository root.

//! TPC-DS queries 81 to 99.

use ibis_core::prelude::*;
use ibis_core::{JoinPred, Result, Table};

use super::{Query, Tpcds, all, days_between, first, n, strs};

pub const QUERIES: [(&str, Query); 18] = [
    ("ds81", ds81),
    ("ds82", ds82),
    ("ds83", ds83),
    ("ds84", ds84),
    ("ds85", ds85),
    ("ds87", ds87),
    ("ds88", ds88),
    ("ds89", ds89),
    ("ds90", ds90),
    ("ds91", ds91),
    ("ds92", ds92),
    ("ds93", ds93),
    ("ds94", ds94),
    ("ds95", ds95),
    ("ds96", ds96),
    ("ds97", ds97),
    ("ds98", ds98),
    ("ds99", ds99),
];

pub fn ds81(db: &Tpcds) -> Result<Table> {
    let customer_address = &db.customer_address;
    let customer_total_return = db
        .catalog_returns
        .inner_join(&db.date_dim, [("cr_returned_date_sk", "d_date_sk")])?
        .inner_join(customer_address, [("cr_returning_addr_sk", "ca_address_sk")])?
        .filter([col("d_year").eq(2000)])?
        .group_by([col("cr_returning_customer_sk").name("ctr_customer_sk"), col("ca_state").name("ctr_state")])
        .agg([col("cr_return_amt_inc_tax").sum().name("ctr_total_return")])?;
    let ctr2 = customer_total_return.view();
    let ctr1 = customer_total_return
        .inner_join(&db.customer, [("ctr_customer_sk", "c_customer_sk")])?
        .inner_join(customer_address, [("c_current_addr_sk", "ca_address_sk")])?;
    let mean = ctr2.filter([ctr1.col("ctr_state").eq(ctr2.col("ctr_state"))])?.col("ctr_total_return").mean();
    let found = ctr1.filter([ctr1.col("ctr_total_return").gt(mean * 1.2), col("ca_state").eq(lit("GA"))])?.select([
        "c_customer_id",
        "c_salutation",
        "c_first_name",
        "c_last_name",
        "ca_street_number",
        "ca_street_name",
        "ca_street_type",
        "ca_suite_number",
        "ca_city",
        "ca_county",
        "ca_state",
        "ca_zip",
        "ca_country",
        "ca_gmt_offset",
        "ca_location_type",
        "ctr_total_return",
    ])?;
    Ok(found.order_by(all(&found))?.limit(100, 0))
}

pub fn ds82(db: &Tpcds) -> Result<Table> {
    Ok(db
        .inventory
        .inner_join(&db.item, [("inv_item_sk", "i_item_sk")])?
        .inner_join(&db.date_dim, [("inv_date_sk", "d_date_sk")])?
        .inner_join(&db.store_sales, [("i_item_sk", "ss_item_sk")])?
        .filter([
            col("i_current_price").between(62, 62 + 30),
            col("d_date").between(date("2000-05-25"), date("2000-07-24")),
            col("i_manufact_id").isin([129, 270, 821, 423]),
            col("inv_quantity_on_hand").between(100, 500),
        ])?
        .select(["i_item_id", "i_item_desc", "i_current_price"])?
        .distinct()
        .order_by(["i_item_id"])?
        .limit(100, 0))
}

pub fn ds83(db: &Tpcds) -> Result<Table> {
    let date_dim = &db.date_dim;
    let dates = ["2000-06-30", "2000-09-27", "2000-11-17"].map(date);
    let weeks = date_dim.filter([col("d_date").isin(dates)])?;
    let days = date_dim.filter([col("d_week_seq").isin_col(weeks.col("d_week_seq"))])?;
    let items = |returns: &Table, prefix: &str| -> Result<Table> {
        returns
            .inner_join(&db.item, [(format!("{prefix}_item_sk").as_str(), "i_item_sk")])?
            .inner_join(
                &date_dim.filter([col("d_date").isin_col(days.col("d_date"))])?,
                [(format!("{prefix}_returned_date_sk").as_str(), "d_date_sk")],
            )?
            .group_by([col("i_item_id").name("item_id")])
            .agg([col(&format!("{prefix}_return_quantity")).sum().name(&format!("{prefix}_item_qty"))])
    };
    let total = || col("sr_item_qty") + col("cr_item_qty") + col("wr_item_qty");
    let dev = |qty: &str| (col(qty) * 1.0000) / total() / 3.0000 * 100;
    Ok(items(&db.store_returns, "sr")?
        .inner_join(&items(&db.catalog_returns, "cr")?, ["item_id"])?
        .inner_join(&items(&db.web_returns, "wr")?, ["item_id"])?
        .select([
            col("item_id"),
            col("sr_item_qty"),
            dev("sr_item_qty").name("sr_dev"),
            col("cr_item_qty"),
            dev("cr_item_qty").name("cr_dev"),
            col("wr_item_qty"),
            dev("wr_item_qty").name("wr_dev"),
            (total() / 3.0).name("average"),
        ])?
        .order_by([asc("item_id").nulls_first(), asc("sr_item_qty").nulls_first()])?
        .limit(100, 0))
}

pub fn ds84(db: &Tpcds) -> Result<Table> {
    let customer = &db.customer;
    let or_empty = |column: &str| coalesce([customer.col(column), lit("")]);
    Ok(customer
        .inner_join(&db.customer_address, [("c_current_addr_sk", "ca_address_sk")])?
        .inner_join(&db.customer_demographics, [("c_current_cdemo_sk", "cd_demo_sk")])?
        .inner_join(&db.household_demographics, [("c_current_hdemo_sk", "hd_demo_sk")])?
        .inner_join(&db.income_band, [("hd_income_band_sk", "ib_income_band_sk")])?
        .inner_join(&db.store_returns, [("cd_demo_sk", "sr_cdemo_sk")])?
        .filter([
            col("ca_city").eq(lit("Edgewood")),
            col("c_current_addr_sk").eq(col("ca_address_sk")),
            col("ib_lower_bound").ge(38128),
            col("ib_upper_bound").le(38128 + 50000),
            col("ib_income_band_sk").eq(col("hd_income_band_sk")),
            col("cd_demo_sk").eq(col("c_current_cdemo_sk")),
            col("hd_demo_sk").eq(col("c_current_hdemo_sk")),
            col("sr_cdemo_sk").eq(col("cd_demo_sk")),
        ])?
        .select([
            customer.col("c_customer_id").name("customer_id"),
            or_empty("c_last_name").concat([lit(", ")]).concat([or_empty("c_first_name")]).name("customername"),
        ])?
        .order_by([asc("customer_id").nulls_first()])?
        .limit(100, 0))
}

pub fn ds85(db: &Tpcds) -> Result<Table> {
    let (cd1, cd2) = (&db.customer_demographics, db.customer_demographics.view());
    let same = |column: &str, value: &str| cd1.col(column).eq(lit(value)) & cd1.col(column).eq(cd2.col(column));
    let household = |marital: &str, education: &str, low: f64, high: f64| {
        same("cd_marital_status", marital)
            & same("cd_education_status", education)
            & col("ws_sales_price").between(low, high)
    };
    let profit = |states: [&str; 3], low: i64, high: i64| {
        col("ca_country").eq(lit("United States"))
            & col("ca_state").isin(strs(&states))
            & col("ws_net_profit").between(low, high)
    };
    let reasons = db
        .web_sales
        .inner_join(&db.web_returns, [("ws_item_sk", "wr_item_sk"), ("ws_order_number", "wr_order_number")])?
        .inner_join(&db.web_page, [("ws_web_page_sk", "wp_web_page_sk")])?
        .inner_join(cd1, [("wr_refunded_cdemo_sk", "cd_demo_sk")])?
        .inner_join(&cd2, [("wr_returning_cdemo_sk", "cd_demo_sk")])?
        .inner_join(&db.customer_address, [("wr_refunded_addr_sk", "ca_address_sk")])?
        .inner_join(&db.date_dim, [("ws_sold_date_sk", "d_date_sk")])?
        .inner_join(&db.reason, [("wr_reason_sk", "r_reason_sk")])?
        .filter([
            col("d_year").eq(2000),
            household("M", "Advanced Degree", 100.00, 150.00)
                | household("S", "College", 50.00, 100.00)
                | household("W", "2 yr Degree", 150.00, 200.00),
            profit(["IN", "OH", "NJ"], 100, 200)
                | profit(["WI", "CT", "KY"], 150, 300)
                | profit(["LA", "IA", "AR"], 50, 250),
        ])?
        .group_by(["r_reason_desc"])
        .agg([
            col("ws_quantity").mean().name("avg1"),
            col("wr_refunded_cash").mean().name("avg2"),
            col("wr_fee").mean().name("avg3"),
        ])?
        // the reason first
        .select([first(col("r_reason_desc"), 20).name("short_reason_desc"), col("avg1"), col("avg2"), col("avg3")])?;
    Ok(reasons.order_by(all(&reasons))?.limit(100, 0))
}

pub fn ds87(db: &Tpcds) -> Result<Table> {
    let cust = |sales: &Table, sold_date_sk: &str, customer_sk: &str| -> Result<Table> {
        Ok(sales
            .inner_join(&db.date_dim, [(sold_date_sk, "d_date_sk")])?
            .inner_join(&db.customer, [(customer_sk, "c_customer_sk")])?
            .filter([col("d_month_seq").between(1200, 1200 + 11)])?
            .select(["c_last_name", "c_first_name", "d_date"])?
            .distinct())
    };
    cust(&db.store_sales, "ss_sold_date_sk", "ss_customer_sk")?
        .difference(&cust(&db.catalog_sales, "cs_sold_date_sk", "cs_bill_customer_sk")?, true)?
        .difference(&cust(&db.web_sales, "ws_sold_date_sk", "ws_bill_customer_sk")?, true)?
        .aggregate([count().name("num_cool")])
}

pub fn ds88(db: &Tpcds) -> Result<Table> {
    // the sales of a half hour: its first if `from` is 0, its second if 30
    let s = |hour: i64, from: i64| -> Result<Table> {
        let (minutes, name) = match from {
            30 => (col("t_minute").ge(30), format!("h{hour}_30_to_{}", hour + 1)),
            _ => (col("t_minute").lt(30), format!("h{hour}_to_{hour}_30")),
        };
        let household =
            |dependents: i64| col("hd_dep_count").eq(dependents) & col("hd_vehicle_count").le(dependents + 2);
        db.store_sales
            .inner_join(&db.household_demographics, [("ss_hdemo_sk", "hd_demo_sk")])?
            .inner_join(&db.time_dim, [("ss_sold_time_sk", "t_time_sk")])?
            .inner_join(&db.store, [("ss_store_sk", "s_store_sk")])?
            .filter([
                col("t_hour").eq(hour),
                minutes,
                household(4) | household(2) | household(0),
                col("s_store_name").eq(lit("ese")),
            ])?
            .aggregate([count().name(&name)])
    };
    let rest = [(9, 0), (9, 30), (10, 0), (10, 30), (11, 0), (11, 30), (12, 0)];
    rest.into_iter().try_fold(s(8, 30)?, |all, (hour, from)| all.cross_join(&s(hour, from)?))
}

pub fn ds89(db: &Tpcds) -> Result<Table> {
    let of = |categories: [&str; 3], classes: [&str; 3]| {
        col("i_category").isin(strs(&categories)) & col("i_class").isin(strs(&classes))
    };
    let brand_at_store = ["i_category", "i_brand", "s_store_name", "s_company_name"];
    Ok(db
        .item
        .inner_join(&db.store_sales, [("i_item_sk", "ss_item_sk")])?
        .inner_join(&db.date_dim, [("ss_sold_date_sk", "d_date_sk")])?
        .inner_join(&db.store, [("ss_store_sk", "s_store_sk")])?
        .filter([
            col("d_year").eq(1999),
            of(["Books", "Electronics", "Sports"], ["computers", "stereo", "football"])
                | of(["Men", "Jewelry", "Women"], ["shirts", "birdal", "dresses"]),
        ])?
        .group_by(["i_category", "i_class", "i_brand", "s_store_name", "s_company_name", "d_moy"])
        .agg([col("ss_sales_price").sum().name("sum_sales")])?
        .mutate([col("sum_sales")
            .mean()
            .over(WindowSpec::new().partition_by(brand_at_store))
            .name("avg_monthly_sales")])?
        .filter([col("avg_monthly_sales")
            .ne(0)
            .ifelse(
                (col("sum_sales") - col("avg_monthly_sales")).abs() / col("avg_monthly_sales"),
                null(DataType::Float64),
            )
            .gt(0.1)])?
        .order_by([
            asc(col("sum_sales") - col("avg_monthly_sales")),
            asc("s_store_name"),
            // the first nine columns, which is all of them, but the store's name
            asc("i_category"),
            asc("i_class"),
            asc("i_brand"),
            asc("s_company_name"),
            asc("d_moy"),
            asc("sum_sales"),
            asc("avg_monthly_sales"),
        ])?
        .limit(100, 0))
}

pub fn ds90(db: &Tpcds) -> Result<Table> {
    let am_pm = |hour: i64, name: &str| -> Result<Table> {
        db.web_sales
            .inner_join(&db.household_demographics, [("ws_ship_hdemo_sk", "hd_demo_sk")])?
            .inner_join(&db.time_dim, [("ws_sold_time_sk", "t_time_sk")])?
            .inner_join(&db.web_page, [("ws_web_page_sk", "wp_web_page_sk")])?
            .filter([
                col("t_hour").between(hour, hour + 1),
                col("hd_dep_count").eq(6),
                col("wp_char_count").between(5000, 5200),
            ])?
            .aggregate([count().name(name)])
    };
    let decimal = |column: &str| col(column).cast(DataType::Decimal { precision: 15, scale: 4 });
    Ok(am_pm(8, "amc")?
        .cross_join(&am_pm(19, "pmc")?)?
        .select([(decimal("amc") / decimal("pmc").nullif(0)).name("am_pm_ratio")])?
        .order_by(["am_pm_ratio"])?
        .limit(100, 0))
}

pub fn ds91(db: &Tpcds) -> Result<Table> {
    db.call_center
        .inner_join(&db.catalog_returns, [("cc_call_center_sk", "cr_call_center_sk")])?
        .inner_join(&db.date_dim, [("cr_returned_date_sk", "d_date_sk")])?
        .inner_join(&db.customer, [("cr_returning_customer_sk", "c_customer_sk")])?
        .inner_join(&db.customer_demographics, [("c_current_cdemo_sk", "cd_demo_sk")])?
        .inner_join(&db.household_demographics, [("c_current_hdemo_sk", "hd_demo_sk")])?
        .inner_join(&db.customer_address, [("c_current_addr_sk", "ca_address_sk")])?
        .filter([
            col("d_year").eq(1998),
            col("d_moy").eq(11),
            (col("cd_marital_status").eq(lit("M")) & col("cd_education_status").eq(lit("Unknown")))
                | (col("cd_marital_status").eq(lit("M")) & col("cd_education_status").eq(lit("Advanced Degree"))),
            col("hd_buy_potential").like("Unknown%"),
            col("ca_gmt_offset").eq(-7),
        ])?
        .group_by([
            col("cc_call_center_id").name("Call_Center"),
            col("cc_name").name("Call_Center_Name"),
            col("cc_manager").name("Manager"),
            col("cd_marital_status").name("ms"),
            col("cd_education_status").name("es"),
        ])
        .agg([col("cr_net_loss").sum().name("Returns_Loss")])?
        .drop(&["ms", "es"])?
        .order_by([desc("Returns_Loss")])
}

pub fn ds92(db: &Tpcds) -> Result<Table> {
    let (web_sales, date_dim) = (&db.web_sales, &db.date_dim);
    let in_range = || col("d_date").between(date("2000-01-07"), date("2000-04-26"));
    let t = web_sales
        .inner_join(&db.item, [("ws_item_sk", "i_item_sk")])?
        .inner_join(date_dim, [("ws_sold_date_sk", "d_date_sk")])?;
    let mean = web_sales
        .inner_join(date_dim, [("ws_sold_date_sk", "d_date_sk")])?
        .filter([t.col("i_item_sk").eq(col("ws_item_sk")), in_range()])?
        .col("ws_ext_discount_amt")
        .mean();
    Ok(t.filter([col("i_manufact_id").eq(350), in_range(), t.col("ws_ext_discount_amt").gt(mean * 1.3)])?
        .aggregate([col("ws_ext_discount_amt").sum().name("Excess Discount Amount")])?
        .order_by(["Excess Discount Amount"])?
        .limit(100, 0))
}

pub fn ds93(db: &Tpcds) -> Result<Table> {
    let t = db
        .store_sales
        .left_join(&db.store_returns, [("ss_item_sk", "sr_item_sk"), ("ss_ticket_number", "sr_ticket_number")])?
        .inner_join(&db.reason, [("sr_reason_sk", "r_reason_sk")])?
        .filter([col("r_reason_desc").eq(lit("reason 28"))])?
        .select([
            col("ss_item_sk"),
            col("ss_ticket_number"),
            col("ss_customer_sk"),
            col("sr_return_quantity")
                .notnull()
                .ifelse(
                    (col("ss_quantity") - col("sr_return_quantity")) * col("ss_sales_price"),
                    col("ss_quantity") * col("ss_sales_price"),
                )
                .name("act_sales"),
        ])?;
    Ok(t.group_by(["ss_customer_sk"])
        .agg([col("act_sales").sum().name("sumsales")])?
        .order_by([asc("sumsales").nulls_first(), asc("ss_customer_sk").nulls_first()])?
        .limit(100, 0))
}

/// The three totals queries 94 and 95 end in.
fn order_totals(orders: &Table) -> Result<Table> {
    Ok(orders
        .aggregate([
            col("ws_order_number").nunique().name("order count"),
            col("ws_ext_ship_cost").sum().name("total shipping cost"),
            col("ws_net_profit").sum().name("total net profit"),
        ])?
        .order_by(["order count"])?
        .limit(100, 0))
}

pub fn ds94(db: &Tpcds) -> Result<Table> {
    let (web_sales, web_returns) = (&db.web_sales, &db.web_returns);
    let ws1 = web_sales
        .inner_join(&db.date_dim, [("ws_ship_date_sk", "d_date_sk")])?
        .inner_join(&db.customer_address, [("ws_ship_addr_sk", "ca_address_sk")])?
        .inner_join(&db.web_site, [("ws_web_site_sk", "web_site_sk")])?;
    let others = web_sales.view();
    let other_warehouses = others.filter([
        ws1.col("ws_order_number").eq(others.col("ws_order_number")),
        ws1.col("ws_warehouse_sk").ne(others.col("ws_warehouse_sk")),
    ])?;
    let returns = web_returns.filter([ws1.col("ws_order_number").eq(web_returns.col("wr_order_number"))])?;
    order_totals(&ws1.filter([
        col("ca_state").eq(lit("IL")),
        col("web_company_name").eq(lit("pri")),
        col("d_date").between(date("1999-02-01"), date("1999-04-02")),
        n(&other_warehouses)?.gt(0),
        n(&returns)?.eq(0),
    ])?)
}

pub fn ds95(db: &Tpcds) -> Result<Table> {
    let web_sales = &db.web_sales;
    let (ws1, ws2) = (web_sales.view(), web_sales.view());
    let ws_wh = ws1
        .inner_join(
            &ws2,
            [JoinPred::from("ws_order_number"), ws1.col("ws_warehouse_sk").ne(ws2.col("ws_warehouse_sk")).into()],
        )?
        .select([
            ws1.col("ws_order_number"),
            ws1.col("ws_warehouse_sk").name("wh1"),
            ws2.col("ws_warehouse_sk").name("wh2"),
        ])?;
    let returned = db.web_returns.inner_join(&ws_wh, [("wr_order_number", "ws_order_number")])?;
    order_totals(
        &web_sales
            .inner_join(&db.date_dim, [("ws_ship_date_sk", "d_date_sk")])?
            .inner_join(&db.customer_address, [("ws_ship_addr_sk", "ca_address_sk")])?
            .inner_join(&db.web_site, [("ws_web_site_sk", "web_site_sk")])?
            .filter([
                col("d_date").between(date("1999-02-01"), date("1999-04-02")),
                col("ca_state").eq(lit("IL")),
                col("web_company_name").eq(lit("pri")),
                col("ws_order_number").isin_col(ws_wh.col("ws_order_number")),
                col("ws_order_number").isin_col(returned.col("wr_order_number")),
            ])?,
    )
}

pub fn ds96(db: &Tpcds) -> Result<Table> {
    let (store_sales, household_demographics, time_dim, store) =
        (&db.store_sales, &db.household_demographics, &db.time_dim, &db.store);
    Ok(store_sales
        .inner_join(household_demographics, [("ss_hdemo_sk", "hd_demo_sk")])?
        .inner_join(time_dim, [("ss_sold_time_sk", "t_time_sk")])?
        .inner_join(store, [("ss_store_sk", "s_store_sk")])?
        .filter([store_sales.col("ss_sold_time_sk").eq(time_dim.col("t_time_sk"))
            & store_sales.col("ss_hdemo_sk").eq(household_demographics.col("hd_demo_sk"))
            & store_sales.col("ss_store_sk").eq(store.col("s_store_sk"))
            & time_dim.col("t_hour").eq(20)
            & time_dim.col("t_minute").ge(30)
            & household_demographics.col("hd_dep_count").eq(7)
            & store.col("s_store_name").eq(lit("ese"))])?
        .aggregate([count().name("cnt")])?
        .order_by(["cnt"])?
        .limit(100, 0))
}

pub fn ds97(db: &Tpcds) -> Result<Table> {
    let bought = |sales: &Table, sold: &str, customer: &str, item: &str| -> Result<Table> {
        Ok(sales
            .inner_join(&db.date_dim, [(sold, "d_date_sk")])?
            .filter([col("d_month_seq").between(1200, 1200 + 11)])?
            .select([col(customer).name("customer_sk"), col(item).name("item_sk")])?
            .distinct())
    };
    let ssci = bought(&db.store_sales, "ss_sold_date_sk", "ss_customer_sk", "ss_item_sk")?;
    let csci = bought(&db.catalog_sales, "cs_sold_date_sk", "cs_bill_customer_sk", "cs_item_sk")?;
    let (store, catalog) = (|| ssci.col("customer_sk"), || csci.col("customer_sk"));
    Ok(ssci
        .join(&csci, ["customer_sk", "item_sk"], JoinKind::Outer)?
        .aggregate([
            (store().notnull() & catalog().isnull()).ifelse(1, 0).sum().name("store_only"),
            (store().isnull() & catalog().notnull()).ifelse(1, 0).sum().name("catalog_only"),
            (store().notnull() & catalog().notnull()).ifelse(1, 0).sum().name("store_and_catalog"),
        ])?
        .limit(100, 0))
}

pub fn ds98(db: &Tpcds) -> Result<Table> {
    let keys = ["i_category", "i_class", "i_item_id", "i_item_desc", "revenueratio"];
    db.store_sales
        .inner_join(&db.item, [("ss_item_sk", "i_item_sk")])?
        .inner_join(&db.date_dim, [("ss_sold_date_sk", "d_date_sk")])?
        .filter([
            col("i_category").isin(strs(&["Sports", "Books", "Home"])),
            col("d_date").between(date("1999-02-22"), date("1999-03-24")),
        ])?
        .group_by(["i_item_id", "i_item_desc", "i_category", "i_class", "i_current_price"])
        .agg([col("ss_ext_sales_price").sum().name("itemrevenue")])?
        .mutate([(col("itemrevenue") * 100.0000
            / col("itemrevenue").sum().over(WindowSpec::new().partition_by(["i_class"])))
        .name("revenueratio")])?
        .order_by(keys.map(|key| asc(key).nulls_first()))
}

pub fn ds99(db: &Tpcds) -> Result<Table> {
    let sq1 = db.warehouse.mutate([first(col("w_warehouse_name"), 20).name("w_substr")])?;
    Ok(db
        .catalog_sales
        .inner_join(&sq1, [("cs_warehouse_sk", "w_warehouse_sk")])?
        .inner_join(&db.ship_mode, [("cs_ship_mode_sk", "sm_ship_mode_sk")])?
        .inner_join(&db.call_center, [("cs_call_center_sk", "cc_call_center_sk")])?
        .inner_join(&db.date_dim, [("cs_ship_date_sk", "d_date_sk")])?
        .filter([col("d_month_seq").between(1200, 1200 + 11)])?
        .group_by([col("w_substr"), col("sm_type"), col("cc_name").lower().name("cc_name_lower")])
        .agg(days_between("cs_sold_date_sk", "cs_ship_date_sk"))?
        .order_by(["w_substr", "sm_type", "cc_name_lower"].map(|key| asc(key).nulls_first()))?
        .limit(100, 0))
}
