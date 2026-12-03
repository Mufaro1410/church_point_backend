use serde_json::{Value, json};
use sqlx::PgPool;
use uuid::Uuid;

use crate::middleware::platform::PlatformStaff;

pub async fn find_staff(pool: &PgPool, user_id: Uuid) -> Result<Option<PlatformStaff>, sqlx::Error> {
    let r: Option<(Uuid, String, String)> =
        sqlx::query_as("SELECT user_id, email, role FROM platform_staff WHERE user_id = $1 AND active")
            .bind(user_id)
            .fetch_optional(pool)
            .await?;
    Ok(r.map(|(user_id, email, role)| PlatformStaff { user_id, email, role }))
}

pub async fn audit(pool: &PgPool, who: &PlatformStaff, action: &str, target_type: &str, target_id: &str, details: Value) -> Result<(), sqlx::Error> {
    sqlx::query("INSERT INTO platform_audit(actor_id, actor_email, action, target_type, target_id, details) VALUES ($1,$2,$3,$4,$5,$6)")
        .bind(who.user_id).bind(&who.email).bind(action).bind(target_type).bind(target_id).bind(details)
        .execute(pool).await?;
    Ok(())
}

pub async fn overview(pool: &PgPool) -> Result<Value, sqlx::Error> {
    sqlx::query_scalar(
        "SELECT jsonb_build_object(
            'churches_pending',   (SELECT count(*) FROM foc_profile WHERE status = 'pending'),
            'churches_approved',  (SELECT count(*) FROM foc_profile WHERE status = 'approved'),
            'churches_suspended', (SELECT count(*) FROM foc_profile WHERE status = 'suspended'),
            'members',            (SELECT count(*) FROM member_profiles WHERE deleted_at IS NULL),
            'members_pending',    (SELECT count(*) FROM member_profiles WHERE deleted_at IS NULL AND status = 'pending'),
            'groups',             (SELECT count(*) FROM church),
            'billing_due',        (SELECT count(*) FROM church_billing_status WHERE state = 'due'),
            'billing_balance_usd',(SELECT COALESCE(sum(balance_usd), 0) FROM church_billing_status WHERE state = 'due'),
            'billing_trial',      (SELECT count(*) FROM church_billing_status WHERE state = 'trial'),
            'received_30d_usd',   (SELECT COALESCE(sum(amount_usd), 0) FROM billing_payment WHERE voided_at IS NULL AND received_on > (now() at time zone 'Africa/Harare')::date - 30)
         )",
    )
    .fetch_one(pool).await
}

pub async fn list_focs(pool: &PgPool, status: Option<&str>, q: Option<&str>, limit: i64, offset: i64) -> Result<Vec<Value>, sqlx::Error> {
    sqlx::query_scalar(
        "SELECT jsonb_build_object(
            'id', f.id, 'name', f.name, 'status', f.status, 'email', f.email, 'contact', f.contact,
            'country', f.country, 'address', f.address, 'review_note', f.review_note, 'reviewed_at', f.reviewed_at,
            'church_id', f.church_id, 'group_name', c.name, 'province_id', f.province_id, 'province_name', p.name,
            'member_count', (SELECT count(*) FROM member_profiles m WHERE m.foc_id = f.id AND m.deleted_at IS NULL),
            'last_activity', (SELECT max(m.updated_at) FROM member_profiles m WHERE m.foc_id = f.id),
            'admin_name', (SELECT m.first_name || ' ' || m.last_name FROM member_profiles m WHERE m.foc_id = f.id AND m.role = 'admin' AND m.deleted_at IS NULL ORDER BY m.created_at LIMIT 1),
            'admin_email', (SELECT m.email FROM member_profiles m WHERE m.foc_id = f.id AND m.role = 'admin' AND m.deleted_at IS NULL ORDER BY m.created_at LIMIT 1),
            'created_at', f.created_at, 'billing_state', v.state, 'balance_usd', v.balance_usd
         )
         FROM foc_profile f
         JOIN church_billing_status v ON v.foc_id = f.id
         LEFT JOIN church c ON c.id = f.church_id
         LEFT JOIN province p ON p.id = f.province_id
         WHERE ($1::text IS NULL OR f.status = $1)
           AND ($2::text IS NULL OR f.name ILIKE '%' || $2 || '%' OR f.email ILIKE '%' || $2 || '%')
         ORDER BY (f.status = 'pending') DESC, f.name ASC
         LIMIT $3 OFFSET $4",
    )
    .bind(status).bind(q).bind(limit).bind(offset)
    .fetch_all(pool).await
}

pub async fn foc_detail(pool: &PgPool, id: Uuid) -> Result<Option<Value>, sqlx::Error> {
    sqlx::query_scalar(
        "SELECT to_jsonb(f) - 'payment_details' || jsonb_build_object(
            'group_name', c.name, 'province_name', p.name,
            'member_count', (SELECT count(*) FROM member_profiles m WHERE m.foc_id = f.id AND m.deleted_at IS NULL),
            'event_count',  (SELECT count(*) FROM events e WHERE e.foc_id = f.id),
            'last_activity', (SELECT max(m.updated_at) FROM member_profiles m WHERE m.foc_id = f.id),
            'admins', COALESCE((SELECT jsonb_agg(jsonb_build_object('user_id', m.user_id, 'name', m.first_name || ' ' || m.last_name, 'email', m.email, 'phone', m.phone))
                                FROM member_profiles m WHERE m.foc_id = f.id AND m.role = 'admin' AND m.deleted_at IS NULL), '[]'::jsonb),
            'provinces', COALESCE((SELECT jsonb_agg(jsonb_build_object('id', pr.id, 'name', pr.name) ORDER BY pr.name) FROM province pr WHERE pr.church_id = f.church_id), '[]'::jsonb)
         )
         FROM foc_profile f
         LEFT JOIN church c ON c.id = f.church_id
         LEFT JOIN province p ON p.id = f.province_id
         WHERE f.id = $1",
    )
    .bind(id).fetch_optional(pool).await
}

/// Changes a church's status. Returns its row and the status it had before.
/// A suspension for any reason other than unpaid fees pauses billing; when that church is let back in, the days it
/// was paused are added to its trial end, so its paid-through date moves out by the same amount.
pub async fn set_status(pool: &PgPool, id: Uuid, status: &str, note: Option<&str>, suspended_for: Option<&str>) -> Result<Option<(Value, String)>, sqlx::Error> {
    let mut tx = pool.begin().await?;
    let before: Option<(String, Option<String>, Option<chrono::DateTime<chrono::Utc>>)> =
        sqlx::query_as("SELECT status, suspended_for, suspended_at FROM foc_profile WHERE id = $1 FOR UPDATE").bind(id).fetch_optional(&mut *tx).await?;
    let Some((old, old_for, old_at)) = before else { return Ok(None) };

    if old == "suspended" && old_for.as_deref() == Some("other") && status != "suspended" {
        if let Some(at) = old_at {
            sqlx::query(
                "INSERT INTO church_billing(foc_id, trial_ends_on)
                 SELECT $1, v.trial_ends_on + GREATEST(((now() at time zone 'Africa/Harare')::date - ($2 at time zone 'Africa/Harare')::date), 0)::int
                   FROM church_billing_status v WHERE v.foc_id = $1
                 ON CONFLICT (foc_id) DO UPDATE SET trial_ends_on = EXCLUDED.trial_ends_on, updated_at = now()",
            )
            .bind(id).bind(at).execute(&mut *tx).await?;
        }
    }
    let row: Value = sqlx::query_scalar(
        "UPDATE foc_profile SET status = $2, review_note = $3, reviewed_at = now(), updated_at = now(),
                suspended_for = CASE WHEN $2 = 'suspended' THEN $4 ELSE NULL END,
                suspended_at  = CASE WHEN $2 = 'suspended' THEN CASE WHEN status = 'suspended' THEN COALESCE(suspended_at, now()) ELSE now() END ELSE NULL END
          WHERE id = $1
         RETURNING to_jsonb(foc_profile) - 'payment_details'",
    )
    .bind(id).bind(status).bind(note).bind(suspended_for)
    .fetch_one(&mut *tx).await?;
    tx.commit().await?;
    Ok(Some((row, old)))
}

/// Emails of the church's admins, who are told when its status changes.
pub async fn admin_emails(pool: &PgPool, foc: Uuid) -> Result<Vec<String>, sqlx::Error> {
    sqlx::query_scalar("SELECT DISTINCT email FROM member_profiles WHERE foc_id = $1 AND role = 'admin' AND deleted_at IS NULL AND email IS NOT NULL AND email <> ''")
        .bind(foc).fetch_all(pool).await
}

pub async fn province_in_church(pool: &PgPool, province: Uuid, church: Uuid) -> Result<bool, sqlx::Error> {
    sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM province WHERE id = $1 AND church_id = $2)").bind(province).bind(church).fetch_one(pool).await
}

pub async fn set_group(pool: &PgPool, id: Uuid, church: Uuid, province: Option<Uuid>) -> Result<Option<Value>, sqlx::Error> {
    sqlx::query_scalar(
        "UPDATE foc_profile SET church_id = $2, province_id = $3, updated_at = now() WHERE id = $1
         RETURNING to_jsonb(foc_profile) - 'payment_details'",
    )
    .bind(id).bind(church).bind(province).fetch_optional(pool).await
}

pub async fn list_groups(pool: &PgPool) -> Result<Vec<Value>, sqlx::Error> {
    sqlx::query_scalar(
        "SELECT jsonb_build_object('id', c.id, 'name', c.name, 'region_label', c.region_label,
            'church_count', (SELECT count(*) FROM foc_profile f WHERE f.church_id = c.id),
            'provinces', COALESCE((SELECT jsonb_agg(jsonb_build_object('id', p.id, 'name', p.name) ORDER BY p.name) FROM province p WHERE p.church_id = c.id), '[]'::jsonb))
         FROM church c ORDER BY c.name",
    )
    .fetch_all(pool).await
}

pub async fn create_group(pool: &PgPool, name: &str) -> Result<Value, sqlx::Error> {
    sqlx::query_scalar("INSERT INTO church(name) VALUES ($1) RETURNING jsonb_build_object('id', id, 'name', name)").bind(name).fetch_one(pool).await
}

pub async fn group_exists(pool: &PgPool, id: Uuid) -> Result<bool, sqlx::Error> {
    sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM church WHERE id = $1)").bind(id).fetch_one(pool).await
}

pub async fn create_province(pool: &PgPool, church: Uuid, name: &str) -> Result<Value, sqlx::Error> {
    sqlx::query_scalar("INSERT INTO province(church_id, name) VALUES ($1, $2) RETURNING jsonb_build_object('id', id, 'name', name, 'church_id', church_id)")
        .bind(church).bind(name).fetch_one(pool).await
}

pub async fn find_people(pool: &PgPool, q: &str) -> Result<Vec<Value>, sqlx::Error> {
    sqlx::query_scalar(
        "SELECT jsonb_build_object(
            'member_id', m.id, 'user_id', m.user_id, 'name', m.first_name || ' ' || m.last_name, 'email', m.email, 'phone', m.phone,
            'role', m.role, 'status', m.status, 'foc_id', m.foc_id, 'foc_name', f.name, 'foc_status', f.status,
            'has_login', m.user_id IS NOT NULL,
            'email_confirmed', (SELECT to_jsonb(u)->>'email_confirmed_at' IS NOT NULL FROM auth.users u WHERE u.id = m.user_id),
            'last_sign_in', (SELECT to_jsonb(u)->>'last_sign_in_at' FROM auth.users u WHERE u.id = m.user_id))
         FROM member_profiles m LEFT JOIN foc_profile f ON f.id = m.foc_id
         WHERE m.deleted_at IS NULL
           AND (m.first_name || ' ' || m.last_name ILIKE '%' || $1 || '%' OR m.email ILIKE '%' || $1 || '%' OR m.phone ILIKE '%' || $1 || '%')
         ORDER BY m.first_name, m.last_name LIMIT 25",
    )
    .bind(q).fetch_all(pool).await
}

pub async fn email_of_user(pool: &PgPool, user_id: Uuid) -> Result<Option<String>, sqlx::Error> {
    sqlx::query_scalar("SELECT email FROM auth.users WHERE id = $1").bind(user_id).fetch_optional(pool).await
}

pub async fn list_audit(pool: &PgPool, limit: i64, offset: i64) -> Result<Vec<Value>, sqlx::Error> {
    sqlx::query_scalar(
        "SELECT jsonb_build_object('id', id, 'actor_email', actor_email, 'action', action, 'target_type', target_type,
            'target_id', target_id, 'details', details, 'created_at', created_at)
         FROM platform_audit ORDER BY id DESC LIMIT $1 OFFSET $2",
    )
    .bind(limit).bind(offset).fetch_all(pool).await
}

pub async fn list_staff(pool: &PgPool) -> Result<Vec<Value>, sqlx::Error> {
    sqlx::query_scalar(
        "SELECT jsonb_build_object('user_id', user_id, 'email', email, 'name', name, 'role', role, 'active', active, 'created_at', created_at)
         FROM platform_staff ORDER BY created_at",
    )
    .fetch_all(pool).await
}

pub async fn user_id_by_email(pool: &PgPool, email: &str) -> Result<Option<Uuid>, sqlx::Error> {
    sqlx::query_scalar("SELECT id FROM auth.users WHERE lower(email) = lower($1)").bind(email).fetch_optional(pool).await
}

pub async fn add_staff(pool: &PgPool, user_id: Uuid, email: &str, name: Option<&str>, role: &str) -> Result<Value, sqlx::Error> {
    sqlx::query("INSERT INTO platform_staff(user_id, email, name, role) VALUES ($1,$2,$3,$4)
                 ON CONFLICT (user_id) DO UPDATE SET role = $4, name = COALESCE($3, platform_staff.name), active = true")
        .bind(user_id).bind(email).bind(name).bind(role).execute(pool).await?;
    Ok(json!({ "user_id": user_id, "email": email, "role": role, "active": true }))
}

pub async fn update_staff(pool: &PgPool, user_id: Uuid, role: Option<&str>, active: Option<bool>) -> Result<bool, sqlx::Error> {
    Ok(sqlx::query("UPDATE platform_staff SET role = COALESCE($2, role), active = COALESCE($3, active) WHERE user_id = $1")
        .bind(user_id).bind(role).bind(active).execute(pool).await?.rows_affected() > 0)
}

// ---- billing ----

const BILL: &str = "'id', f.id, 'name', f.name, 'status', f.status,
    'price_usd', v.price_usd, 'trial_ends_on', v.trial_ends_on, 'paid_months', v.paid_months, 'paid_through', v.paid_through,
    'months_owed', v.months_owed, 'balance_usd', v.balance_usd, 'billing_state', v.state, 'days_late', v.days_late";

pub async fn list_billing(pool: &PgPool, state: Option<&str>, q: Option<&str>, limit: i64, offset: i64) -> Result<Vec<Value>, sqlx::Error> {
    sqlx::query_scalar(&format!(
        "SELECT jsonb_build_object({BILL},
            'admin_email', (SELECT m.email FROM member_profiles m WHERE m.foc_id = f.id AND m.role = 'admin' AND m.deleted_at IS NULL ORDER BY m.created_at LIMIT 1),
            'member_count', (SELECT count(*) FROM member_profiles m WHERE m.foc_id = f.id AND m.deleted_at IS NULL))
         FROM foc_profile f JOIN church_billing_status v ON v.foc_id = f.id
         WHERE v.state <> 'n/a' AND ($1::text IS NULL OR v.state = $1)
           AND ($2::text IS NULL OR f.name ILIKE '%' || $2 || '%' OR f.email ILIKE '%' || $2 || '%')
         ORDER BY (v.state = 'due') DESC, v.days_late DESC, f.name
         LIMIT $3 OFFSET $4"
    ))
    .bind(state).bind(q).bind(limit).bind(offset)
    .fetch_all(pool).await
}

pub async fn billing_detail(pool: &PgPool, id: Uuid) -> Result<Option<Value>, sqlx::Error> {
    sqlx::query_scalar(&format!(
        "SELECT jsonb_build_object({BILL}, 'notes', b.notes,
            'payments', COALESCE((SELECT jsonb_agg(to_jsonb(p) - 'foc_id' ORDER BY p.received_on DESC, p.created_at DESC) FROM billing_payment p WHERE p.foc_id = f.id), '[]'::jsonb))
         FROM foc_profile f JOIN church_billing_status v ON v.foc_id = f.id
         LEFT JOIN church_billing b ON b.foc_id = f.id
         WHERE f.id = $1"
    ))
    .bind(id).fetch_optional(pool).await
}

pub async fn set_billing(pool: &PgPool, id: Uuid, price: f64, trial: Option<chrono::NaiveDate>, notes: Option<&str>) -> Result<(), sqlx::Error> {
    sqlx::query(
        "INSERT INTO church_billing(foc_id, price_usd, trial_ends_on, notes) VALUES ($1, $2::float8::numeric, $3, $4)
         ON CONFLICT (foc_id) DO UPDATE SET price_usd = EXCLUDED.price_usd, trial_ends_on = EXCLUDED.trial_ends_on, notes = EXCLUDED.notes, updated_at = now()",
    )
    .bind(id).bind(price).bind(trial).bind(notes)
    .execute(pool).await?;
    Ok(())
}

pub struct NewPayment<'a> {
    pub foc_id: Uuid,
    pub months: i32,
    pub currency: &'a str,
    pub amount_local: f64,
    pub rate: f64,
    pub method: Option<&'a str>,
    pub reference: Option<&'a str>,
    pub received_on: Option<chrono::NaiveDate>,
    pub note: Option<&'a str>,
    pub recorded_by: &'a str,
}

pub async fn add_payment(pool: &PgPool, p: &NewPayment<'_>) -> Result<Value, sqlx::Error> {
    sqlx::query_scalar(
        "INSERT INTO billing_payment(foc_id, months, amount_usd, currency, amount_local, rate, method, reference, received_on, note, recorded_by)
         VALUES ($1, $2, round(($4::float8 / $5::float8)::numeric, 2), $3, $4::float8::numeric, $5::float8::numeric, $6, $7,
                 COALESCE($8, (now() at time zone 'Africa/Harare')::date), $9, $10)
         RETURNING to_jsonb(billing_payment) - 'foc_id'",
    )
    .bind(p.foc_id).bind(p.months).bind(p.currency).bind(p.amount_local).bind(p.rate)
    .bind(p.method).bind(p.reference).bind(p.received_on).bind(p.note).bind(p.recorded_by)
    .fetch_one(pool).await
}

/// Voids a payment that is still counting. Returns its church, or None if it is missing or already void.
pub async fn void_payment(pool: &PgPool, id: Uuid, reason: &str) -> Result<Option<Uuid>, sqlx::Error> {
    sqlx::query_scalar("UPDATE billing_payment SET voided_at = now(), void_reason = $2 WHERE id = $1 AND voided_at IS NULL RETURNING foc_id")
        .bind(id).bind(reason).fetch_optional(pool).await
}
