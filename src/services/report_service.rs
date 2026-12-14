//! Reports: every number is for a chosen period and is compared with the period just before it.

use chrono::{Datelike, Duration, NaiveDate, Utc};
use serde_json::{Value, json};

use crate::{errors::{AppError, AppResult}, middleware::authentication::AuthUser, repositories::report_repository as repo, state::SharedState};

pub struct Period { pub from: NaiveDate, pub to: NaiveDate, pub pfrom: NaiveDate, pub pto: NaiveDate }

/// Defaults to the current month so far. The comparison period is the same length, ending the day before.
pub fn period(from: Option<NaiveDate>, to: Option<NaiveDate>) -> AppResult<Period> {
    let today = Utc::now().date_naive();
    let to = to.unwrap_or(today);
    let from = from.unwrap_or_else(|| NaiveDate::from_ymd_opt(to.year(), to.month(), 1).unwrap_or(to));
    if from > to { return Err(AppError::Validation("The start date cannot be after the end date.".into())); }
    let days = (to - from).num_days() + 1;
    if days > 366 * 3 { return Err(AppError::Validation("Choose a period of 3 years or less.".into())); }
    let pto = from - Duration::days(1);
    Ok(Period { from, to, pfrom: pto - Duration::days(days - 1), pto })
}

fn head(p: &Period) -> Value {
    json!({ "from": p.from, "to": p.to, "previous_from": p.pfrom, "previous_to": p.pto, "days": (p.to - p.from).num_days() + 1 })
}

pub async fn overview(state: &SharedState, auth: &AuthUser, from: Option<NaiveDate>, to: Option<NaiveDate>) -> AppResult<Value> {
    let foc = auth.require_foc()?;
    let p = period(from, to)?;
    let db = &state.db;
    let members = repo::members(db, foc, p.from, p.to, p.pfrom, p.pto).await?;
    let attendance = json!({
        "current": repo::attendance_summary(db, foc, p.from, p.to).await?,
        "previous": repo::attendance_summary(db, foc, p.pfrom, p.pto).await?,
    });
    // Money only for people who may see it.
    let giving = if auth.can("giving.view") { Some(repo::money(db, "incomes", foc, p.from, p.to, p.pfrom).await?) } else { None };
    let expenses = if auth.can("expenses.view") { Some(repo::money(db, "expenses", foc, p.from, p.to, p.pfrom).await?) } else { None };
    let visitors = if auth.can("visitors.view") { Some(repo::visitors(db, foc, p.from, p.to, p.pfrom, p.pto).await?) } else { None };
    Ok(json!({ "period": head(&p), "members": members, "attendance": attendance, "giving": giving, "expenses": expenses, "visitors": visitors }))
}

pub async fn attendance(state: &SharedState, auth: &AuthUser, from: Option<NaiveDate>, to: Option<NaiveDate>) -> AppResult<Value> {
    let foc = auth.require_foc()?;
    let p = period(from, to)?;
    let db = &state.db;
    Ok(json!({
        "period": head(&p),
        "summary": repo::attendance_summary(db, foc, p.from, p.to).await?,
        "previous": repo::attendance_summary(db, foc, p.pfrom, p.pto).await?,
        "services": repo::services(db, foc, p.from, p.to).await?,
        "counters": repo::counter_totals(db, foc, p.from, p.to, p.pfrom).await?,
        "regularity": repo::regularity(db, foc, p.from, p.to).await?,
        "stopped": repo::stopped(db, foc, p.from, p.to, p.pfrom, p.pto).await?,
    }))
}

pub async fn giving(state: &SharedState, auth: &AuthUser, from: Option<NaiveDate>, to: Option<NaiveDate>) -> AppResult<Value> {
    let foc = auth.require_foc()?;
    if !auth.can("giving.view") { return Err(crate::errors::domain::auth::AuthError::Forbidden.into()); }
    let p = period(from, to)?;
    let db = &state.db;
    let spending = auth.can("expenses.view");
    Ok(json!({
        "period": head(&p),
        "totals": repo::giving_totals(db, "incomes", foc, p.from, p.to, p.pfrom).await?,
        "by_category": repo::split(db, "incomes", "category", foc, p.from, p.to, p.pfrom).await?,
        "by_method": repo::split(db, "incomes", "method", foc, p.from, p.to, p.pfrom).await?,
        "monthly": repo::monthly(db, "incomes", foc, p.from, p.to).await?,
        "givers": repo::giver_movement(db, foc, p.from, p.to, p.pfrom).await?,
        "share": repo::giving_share(db, foc, p.from, p.to).await?,
        "top_givers": repo::top_givers(db, foc, p.from, p.to).await?,
        "pledges": repo::pledges(db, foc).await?,
        "spending": if spending { Some(repo::giving_totals(db, "expenses", foc, p.from, p.to, p.pfrom).await?) } else { None },
        "spending_by_category": if spending { Some(repo::split(db, "expenses", "category", foc, p.from, p.to, p.pfrom).await?) } else { None },
    }))
}

pub async fn members(state: &SharedState, auth: &AuthUser, from: Option<NaiveDate>, to: Option<NaiveDate>) -> AppResult<Value> {
    let foc = auth.require_foc()?;
    let p = period(from, to)?;
    let db = &state.db;
    Ok(json!({
        "period": head(&p),
        "now": repo::members(db, foc, p.from, p.to, p.pfrom, p.pto).await?,
        "series": repo::growth_series(db, foc, p.from, p.to).await?,
        "composition": repo::composition(db, foc).await?,
        "newcomers": repo::newcomers(db, foc, p.from, p.to).await?,
        "birthdays": repo::birthdays(db, foc).await?,
    }))
}

pub async fn cells(state: &SharedState, auth: &AuthUser, from: Option<NaiveDate>, to: Option<NaiveDate>) -> AppResult<Value> {
    let foc = auth.require_foc()?;
    let p = period(from, to)?;
    let db = &state.db;
    Ok(json!({
        "period": head(&p),
        "cells": repo::cells(db, foc, p.from, p.to, p.pfrom, p.pto).await?,
        "offerings": repo::cell_offerings(db, foc, p.from, p.to).await?,
        "absentees": repo::cell_absentees(db, foc, p.from, p.to).await?,
        "not_in_cell": repo::members(db, foc, p.from, p.to, p.pfrom, p.pto).await?["not_in_cell"],
    }))
}

pub async fn visitors(state: &SharedState, auth: &AuthUser, from: Option<NaiveDate>, to: Option<NaiveDate>) -> AppResult<Value> {
    let foc = auth.require_foc()?;
    if !auth.can("visitors.view") { return Err(crate::errors::domain::auth::AuthError::Forbidden.into()); }
    let p = period(from, to)?;
    let db = &state.db;
    Ok(json!({
        "period": head(&p),
        "funnel": repo::visitor_funnel(db, foc, p.from, p.to, p.pfrom, p.pto).await?,
        "sources": repo::visitor_sources(db, foc, p.from, p.to).await?,
        "waiting": repo::visitors_waiting(db, foc).await?,
        "followups": repo::visitor_followups(db, foc, p.from, p.to).await?,
    }))
}

pub async fn community(state: &SharedState, auth: &AuthUser, from: Option<NaiveDate>, to: Option<NaiveDate>) -> AppResult<Value> {
    let foc = auth.require_foc()?;
    let p = period(from, to)?;
    let db = &state.db;
    Ok(json!({
        "period": head(&p),
        "prayers": repo::prayer_stats(db, foc, p.from, p.to, p.pfrom, p.pto).await?,
        "unsupported": repo::unsupported_prayers(db, foc, p.from, p.to).await?,
        "testimonies": repo::testimony_stats(db, foc, p.from, p.to, p.pfrom, p.pto).await?,
        "sermons": repo::sermon_stats(db, foc, p.from, p.to, p.pfrom, p.pto).await?,
        "announcements": repo::announcement_stats(db, foc).await?,
        "participation": repo::participation(db, foc, p.from, p.to).await?,
        "moderation": if auth.can("moderation.view") { Some(repo::reports_summary(db, foc, p.from, p.to).await?) } else { None },
    }))
}

/// Small counts for the Home page, each only when the caller may see the thing counted.
pub async fn attention(state: &SharedState, auth: &AuthUser) -> AppResult<Value> {
    let foc = auth.require_foc()?;
    let db = &state.db;
    let today = Utc::now().date_naive();
    let visitors = if auth.can("visitors.view") { Some(repo::visitors_waiting(db, foc).await?.len()) } else { None };
    let stopped = if auth.can("visitors.view") {
        // Seen in the 4 weeks before the last 4 weeks, but not once in the last 4 weeks.
        let (from, pto) = (today - Duration::days(27), today - Duration::days(28));
        Some(repo::stopped(db, foc, from, today, pto - Duration::days(27), pto).await?.len())
    } else { None };
    let overdue = if auth.can("giving.view") {
        Some(repo::pledges(db, foc).await?.iter().map(|r| r["overdue"].as_i64().unwrap_or(0)).sum::<i64>())
    } else { None };
    Ok(json!({ "visitors_waiting": visitors, "stopped_attending": stopped, "overdue_pledges": overdue }))
}

// ───────────── bible reading ─────────────

struct Reader { id: Value, name: String, cell: Value, plan: Option<String>, scheduled: Vec<NaiveDate>, read: std::collections::BTreeSet<NaiveDate> }

fn day_key(k: &str) -> Option<NaiveDate> { if k.len() == 8 { NaiveDate::parse_from_str(k, "%Y%m%d").ok() } else { None } }

/// Readings ticked off in [from, to] out of the readings that were due by then (never counting days still to come).
fn done_of(r: &Reader, from: NaiveDate, to: NaiveDate, today: NaiveDate) -> (usize, usize) {
    let end = to.min(today);
    let due: Vec<_> = r.scheduled.iter().filter(|d| **d >= from && **d <= end).collect();
    (due.iter().filter(|d| r.read.contains(**d)).count(), due.len())
}

/// Days in a row, up to today, on which every scheduled reading was ticked off. Today does not break it if still unread.
fn streak_of(r: &Reader, today: NaiveDate) -> usize {
    let mut n = 0;
    for d in r.scheduled.iter().rev().filter(|d| **d <= today) {
        if r.read.contains(d) { n += 1; } else if *d == today { continue; } else { break; }
    }
    n
}

fn pct(done: usize, due: usize) -> i64 { if due == 0 { 0 } else { ((done as f64 / due as f64) * 100.0).round() as i64 } }

fn bible_stats(rs: &[Reader], from: NaiveDate, to: NaiveDate, today: NaiveDate) -> Value {
    let enrolled: Vec<_> = rs.iter().filter(|r| r.plan.is_some()).collect();
    let (mut reading, mut sum, mut counted, mut total_reads) = (0, 0, 0, 0);
    let (mut consistent, mut partial, mut low, mut none) = (0, 0, 0, 0);
    for r in &enrolled {
        let (d, due) = done_of(r, from, to, today);
        total_reads += d;
        if d > 0 { reading += 1; }
        if due > 0 {
            let p = pct(d, due); sum += p; counted += 1;
            if d == 0 { none += 1 } else if p >= 80 { consistent += 1 } else if p >= 40 { partial += 1 } else { low += 1 }
        }
    }
    json!({ "enrolled": enrolled.len(), "reading": reading, "readings_done": total_reads,
            "average_completion": if counted > 0 { sum / counted } else { 0 },
            "tiers": { "consistent": consistent, "partial": partial, "low": low, "none": none } })
}

/// Pure calculation, so it can be checked without a database. `today` is passed in for the same reason.
pub fn bible_report(members: &[Value], plans: &[Value], p: &Period, today: NaiveDate) -> Value {
    let plan_info = |id: &str| plans.iter().find(|x| x["id"].as_str() == Some(id));
    let rs: Vec<Reader> = members.iter().map(|m| {
        let plan = m["plan_id"].as_str().and_then(plan_info);
        let scheduled = plan.and_then(|pl| pl["dates"].as_array()).map(|a| a.iter().filter_map(|d| d.as_str().and_then(|s| s.parse::<NaiveDate>().ok())).collect()).unwrap_or_default();
        let read = m["progress"].as_object().map(|o| o.iter()
            .filter(|(_, v)| v["completed"].as_bool().unwrap_or(false))
            .filter_map(|(k, _)| day_key(k)).collect()).unwrap_or_default();
        Reader { id: m["id"].clone(), name: m["name"].as_str().unwrap_or("").to_string(), cell: m["cell"].clone(),
                 plan: plan.and_then(|pl| pl["name"].as_str()).map(String::from), scheduled, read }
    }).collect();

    let mut rows: Vec<Value> = rs.iter().filter(|r| r.plan.is_some()).map(|r| {
        let (d, due) = done_of(r, p.from, p.to, today);
        let last = r.read.iter().next_back();
        json!({ "id": r.id, "name": r.name, "cell": r.cell, "plan": r.plan, "done": d, "due": due, "rate": pct(d, due),
                "streak": streak_of(r, today), "last_read": last })
    }).collect();
    rows.sort_by(|a, b| b["rate"].as_i64().cmp(&a["rate"].as_i64()).then(b["streak"].as_i64().cmp(&a["streak"].as_i64())).then(a["name"].as_str().cmp(&b["name"].as_str())));

    // Members on a plan who have not ticked anything off for two weeks (or ever), most recently active first.
    let cutoff = today - Duration::days(14);
    let mut quiet: Vec<Value> = rs.iter().filter(|r| r.plan.is_some() && r.scheduled.iter().any(|d| *d <= cutoff))
        .filter(|r| r.read.iter().next_back().is_none_or(|l| *l < cutoff))
        .map(|r| json!({ "id": r.id, "name": r.name, "cell": r.cell, "last_read": r.read.iter().next_back() })).collect();
    quiet.sort_by(|a, b| b["last_read"].as_str().cmp(&a["last_read"].as_str()).then(a["name"].as_str().cmp(&b["name"].as_str())));

    let mut by_plan: std::collections::BTreeMap<String, usize> = Default::default();
    for r in rs.iter().filter_map(|r| r.plan.clone()) { *by_plan.entry(r).or_default() += 1; }

    json!({
        "period": head(p),
        "members": rs.len(),
        "current": bible_stats(&rs, p.from, p.to, today),
        "previous": bible_stats(&rs, p.pfrom, p.pto, today),
        "plans": by_plan.into_iter().map(|(name, count)| json!({ "name": name, "count": count })).collect::<Vec<_>>(),
        "top": rows.iter().filter(|r| r["done"].as_i64().unwrap_or(0) > 0).take(10).cloned().collect::<Vec<_>>(),
        "quiet": quiet.into_iter().take(100).collect::<Vec<_>>(),
        "readers": rows.into_iter().take(500).collect::<Vec<_>>(),
    })
}

pub async fn bible(state: &SharedState, auth: &AuthUser, from: Option<NaiveDate>, to: Option<NaiveDate>) -> AppResult<Value> {
    let foc = auth.require_foc()?;
    let p = period(from, to)?;
    let plans = repo::bible_plans(&state.db, foc).await?;
    let members = repo::bible_members(&state.db, foc).await?;
    Ok(bible_report(&members, &plans, &p, Utc::now().date_naive()))
}
