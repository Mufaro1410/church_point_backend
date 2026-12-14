//! A church's own data as a ZIP of spreadsheets (CSV), for hand-over when a church asks for its records or leaves.
//! One file per kind of record, readable in Excel. Passwords, tokens, push keys and photos are never included.

use std::io::Write;

use chrono::Utc;
use serde_json::Value;
use sqlx::PgPool;
use uuid::Uuid;

use crate::errors::AppResult;

/// (file name, SQL returning one jsonb per row, with the church id as $1)
const SETS: &[(&str, &str)] = &[
    ("members.csv",
     "SELECT to_jsonb(m) - 'profile_image' - 'user_id' || jsonb_build_object('cell_group', cg.name)
      FROM member_profiles m LEFT JOIN cell_groups cg ON cg.id = m.cell_group_id WHERE m.foc_id = $1 ORDER BY m.first_name, m.last_name"),
    ("giving.csv",
     "SELECT to_jsonb(i) - 'recorded_by' - 'voided_by' || jsonb_build_object('currency', cu.name, 'category', ca.name, 'method', me.name,
             'member_name', COALESCE(i.payer_name, NULLIF(btrim(concat_ws(' ', m.first_name, m.last_name)), '')))
      FROM incomes i LEFT JOIN currencies cu ON cu.id = i.currency_id LEFT JOIN categories ca ON ca.id = i.category_id
      LEFT JOIN methods me ON me.id = i.method_id LEFT JOIN member_profiles m ON m.id = i.member_id WHERE i.foc_id = $1 ORDER BY i.date, i.created_at"),
    ("expenses.csv",
     "SELECT to_jsonb(e) - 'recorded_by' - 'voided_by' || jsonb_build_object('currency', cu.name, 'category', ca.name, 'method', me.name, 'ministry', mi.name)
      FROM expenses e LEFT JOIN currencies cu ON cu.id = e.currency_id LEFT JOIN categories ca ON ca.id = e.category_id
      LEFT JOIN methods me ON me.id = e.method_id LEFT JOIN ministries mi ON mi.id = e.ministry_id WHERE e.foc_id = $1 ORDER BY e.date, e.created_at"),
    ("pledges.csv",
     "SELECT to_jsonb(p) || jsonb_build_object('member_name', btrim(concat_ws(' ', m.first_name, m.last_name)), 'currency', cu.name)
      FROM pledges p LEFT JOIN member_profiles m ON m.id = p.member_id LEFT JOIN currencies cu ON cu.id = p.currency_id WHERE p.foc_id = $1 ORDER BY p.created_at"),
    ("events.csv",
     "SELECT to_jsonb(e) - 'qr_code' - 'rsvp' - 'attendance' - 'manual_stats' || jsonb_build_object('checkins', (SELECT count(*) FROM jsonb_object_keys(coalesce(e.attendance, '{}'::jsonb))),
             'males', e.manual_stats ->> 'males', 'females', e.manual_stats ->> 'females', 'children', e.manual_stats ->> 'children', 'arena', e.manual_stats ->> 'arena',
             'visitors', e.manual_stats ->> 'visitors', 'salvations', e.manual_stats ->> 'salvation')
      FROM events e WHERE e.foc_id = $1 ORDER BY e.date, e.start_time"),
    ("attendance.csv",
     "SELECT jsonb_build_object('event', e.title, 'event_date', e.date, 'member_id', a.key,
             'member_name', btrim(concat_ws(' ', m.first_name, m.last_name)), 'checked_in', a.value)
      FROM events e CROSS JOIN LATERAL jsonb_each(coalesce(e.attendance, '{}'::jsonb)) a
      LEFT JOIN member_profiles m ON m.id::text = a.key WHERE e.foc_id = $1 ORDER BY e.date, m.first_name"),
    ("cell_groups.csv",
     "SELECT to_jsonb(c) || jsonb_build_object('leader', btrim(concat_ws(' ', m.first_name, m.last_name)))
      FROM cell_groups c LEFT JOIN member_profiles m ON m.id = c.leader_id WHERE c.foc_id = $1 ORDER BY c.name"),
    ("visitors.csv", "SELECT to_jsonb(v) FROM visitors v WHERE v.foc_id = $1 ORDER BY v.visit_date"),
    ("follow_ups.csv", "SELECT to_jsonb(f) FROM follow_ups f WHERE f.foc_id = $1 ORDER BY f.created_at"),
    ("assets.csv", "SELECT to_jsonb(a) - 'photo_url' FROM assets a WHERE a.foc_id = $1 ORDER BY a.asset_no"),
    ("announcements.csv", "SELECT to_jsonb(a) FROM announcements a WHERE a.foc_id = $1 ORDER BY a.created_at"),
];

fn cell(v: &Value) -> String {
    let s = match v {
        Value::Null => return String::new(),
        Value::String(s) => s.clone(),
        Value::Array(a) => a.iter().map(|x| match x { Value::String(s) => s.clone(), o => o.to_string() }).collect::<Vec<_>>().join("; "),
        Value::Object(_) => v.to_string(),
        o => o.to_string(),
    };
    // A text cell that a spreadsheet would run as a formula is made plain text.
    let risky = matches!(s.chars().next(), Some('=' | '@' | '\t' | '\r'))
        || (matches!(s.chars().next(), Some('+' | '-')) && !s.chars().skip(1).all(|c| c.is_ascii_digit() || " .,()-/".contains(c)));
    let s = if risky && matches!(v, Value::String(_)) { format!("'{s}") } else { s };
    if s.contains([',', '"', '\n', '\r']) { format!("\"{}\"", s.replace('"', "\"\"")) } else { s }
}

/// Rows of JSON objects as CSV: columns follow the first row, then any that appear later. Starts with a byte-order mark so Excel reads accents.
pub fn to_csv(rows: &[Value]) -> Vec<u8> {
    let mut cols: Vec<String> = vec![];
    for r in rows { if let Some(o) = r.as_object() { for k in o.keys() { if !cols.contains(k) { cols.push(k.clone()); } } } }
    let mut out = String::from("\u{feff}");
    out.push_str(&cols.iter().map(|c| cell(&Value::String(c.clone()))).collect::<Vec<_>>().join(","));
    out.push_str("\r\n");
    for r in rows {
        out.push_str(&cols.iter().map(|c| cell(r.get(c).unwrap_or(&Value::Null))).collect::<Vec<_>>().join(","));
        out.push_str("\r\n");
    }
    out.into_bytes()
}

/// Builds the ZIP and returns (suggested file name, bytes, row counts per file).
pub async fn church_export(pool: &PgPool, foc: Uuid) -> AppResult<(String, Vec<u8>, Vec<(String, usize)>)> {
    let church: Option<Value> = sqlx::query_scalar("SELECT to_jsonb(f) - 'payment_details' - 'logo' FROM foc_profile f WHERE f.id = $1").bind(foc).fetch_optional(pool).await?;
    let church = church.ok_or(crate::errors::domain::foc::FocError::NotFound)?;
    let name = church["name"].as_str().unwrap_or("church").to_string();
    let mut files: Vec<(String, Vec<u8>, usize)> = vec![("church.csv".into(), to_csv(std::slice::from_ref(&church)), 1)];
    for (file, sql) in SETS {
        let rows: Vec<Value> = sqlx::query_scalar(sql).bind(foc).fetch_all(pool).await?;
        files.push((file.to_string(), to_csv(&rows), rows.len()));
    }
    let today = Utc::now().format("%Y-%m-%d").to_string();
    let mut readme = format!("Church Point data export\r\nChurch: {name}\r\nExported: {today}\r\n\r\nOne spreadsheet (CSV) per kind of record. Open them in Excel or Google Sheets.\r\n\r\n");
    for (f, _, n) in &files { readme.push_str(&format!("{f}: {n} rows\r\n")); }
    readme.push_str("\r\nNotes\r\n- Finance records are never deleted: voided entries are included, with voided_at and void_reason.\r\n- Amounts are in the currency named on each row.\r\n- Passwords, sign-in details and photos are not included.\r\n");

    let mut buf = std::io::Cursor::new(Vec::new());
    {
        let mut zip = zip::ZipWriter::new(&mut buf);
        let opts = zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Deflated);
        let mut add = |n: &str, b: &[u8]| -> AppResult<()> {
            zip.start_file(n, opts).map_err(|e| crate::errors::AppError::Internal(e.to_string()))?;
            zip.write_all(b).map_err(|e| crate::errors::AppError::Internal(e.to_string()))
        };
        add("README.txt", readme.as_bytes())?;
        for (f, b, _) in &files { add(f, b)?; }
        zip.finish().map_err(|e| crate::errors::AppError::Internal(e.to_string()))?;
    }
    let slug: String = name.chars().map(|c| if c.is_ascii_alphanumeric() { c.to_ascii_lowercase() } else { '-' }).collect();
    let counts = files.iter().map(|(f, _, n)| (f.clone(), *n)).collect();
    Ok((format!("church-point-{}-{today}.zip", slug.trim_matches('-')), buf.into_inner(), counts))
}
