use chrono::NaiveDate;
use rust_decimal::Decimal;
use serde_json::{Value, json};
use sqlx::{PgConnection, PgPool};
use uuid::Uuid;

use crate::models::asset::AssetQuery;

type R<T> = Result<T, sqlx::Error>;

/// The editable fields of an asset, as stored.
#[derive(Debug, Clone, sqlx::FromRow)]
pub struct Row {
    pub name: String,
    pub category: String,
    pub description: Option<String>,
    pub location: Option<String>,
    pub custodian_id: Option<Uuid>,
    pub acquired_on: Option<NaiveDate>,
    pub cost: Option<Decimal>,
    pub currency_id: Option<Uuid>,
    pub serial_no: Option<String>,
    pub condition: String,
    pub status: String,
    pub note: Option<String>,
}

const VIEW: &str = "SELECT to_jsonb(a) - 'foc_id' || jsonb_build_object(
        'asset_tag', 'A-' || lpad(a.asset_no::text, 4, '0'),
        'cost', a.cost::text,
        'currency', cu.name, 'currency_symbol', cu.symbol,
        'custodian_name', nullif(btrim(coalesce(m.first_name,'') || ' ' || coalesce(m.last_name,'')), ''))
    FROM assets a
    LEFT JOIN member_profiles m ON m.id = a.custodian_id
    LEFT JOIN currencies cu ON cu.id = a.currency_id";

pub async fn list(pool: &PgPool, foc: Uuid, q: &AssetQuery) -> R<Vec<Value>> {
    sqlx::query_scalar(&format!(
        "{VIEW} WHERE a.foc_id = $1
           AND (CASE WHEN $2::text IS NOT NULL THEN a.status = $2 ELSE ($3 OR a.status <> 'disposed') END)
           AND ($4::text IS NULL OR a.category = $4)
           AND ($5::uuid IS NULL OR a.custodian_id = $5)
           AND ($6::text IS NULL OR a.name ILIKE '%' || $6 || '%' OR a.serial_no ILIKE '%' || $6 || '%'
                OR a.location ILIKE '%' || $6 || '%' OR ('A-' || lpad(a.asset_no::text, 4, '0')) ILIKE '%' || $6 || '%')
         ORDER BY a.asset_no"))
        .bind(foc).bind(q.status.as_deref()).bind(q.include_disposed).bind(q.category.as_deref()).bind(q.custodian_id)
        .bind(q.q.as_deref().map(str::trim).filter(|s| !s.is_empty()))
        .fetch_all(pool).await
}

pub async fn get(pool: &PgPool, foc: Uuid, id: Uuid) -> R<Option<Value>> {
    sqlx::query_scalar(&format!("{VIEW} WHERE a.foc_id = $1 AND a.id = $2")).bind(foc).bind(id).fetch_optional(pool).await
}

pub async fn row(conn: &mut PgConnection, foc: Uuid, id: Uuid) -> R<Option<Row>> {
    sqlx::query_as("SELECT name, category, description, location, custodian_id, acquired_on, cost, currency_id, serial_no, condition, status, note
                    FROM assets WHERE foc_id = $1 AND id = $2 FOR UPDATE")
        .bind(foc).bind(id).fetch_optional(conn).await
}

/// Next label number for this church. The lock stops two people adding at the same moment from getting the same number.
pub async fn insert(conn: &mut PgConnection, foc: Uuid, by: Uuid, r: &Row) -> R<Uuid> {
    sqlx::query("SELECT pg_advisory_xact_lock(hashtext($1::text))").bind(foc).execute(&mut *conn).await?;
    sqlx::query_scalar(
        "INSERT INTO assets (foc_id, asset_no, name, category, description, location, custodian_id, acquired_on, cost, currency_id, serial_no, condition, status, note, created_by)
         VALUES ($1, (SELECT coalesce(max(asset_no), 0) + 1 FROM assets WHERE foc_id = $1), $2,$3,$4,$5,$6,$7,$8,$9,$10,$11,$12,$13,$14) RETURNING id")
        .bind(foc).bind(&r.name).bind(&r.category).bind(&r.description).bind(&r.location).bind(r.custodian_id).bind(r.acquired_on)
        .bind(r.cost).bind(r.currency_id).bind(&r.serial_no).bind(&r.condition).bind(&r.status).bind(&r.note).bind(by)
        .fetch_one(conn).await
}

pub async fn save(conn: &mut PgConnection, foc: Uuid, id: Uuid, r: &Row) -> R<()> {
    sqlx::query(
        "UPDATE assets SET name=$3, category=$4, description=$5, location=$6, custodian_id=$7, acquired_on=$8, cost=$9, currency_id=$10,
                serial_no=$11, condition=$12, status=$13, note=$14, updated_at=now() WHERE foc_id=$1 AND id=$2")
        .bind(foc).bind(id).bind(&r.name).bind(&r.category).bind(&r.description).bind(&r.location).bind(r.custodian_id).bind(r.acquired_on)
        .bind(r.cost).bind(r.currency_id).bind(&r.serial_no).bind(&r.condition).bind(&r.status).bind(&r.note)
        .execute(conn).await?;
    Ok(())
}

pub async fn dispose(conn: &mut PgConnection, foc: Uuid, id: Uuid, on: Option<NaiveDate>, reason: &str) -> R<()> {
    sqlx::query("UPDATE assets SET status='disposed', disposed_on=COALESCE($3, current_date), disposal_reason=$4, updated_at=now() WHERE foc_id=$1 AND id=$2")
        .bind(foc).bind(id).bind(on).bind(reason).execute(conn).await?;
    Ok(())
}

pub async fn reinstate(conn: &mut PgConnection, foc: Uuid, id: Uuid) -> R<()> {
    sqlx::query("UPDATE assets SET status='in_storage', disposed_on=NULL, disposal_reason=NULL, updated_at=now() WHERE foc_id=$1 AND id=$2")
        .bind(foc).bind(id).execute(conn).await?;
    Ok(())
}

pub async fn set_photo(pool: &PgPool, foc: Uuid, id: Uuid, url: Option<&str>) -> R<bool> {
    Ok(sqlx::query("UPDATE assets SET photo_url=$3, updated_at=now() WHERE foc_id=$1 AND id=$2").bind(foc).bind(id).bind(url).execute(pool).await?.rows_affected() > 0)
}

pub async fn add_history(conn: &mut PgConnection, foc: Uuid, asset: Uuid, by: Uuid, action: &str, detail: Option<&str>) -> R<()> {
    sqlx::query("INSERT INTO asset_history (foc_id, asset_id, action, detail, changed_by) VALUES ($1,$2,$3,$4,$5)")
        .bind(foc).bind(asset).bind(action).bind(detail).bind(by).execute(conn).await?;
    Ok(())
}

pub async fn history(pool: &PgPool, foc: Uuid, asset: Uuid) -> R<Vec<Value>> {
    sqlx::query_scalar(
        "SELECT to_jsonb(h) - 'foc_id' || jsonb_build_object('changed_by_name', nullif(btrim(coalesce(m.first_name,'') || ' ' || coalesce(m.last_name,'')), ''))
         FROM asset_history h LEFT JOIN member_profiles m ON m.id = h.changed_by
         WHERE h.foc_id = $1 AND h.asset_id = $2 ORDER BY h.created_at DESC, h.id")
        .bind(foc).bind(asset).fetch_all(pool).await
}

pub async fn member_name(conn: &mut PgConnection, foc: Uuid, id: Uuid) -> R<Option<String>> {
    sqlx::query_scalar("SELECT nullif(btrim(coalesce(first_name,'') || ' ' || coalesce(last_name,'')), '') FROM member_profiles WHERE id = $1 AND foc_id = $2 AND deleted_at IS NULL")
        .bind(id).bind(foc).fetch_optional(conn).await.map(Option::flatten)
}

pub async fn summary(pool: &PgPool, foc: Uuid) -> R<Value> {
    let by_status: Value = sqlx::query_scalar("SELECT coalesce(jsonb_object_agg(status, n), '{}'::jsonb) FROM (SELECT status, count(*) n FROM assets WHERE foc_id = $1 GROUP BY status) s")
        .bind(foc).fetch_one(pool).await?;
    let by_category: Value = sqlx::query_scalar("SELECT coalesce(jsonb_agg(jsonb_build_object('category', category, 'count', n) ORDER BY category), '[]'::jsonb) FROM (SELECT category, count(*) n FROM assets WHERE foc_id = $1 AND status <> 'disposed' GROUP BY category) s")
        .bind(foc).fetch_one(pool).await?;
    let value: Value = sqlx::query_scalar(
        "SELECT coalesce(jsonb_agg(jsonb_build_object('currency', name, 'symbol', symbol, 'count', n, 'total', total::text) ORDER BY name), '[]'::jsonb)
         FROM (SELECT cu.name, cu.symbol, count(*) n, sum(a.cost)::numeric(14,2) total FROM assets a JOIN currencies cu ON cu.id = a.currency_id
               WHERE a.foc_id = $1 AND a.status <> 'disposed' AND a.cost IS NOT NULL GROUP BY cu.name, cu.symbol) s")
        .bind(foc).fetch_one(pool).await?;
    let active: i64 = sqlx::query_scalar("SELECT count(*) FROM assets WHERE foc_id = $1 AND status <> 'disposed'").bind(foc).fetch_one(pool).await?;
    Ok(json!({ "active": active, "by_status": by_status, "by_category": by_category, "value": value }))
}
