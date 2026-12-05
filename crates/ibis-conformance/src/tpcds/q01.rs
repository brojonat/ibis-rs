// SPDX-License-Identifier: Apache-2.0
// Adapted from Ibis (https://github.com/ibis-project/ibis), Copyright 2015 Ibis developers.
// Modified for ibis-rs; see NOTICE at the repository root.

//! TPC-DS queries 1 to 13.

use ibis_core::prelude::*;
use ibis_core::{Result, Table};

use super::lists::ZIP_CODES;
use super::{Query, Tpcds, all, n, strs};

pub const QUERIES: [(&str, Query); 12] = [
    ("ds01", ds01),
    ("ds02", ds02),
    ("ds03", ds03),
    ("ds04", ds04),
    ("ds06", ds06),
    ("ds07", ds07),
    ("ds08", ds08),
    ("ds09", ds09),
    ("ds10", ds10),
    ("ds11", ds11),
    ("ds12", ds12),
    ("ds13", ds13),
];

pub fn ds01(db: &Tpcds) -> Result<Table> {
    let (store_returns, date_dim, store, customer) = (&db.store_returns, &db.date_dim, &db.store, &db.customer);
    let customer_total_return = store_returns
        .inner_join(&date_dim.filter([col("d_year").eq(2000)])?, [("sr_returned_date_sk", "d_date_sk")])?
        .group_by([col("sr_customer_sk").name("ctr_customer_sk"), col("sr_store_sk").name("ctr_store_sk")])
        .agg([col("sr_return_amt").sum().name("ctr_total_return")])?;
    let ctr2 = customer_total_return.view();
    let t = customer_total_return
        .inner_join(&store.filter([col("s_state").eq(lit("TN"))])?, [("ctr_store_sk", "s_store_sk")])?
        .inner_join(customer, [col("ctr_customer_sk").eq(customer.col("c_customer_sk"))])?;
    let mean = ctr2.filter([t.col("ctr_store_sk").eq(ctr2.col("ctr_store_sk"))])?.col("ctr_total_return").mean();
    Ok(t.filter([t.col("ctr_total_return").gt(mean * 1.2)])?
        .select(["c_customer_id"])?
        .order_by(["c_customer_id"])?
        .limit(100, 0))
}

pub fn ds02(db: &Tpcds) -> Result<Table> {
    let (web_sales, catalog_sales, date_dim) = (&db.web_sales, &db.catalog_sales, &db.date_dim);
    let wscs = web_sales
        .select([col("ws_sold_date_sk").name("sold_date_sk"), col("ws_ext_sales_price").name("sales_price")])?
        .union(
            &catalog_sales
                .select([col("cs_sold_date_sk").name("sold_date_sk"), col("cs_ext_sales_price").name("sales_price")])?,
            false,
        )?;

    // start on Sunday
    let days = [
        ("sun", "Sunday"),
        ("mon", "Monday"),
        ("tue", "Tuesday"),
        ("wed", "Wednesday"),
        ("thu", "Thursday"),
        ("fri", "Friday"),
        ("sat", "Saturday"),
    ];

    let wswscs = wscs
        .inner_join(date_dim, [col("sold_date_sk").eq(date_dim.col("d_date_sk"))])?
        .group_by(["d_week_seq"])
        .agg(days.map(|(abbr, name)| {
            col("sales_price").sum().filter_where(col("d_day_name").eq(lit(name))).name(&format!("{abbr}_sales"))
        }))?;

    let year = |year: i64, n: &str| -> Result<Table> {
        let mut columns = vec![wswscs.col("d_week_seq").name(&format!("d_week_seq{n}"))];
        columns.extend(days.map(|(abbr, _)| col(&format!("{abbr}_sales")).name(&format!("{abbr}_sales{n}"))));
        wswscs.inner_join(&date_dim.filter([col("d_year").eq(year)])?, ["d_week_seq"])?.select(columns)
    };
    let (y, z) = (year(2001, "1")?, year(2001 + 1, "2")?);
    let ratios = days.iter().enumerate().map(|(i, (abbr, _))| {
        (col(&format!("{abbr}_sales1")) / col(&format!("{abbr}_sales2"))).round(Some(2)).name(&format!("r{}", i + 1))
    });
    y.inner_join(&z, [y.col("d_week_seq1").eq(z.col("d_week_seq2") - 53)])?
        .select(std::iter::once(col("d_week_seq1")).chain(ratios).collect::<Vec<_>>())?
        .order_by(["d_week_seq1"])
}

pub fn ds03(db: &Tpcds) -> Result<Table> {
    let (date_dim, store_sales, item) = (&db.date_dim, &db.store_sales, &db.item);
    Ok(date_dim
        .inner_join(store_sales, [date_dim.col("d_date_sk").eq(store_sales.col("ss_sold_date_sk"))])?
        .inner_join(item, [store_sales.col("ss_item_sk").eq(item.col("i_item_sk"))])?
        .filter([col("i_manufact_id").eq(128), col("d_moy").eq(11)])?
        .group_by([col("d_year"), col("i_brand_id").name("brand_id"), col("i_brand").name("brand")])
        .agg([col("ss_ext_sales_price").sum().name("sum_agg")])?
        .order_by([asc("d_year"), desc("sum_agg"), asc("brand_id")])?
        .limit(100, 0))
}

/// The customer columns queries 4, 11 and 74 group by, under the names
/// they give them.
pub(super) fn customer_keys() -> Vec<Expr> {
    vec![
        col("c_customer_id").name("customer_id"),
        col("c_first_name").name("customer_first_name"),
        col("c_last_name").name("customer_last_name"),
        col("c_preferred_cust_flag").name("customer_preferred_cust_flag"),
        col("c_birth_country").name("customer_birth_country"),
        col("c_login").name("customer_login"),
        col("c_email_address").name("customer_email_address"),
        col("d_year").name("dyear"),
    ]
}

pub fn ds04(db: &Tpcds) -> Result<Table> {
    let (customer, date_dim) = (&db.customer, &db.date_dim);
    let profile = |sales: &Table, name: &str| -> Result<Table> {
        let char = &name[..1];
        let prefix = match char {
            "w" => "ws_bill",
            "c" => "cs_bill",
            _ => "ss",
        };
        let c = |column: &str| col(&format!("{char}s_{column}"));
        customer
            .inner_join(sales, [customer.col("c_customer_sk").eq(sales.col(&format!("{prefix}_customer_sk")))])?
            .inner_join(date_dim, [sales.col(&format!("{char}s_sold_date_sk")).eq(date_dim.col("d_date_sk"))])?
            .group_by(customer_keys())
            .agg([(((c("ext_list_price") - c("ext_wholesale_cost") - c("ext_discount_amt")) + c("ext_sales_price"))
                / 2)
            .sum()
            .name("year_total")])?
            // (a constant among the metrics in Ibis)
            .mutate([lit(char).name("sale_type")])
    };

    let year_total = profile(&db.store_sales, "store_sales")?
        .union(&profile(&db.catalog_sales, "catalog_sales")?, false)?
        .union(&profile(&db.web_sales, "web_sales")?, false)?;

    let first = |t: Table, sale_type: &str| {
        t.filter([col("sale_type").eq(lit(sale_type)), col("dyear").eq(2001), col("year_total").gt(0)])
    };
    let second =
        |sale_type: &str| year_total.view().filter([col("sale_type").eq(lit(sale_type)), col("dyear").eq(2001 + 1)]);
    let t_s_firstyear = first(year_total.clone(), "s")?;
    let t_s_secyear = second("s")?;
    let t_c_firstyear = first(year_total.view(), "c")?;
    let t_c_secyear = second("c")?;
    let t_w_firstyear = first(year_total.view(), "w")?;
    let t_w_secyear = second("w")?;
    let growth = |first: &Table, second: &Table| {
        first
            .col("year_total")
            .gt(0)
            .ifelse(second.col("year_total") / first.col("year_total"), null(DataType::Float64))
    };
    let id = |t: &Table| t_s_firstyear.col("customer_id").eq(t.col("customer_id"));
    let joined = t_s_firstyear
        .inner_join(&t_s_secyear, ["customer_id"])?
        .inner_join(&t_c_secyear, [id(&t_c_secyear)])?
        .inner_join(
            &t_c_firstyear,
            [id(&t_c_firstyear), growth(&t_c_firstyear, &t_c_secyear).gt(growth(&t_s_firstyear, &t_s_secyear))],
        )?
        .inner_join(&t_w_firstyear, [id(&t_w_firstyear)])?
        .inner_join(
            &t_w_secyear,
            [id(&t_w_secyear), growth(&t_c_firstyear, &t_c_secyear).gt(growth(&t_w_firstyear, &t_w_secyear))],
        )?
        .select([
            t_s_secyear.col("customer_id"),
            t_s_secyear.col("customer_first_name"),
            t_s_secyear.col("customer_last_name"),
            t_s_secyear.col("customer_preferred_cust_flag"),
        ])?;
    Ok(joined.order_by(all(&joined))?.limit(100, 0))
}

pub fn ds06(db: &Tpcds) -> Result<Table> {
    let (customer_address, customer, store_sales, date_dim, item) =
        (&db.customer_address, &db.customer, &db.store_sales, &db.date_dim, &db.item);
    let month_seq = date_dim
        .filter([col("d_year").eq(2001), col("d_moy").eq(1)])?
        .select(["d_month_seq"])?
        .distinct()
        .as_scalar()?;
    let i = customer_address
        .inner_join(customer, [customer_address.col("ca_address_sk").eq(customer.col("c_current_addr_sk"))])?
        .inner_join(store_sales, [customer.col("c_customer_sk").eq(store_sales.col("ss_customer_sk"))])?
        .inner_join(date_dim, [store_sales.col("ss_sold_date_sk").eq(date_dim.col("d_date_sk"))])?
        .inner_join(item, [store_sales.col("ss_item_sk").eq(item.col("i_item_sk"))])?;
    let j = item.view();
    let mean = j
        .filter([j.col("i_category").eq(i.col("i_category"))])?
        .aggregate([j.col("i_current_price").mean().name("mean")])?
        .as_scalar()?;
    Ok(i.filter([date_dim.col("d_month_seq").eq(month_seq), i.col("i_current_price").gt(lit(1.2) * mean)])?
        .group_by([col("ca_state").name("state")])
        .having([count().ge(10)])
        .agg([count().name("cnt")])?
        .order_by([asc("cnt").nulls_first(), asc("state").nulls_first()])?
        .limit(100, 0))
}

pub fn ds07(db: &Tpcds) -> Result<Table> {
    Ok(db
        .store_sales
        .inner_join(&db.date_dim, [("ss_sold_date_sk", "d_date_sk")])?
        .inner_join(&db.item, [("ss_item_sk", "i_item_sk")])?
        .inner_join(&db.customer_demographics, [("ss_cdemo_sk", "cd_demo_sk")])?
        .inner_join(&db.promotion, [("ss_promo_sk", "p_promo_sk")])?
        .filter([
            col("cd_gender").eq(lit("M")),
            col("cd_marital_status").eq(lit("S")),
            col("cd_education_status").eq(lit("College")),
            col("p_channel_email").eq(lit("N")) | col("p_channel_event").eq(lit("N")),
            col("d_year").eq(2000),
        ])?
        .group_by(["i_item_id"])
        .agg([
            col("ss_quantity").mean().name("agg1"),
            col("ss_list_price").mean().name("agg2"),
            col("ss_coupon_amt").mean().name("agg3"),
            col("ss_sales_price").mean().name("agg4"),
        ])?
        .order_by(["i_item_id"])?
        .limit(100, 0))
}

pub fn ds08(db: &Tpcds) -> Result<Table> {
    let (store_sales, date_dim, store, customer_address, customer) =
        (&db.store_sales, &db.date_dim, &db.store, &db.customer_address, &db.customer);
    let first = |column: Expr, n: i64| column.substr(0, Some(lit(n)));
    let zip = || first(col("ca_zip"), 5).name("ca_zip");
    let v1 = customer_address.select([zip()])?.filter([col("ca_zip").isin(strs(&ZIP_CODES))])?.intersect(
        &customer_address
            .inner_join(
                &customer.filter([col("c_preferred_cust_flag").eq(lit("Y"))])?,
                [("ca_address_sk", "c_current_addr_sk")],
            )?
            .group_by(["ca_zip"])
            .having([count().gt(10)])
            .agg(Vec::<Expr>::new())?
            .select([zip()])?,
        true,
    )?;
    store_sales
        .inner_join(
            &date_dim.filter([col("d_qoy").eq(2), col("d_year").eq(1998)])?,
            [("ss_sold_date_sk", "d_date_sk")],
        )?
        .inner_join(store, [("ss_store_sk", "s_store_sk")])?
        .inner_join(&v1, [first(store.col("s_zip"), 2).eq(first(v1.col("ca_zip"), 2))])?
        .group_by(["s_store_name"])
        .agg([col("ss_net_profit").sum().name("net_profit")])?
        .order_by(["s_store_name"])
}

pub fn ds09(db: &Tpcds) -> Result<Table> {
    let (store_sales, reason) = (&db.store_sales, &db.reason);
    let buckets = [(1, 20, 74129), (21, 40, 122840), (41, 60, 56580), (61, 80, 10097), (81, 100, 165306)];
    let buckets = buckets.iter().enumerate().map(|(b, (lower, upper, value))| {
        let rows = store_sales.filter([col("ss_quantity").between(*lower, *upper)])?;
        let bucket =
            n(&rows)?.gt(*value).ifelse(rows.col("ss_ext_discount_amt").mean(), rows.col("ss_net_paid").mean());
        Ok(bucket.name(&format!("bucket{}", b + 1)))
    });
    reason.filter([col("r_reason_sk").eq(1)])?.select(buckets.collect::<Result<Vec<Expr>>>()?)
}

pub fn ds10(db: &Tpcds) -> Result<Table> {
    let (customer, date_dim) = (&db.customer, &db.date_dim);
    let t = customer
        .inner_join(&db.customer_address, [("c_current_addr_sk", "ca_address_sk")])?
        .inner_join(&db.customer_demographics, [("c_current_cdemo_sk", "cd_demo_sk")])?;
    let bought = |sales: &Table, sold: &str, by: &str| -> Result<Expr> {
        let rows = sales.inner_join(date_dim, [(sold, "d_date_sk")])?.filter([
            t.col("c_customer_sk").eq(sales.col(by)),
            col("d_year").eq(2002),
            col("d_moy").between(1, 1 + 3),
        ])?;
        Ok(n(&rows)?.gt(0))
    };
    let counties = ["Rush County", "Toole County", "Jefferson County", "Dona Ana County", "La Porte County"];
    let keys = [
        "cd_gender",
        "cd_marital_status",
        "cd_education_status",
        "cd_purchase_estimate",
        "cd_credit_rating",
        "cd_dep_count",
        "cd_dep_employed_count",
        "cd_dep_college_count",
    ];
    Ok(t.filter([
        col("ca_county").isin(strs(&counties)),
        bought(&db.store_sales, "ss_sold_date_sk", "ss_customer_sk")?,
        bought(&db.web_sales, "ws_sold_date_sk", "ws_bill_customer_sk")?
            | bought(&db.catalog_sales, "cs_sold_date_sk", "cs_ship_customer_sk")?,
    ])?
    .group_by(keys)
    .agg((1..=6).map(|i| count().name(&format!("cnt{i}"))).collect::<Vec<_>>())?
    .select([
        "cd_gender",
        "cd_marital_status",
        "cd_education_status",
        "cnt1",
        "cd_purchase_estimate",
        "cnt2",
        "cd_credit_rating",
        "cnt3",
        "cd_dep_count",
        "cnt4",
        "cd_dep_employed_count",
        "cnt5",
        "cd_dep_college_count",
        "cnt6",
    ])?
    // every column that is not a count
    .order_by(keys)?
    .limit(100, 0))
}

pub fn ds11(db: &Tpcds) -> Result<Table> {
    let (customer, date_dim) = (&db.customer, &db.date_dim);
    let agg = |sale_type: &str, table: &Table, join_key: &str| -> Result<Table> {
        let prefix = format!("{sale_type}s");
        customer
            .inner_join(table, [("c_customer_sk", join_key)])?
            .inner_join(date_dim, [(format!("{prefix}_sold_date_sk").as_str(), "d_date_sk")])?
            .group_by(customer_keys())
            .agg([(col(&format!("{prefix}_ext_list_price")) - col(&format!("{prefix}_ext_discount_amt")))
                .sum()
                .name("year_total")])?
            .mutate([lit(sale_type).name("sale_type")])
    };
    let year_total =
        agg("s", &db.store_sales, "ss_customer_sk")?.union(&agg("w", &db.web_sales, "ws_bill_customer_sk")?, false)?;

    let (t_s_firstyear, t_s_secyear) = (year_total.view(), year_total.view());
    let (t_w_firstyear, t_w_secyear) = (year_total.view(), year_total.view());
    let of = |sale_type: &str, year: i64| [col("sale_type").eq(lit(sale_type)), col("dyear").eq(year)];
    let positive = || col("year_total").gt(0);
    let ratio = |first: &str, second: &str| col(first).gt(0).ifelse((col(second) * 1.0000) / col(first), 0.0);
    let found = t_s_firstyear
        .filter(of("s", 2001).into_iter().chain([positive()]).collect::<Vec<_>>())?
        .inner_join(&t_s_secyear.filter(of("s", 2001 + 1))?, ["customer_id"])?
        .inner_join(&t_w_firstyear.filter(of("w", 2001))?, ["customer_id"])?
        .inner_join(
            &t_w_secyear.filter(of("w", 2001 + 1).into_iter().chain([positive()]).collect::<Vec<_>>())?,
            ["customer_id"],
        )?
        .select([
            t_s_secyear.col("customer_id"),
            t_s_secyear.col("customer_first_name"),
            t_s_secyear.col("customer_last_name"),
            t_s_secyear.col("customer_preferred_cust_flag"),
            t_w_firstyear.col("year_total").name("w_first_year_total"),
            t_w_secyear.col("year_total").name("w_sec_year_total"),
            t_s_firstyear.col("year_total").name("s_first_year_total"),
            t_s_secyear.col("year_total").name("s_sec_year_total"),
        ])?
        .filter([ratio("w_first_year_total", "w_sec_year_total").gt(ratio("s_first_year_total", "s_sec_year_total"))])?
        .drop(&["w_first_year_total", "w_sec_year_total", "s_first_year_total", "s_sec_year_total"])?;
    Ok(found.order_by(all(&found).into_iter().map(|c| asc(c).nulls_first()).collect::<Vec<_>>())?.limit(100, 0))
}

pub fn ds12(db: &Tpcds) -> Result<Table> {
    Ok(db
        .web_sales
        .inner_join(&db.item, [("ws_item_sk", "i_item_sk")])?
        .inner_join(&db.date_dim, [("ws_sold_date_sk", "d_date_sk")])?
        .filter([
            col("i_category").isin(strs(&["Sports", "Books", "Home"])),
            col("d_date").between(date("1999-02-22"), date("1999-03-24")),
        ])?
        .group_by(["i_item_id", "i_item_desc", "i_category", "i_class", "i_current_price"])
        .agg([col("ws_ext_sales_price").sum().name("itemrevenue")])?
        .mutate([(col("itemrevenue") * 100.000
            / col("itemrevenue").sum().over(WindowSpec::new().partition_by(["i_class"])).nullif(0.0))
        .name("revenueratio")])?
        .order_by(["i_category", "i_class", "i_item_id", "i_item_desc", "revenueratio"])?
        .limit(100, 0))
}

pub fn ds13(db: &Tpcds) -> Result<Table> {
    let household = |marital: &str, education: &str, low: f64, high: f64, dependents: i64| {
        col("cd_marital_status").eq(lit(marital))
            & col("cd_education_status").eq(lit(education))
            & col("ss_sales_price").between(low, high)
            & col("hd_dep_count").eq(dependents)
    };
    let profit = |states: [&str; 3], low: i64, high: i64| {
        col("ca_state").isin(strs(&states)) & col("ss_net_profit").between(low, high)
    };
    db.store_sales
        .inner_join(&db.store, [("ss_store_sk", "s_store_sk")])?
        .inner_join(&db.household_demographics, [("ss_hdemo_sk", "hd_demo_sk")])?
        .inner_join(&db.customer_demographics, [("ss_cdemo_sk", "cd_demo_sk")])?
        .inner_join(&db.customer_address, [("ss_addr_sk", "ca_address_sk")])?
        .inner_join(&db.date_dim, [("ss_sold_date_sk", "d_date_sk")])?
        .filter([
            col("ca_country").eq(lit("United States")),
            col("d_year").eq(2001),
            household("M", "Advanced Degree", 100.00, 150.00, 3)
                | household("S", "College", 50.00, 100.00, 1)
                | household("W", "2 yr Degree", 150.00, 200.00, 1),
            profit(["TX", "OH", "TX"], 100, 200)
                | profit(["OR", "NM", "KY"], 150, 300)
                | profit(["VA", "TX", "MS"], 50, 250),
        ])?
        .aggregate([
            col("ss_quantity").mean().name("avg1"),
            col("ss_ext_sales_price").mean().name("avg2"),
            col("ss_ext_wholesale_cost").mean().name("avg3"),
            col("ss_ext_wholesale_cost").sum().name("sum1"),
        ])
}
