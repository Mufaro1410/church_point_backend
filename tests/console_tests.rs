//! The platform console: staff-only access, approvals, groups, people and the audit trail.
mod common;

use axum::http::StatusCode;
use common::db::{setup, token_for, uid};
use serde_json::json;

async fn staff(env: &common::db::Env, n: u32, email: &str, role: &str) -> common::db::Actor {
    let id = uid(n);
    sqlx::query("INSERT INTO auth.users(id, email) VALUES ($1,$2) ON CONFLICT DO NOTHING").bind(id).bind(email).execute(&env.pool).await.unwrap();
    sqlx::query("INSERT INTO platform_staff(user_id, email, role) VALUES ($1,$2,$3)").bind(id).bind(email).bind(role).execute(&env.pool).await.unwrap();
    let mut a = env.a1_admin.clone();
    a.token = token_for(id);
    a.user_id = id;
    a
}

#[tokio::test]
async fn console_is_staff_only_and_owners_approve() {
    let Some(env) = setup().await else { return };
    let owner = staff(&env, 9001, "owner@cp.test", "owner").await;
    let support = staff(&env, 9002, "support@cp.test", "support").await;

    // a church admin is not platform staff
    assert_eq!(env.call(&env.a1_admin, "GET", "/console/overview", None).await.0, StatusCode::FORBIDDEN);

    // a new church waits in the queue
    let a2: uuid::Uuid = sqlx::query_scalar("SELECT id FROM foc_profile WHERE name = 'A2'").fetch_one(&env.pool).await.unwrap();
    sqlx::query("UPDATE foc_profile SET status = 'pending' WHERE id = $1").bind(a2).execute(&env.pool).await.unwrap();

    let (s, r) = env.call(&support, "GET", "/console/focs?status=pending", None).await;
    assert_eq!(s, StatusCode::OK, "{r}");
    assert_eq!(r["data"].as_array().unwrap().len(), 1);
    assert_eq!(r["data"][0]["name"], "A2");
    let (s, o) = env.call(&support, "GET", "/console/overview", None).await;
    assert_eq!(s, StatusCode::OK);
    assert_eq!(o["data"]["churches_pending"], 1);

    // support can look but not decide
    let body = json!({"status": "approved", "note": "Verified by phone"});
    assert_eq!(env.call(&support, "PUT", &format!("/console/focs/{a2}/status"), Some(body.clone())).await.0, StatusCode::FORBIDDEN);
    let (s, r) = env.call(&owner, "PUT", &format!("/console/focs/{a2}/status"), Some(body)).await;
    assert_eq!(s, StatusCode::OK, "{r}");
    assert_eq!(r["data"]["status"], "approved");
    assert_eq!(r["data"]["review_note"], "Verified by phone");
    assert_eq!(env.call(&owner, "PUT", &format!("/console/focs/{a2}/status"), Some(json!({"status": "bogus"}))).await.0, StatusCode::UNPROCESSABLE_ENTITY);

    // detail and the audit trail
    let (s, d) = env.call(&support, "GET", &format!("/console/focs/{a2}"), None).await;
    assert_eq!(s, StatusCode::OK);
    assert!(d["data"]["member_count"].as_i64().unwrap() >= 1);
    let (_, a) = env.call(&support, "GET", "/console/audit", None).await;
    assert_eq!(a["data"][0]["action"], "church.approved");
    assert_eq!(a["data"][0]["actor_email"], "owner@cp.test");
    env.cleanup().await;
}

#[tokio::test]
async fn console_groups_people_and_staff() {
    let Some(env) = setup().await else { return };
    let owner = staff(&env, 9001, "owner@cp.test", "owner").await;
    let support = staff(&env, 9002, "support@cp.test", "support").await;

    // groups and provinces
    let (s, g) = env.call(&owner, "POST", "/console/groups", Some(json!({"name": "New Network"}))).await;
    assert_eq!(s, StatusCode::OK, "{g}");
    let gid = g["data"]["id"].as_str().unwrap().to_string();
    let (s, p) = env.call(&owner, "POST", &format!("/console/groups/{gid}/provinces"), Some(json!({"name": "North"}))).await;
    assert_eq!(s, StatusCode::OK, "{p}");
    let pid = p["data"]["id"].as_str().unwrap().to_string();
    assert_eq!(env.call(&support, "POST", "/console/groups", Some(json!({"name": "Nope"}))).await.0, StatusCode::FORBIDDEN);

    // move a church into the group; a province from another group is refused
    let a1 = uid(common::db::FOC_A1);
    let (s, r) = env.call(&owner, "PUT", &format!("/console/focs/{a1}/group"), Some(json!({"church_id": gid, "province_id": pid}))).await;
    assert_eq!(s, StatusCode::OK, "{r}");
    let other: uuid::Uuid = sqlx::query_scalar("SELECT id FROM province LIMIT 1").fetch_one(&env.pool).await.unwrap();
    assert_eq!(env.call(&owner, "PUT", &format!("/console/focs/{a1}/group"), Some(json!({"church_id": gid, "province_id": other}))).await.0, StatusCode::UNPROCESSABLE_ENTITY);
    let (_, gl) = env.call(&support, "GET", "/console/groups", None).await;
    assert!(gl["data"].as_array().unwrap().iter().any(|x| x["name"] == "New Network" && x["church_count"] == 1));

    // people search
    assert_eq!(env.call(&support, "GET", "/console/people?q=a", None).await.0, StatusCode::UNPROCESSABLE_ENTITY);
    let (s, ppl) = env.call(&support, "GET", "/console/people?q=%40x.com", None).await;
    assert_eq!(s, StatusCode::OK, "{ppl}");
    assert!(!ppl["data"].as_array().unwrap().is_empty());

    // staff management: owner only, needs an existing account
    assert_eq!(env.call(&support, "GET", "/console/staff", None).await.0, StatusCode::FORBIDDEN);
    assert_eq!(env.call(&owner, "POST", "/console/staff", Some(json!({"email": "ghost@cp.test", "role": "support"}))).await.0, StatusCode::UNPROCESSABLE_ENTITY);
    sqlx::query("INSERT INTO auth.users(id, email) VALUES ($1,'new@cp.test')").bind(uid(9003)).execute(&env.pool).await.unwrap();
    let (s, r) = env.call(&owner, "POST", "/console/staff", Some(json!({"email": "new@cp.test", "role": "support"}))).await;
    assert_eq!(s, StatusCode::OK, "{r}");
    // an owner cannot lock themselves out; a removed person loses access at once
    let me = uid(9001);
    assert_eq!(env.call(&owner, "PUT", &format!("/console/staff/{me}"), Some(json!({"active": false}))).await.0, StatusCode::UNPROCESSABLE_ENTITY);
    let sup = uid(9002);
    assert_eq!(env.call(&owner, "PUT", &format!("/console/staff/{sup}"), Some(json!({"active": false}))).await.0, StatusCode::NO_CONTENT);
    assert_eq!(env.call(&support, "GET", "/console/overview", None).await.0, StatusCode::FORBIDDEN);
    env.cleanup().await;
}

#[tokio::test]
async fn console_billing_trial_payments_and_voids() {
    let Some(env) = setup().await else { return };
    let owner = staff(&env, 9001, "owner@cp.test", "owner").await;
    let support = staff(&env, 9002, "support@cp.test", "support").await;
    let a1 = uid(common::db::FOC_A1);

    // a new church is on a 30 day trial at $20
    let (s, b) = env.call(&support, "GET", &format!("/console/focs/{a1}/billing"), None).await;
    assert_eq!(s, StatusCode::OK, "{b}");
    assert_eq!(b["data"]["billing_state"], "trial");
    assert_eq!(b["data"]["price_usd"].as_f64().unwrap(), 20.0);

    // trial over and nothing paid: due, $20 owed
    sqlx::query("UPDATE foc_profile SET created_at = now() - interval '45 days' WHERE id = $1").bind(a1).execute(&env.pool).await.unwrap();
    let (_, b) = env.call(&support, "GET", &format!("/console/focs/{a1}/billing"), None).await;
    assert_eq!(b["data"]["billing_state"], "due");
    assert_eq!(b["data"]["months_owed"], 1);
    assert_eq!(b["data"]["balance_usd"].as_f64().unwrap(), 20.0);
    let (_, l) = env.call(&support, "GET", "/console/billing?state=due", None).await;
    assert!(l["data"].as_array().unwrap().iter().any(|x| x["id"] == a1.to_string()));
    let (_, o) = env.call(&support, "GET", "/console/overview", None).await;
    assert!(o["data"]["billing_due"].as_i64().unwrap() >= 1);

    // support cannot record money
    let pay = json!({"months": 1, "amount": 20, "method": "EcoCash"});
    assert_eq!(env.call(&support, "POST", &format!("/console/focs/{a1}/payments"), Some(pay.clone())).await.0, StatusCode::FORBIDDEN);

    // a local currency needs a rate; USD is worked out from it
    let zwg = json!({"months": 1, "currency": "zwg", "amount": 540});
    assert_eq!(env.call(&owner, "POST", &format!("/console/focs/{a1}/payments"), Some(zwg)).await.0, StatusCode::UNPROCESSABLE_ENTITY);
    let (s, p) = env.call(&owner, "POST", &format!("/console/focs/{a1}/payments"), Some(json!({"months": 1, "currency": "zwg", "amount": 540, "rate": 27}))).await;
    assert_eq!(s, StatusCode::OK, "{p}");
    assert_eq!(p["data"]["amount_usd"].as_f64().unwrap(), 20.0);
    assert_eq!(p["data"]["currency"], "ZWG");
    let (_, b) = env.call(&support, "GET", &format!("/console/focs/{a1}/billing"), None).await;
    assert_eq!(b["data"]["billing_state"], "paid");
    assert_eq!(b["data"]["balance_usd"].as_f64().unwrap(), 0.0);

    // voiding keeps the record but it stops counting
    let pid = p["data"]["id"].as_str().unwrap().to_string();
    assert_eq!(env.call(&owner, "POST", &format!("/console/payments/{pid}/void"), Some(json!({"reason": ""}))).await.0, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(env.call(&owner, "POST", &format!("/console/payments/{pid}/void"), Some(json!({"reason": "Wrong church"}))).await.0, StatusCode::NO_CONTENT);
    assert_eq!(env.call(&owner, "POST", &format!("/console/payments/{pid}/void"), Some(json!({"reason": "again"}))).await.0, StatusCode::NOT_FOUND);
    let (_, b) = env.call(&support, "GET", &format!("/console/focs/{a1}/billing"), None).await;
    assert_eq!(b["data"]["billing_state"], "due");
    assert_eq!(b["data"]["payments"].as_array().unwrap().len(), 1);
    assert!(!b["data"]["payments"][0]["voided_at"].is_null());

    // a custom price changes what is owed
    let (s, b) = env.call(&owner, "PUT", &format!("/console/focs/{a1}/billing"), Some(json!({"price_usd": 35, "notes": "Large church"}))).await;
    assert_eq!(s, StatusCode::OK, "{b}");
    assert_eq!(b["data"]["balance_usd"].as_f64().unwrap(), 35.0);
    assert_eq!(env.call(&support, "PUT", &format!("/console/focs/{a1}/billing"), Some(json!({"price_usd": 1}))).await.0, StatusCode::FORBIDDEN);
    env.cleanup().await;
}

#[tokio::test]
async fn console_suspension_reason_pauses_billing_and_blocks_the_church() {
    let Some(env) = setup().await else { return };
    let owner = staff(&env, 9001, "owner@cp.test", "owner").await;
    let a1 = uid(common::db::FOC_A1);
    let put = |body: serde_json::Value| {
        let env = &env;
        let owner = &owner;
        async move { env.call(owner, "PUT", &format!("/console/focs/{a1}/status"), Some(body)).await }
    };
    // trial over and one month owed
    sqlx::query("UPDATE foc_profile SET status = 'approved', created_at = now() - interval '45 days' WHERE id = $1").bind(a1).execute(&env.pool).await.unwrap();
    let bill = || async { env.call(&owner, "GET", &format!("/console/focs/{a1}/billing"), None).await.1["data"].clone() };
    assert_eq!(bill().await["billing_state"], "due");

    // the reason is required
    assert_eq!(put(json!({"status": "suspended"})).await.0, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(put(json!({"status": "suspended", "reason": "whim"})).await.0, StatusCode::UNPROCESSABLE_ENTITY);

    // suspended for non-payment: still owes
    let (s, _) = put(json!({"status": "suspended", "reason": "nonpayment"})).await;
    assert_eq!(s, StatusCode::OK);
    assert_eq!(bill().await["billing_state"], "due");
    // and the church is told plainly why it cannot get in
    let (s, b) = env.call(&env.a1_admin, "GET", "/members", None).await;
    assert_eq!(s, StatusCode::FORBIDDEN, "{b}");
    assert_eq!(b["error"]["code"], "FOC_SUSPENDED");

    // suspended for another reason: billing pauses, and reopening moves the dates out by the days paused
    let (s, _) = put(json!({"status": "suspended", "reason": "other", "note": "Misuse"})).await;
    assert_eq!(s, StatusCode::OK);
    assert_eq!(bill().await["billing_state"], "paused");
    sqlx::query("UPDATE foc_profile SET suspended_at = now() - interval '10 days' WHERE id = $1").bind(a1).execute(&env.pool).await.unwrap();
    let before = bill().await["trial_ends_on"].as_str().unwrap().to_string();
    assert_eq!(put(json!({"status": "approved"})).await.0, StatusCode::OK);
    let after = bill().await["trial_ends_on"].as_str().unwrap().to_string();
    let d = |s: &str| chrono::NaiveDate::parse_from_str(s, "%Y-%m-%d").unwrap();
    assert_eq!((d(&after) - d(&before)).num_days(), 10);
    assert_eq!(env.call(&env.a1_admin, "GET", "/members", None).await.0, StatusCode::OK);
    env.cleanup().await;
}

#[tokio::test]
async fn church_data_export_is_owner_only_audited_and_only_that_church() {
    use axum::{body::{Body, to_bytes}, http::{Request, header}};
    use std::io::Read;
    use tower::ServiceExt;
    let Some(env) = setup().await else { return };
    let owner = staff(&env, 9001, "owner@cp.test", "owner").await;
    let support = staff(&env, 9002, "support@cp.test", "support").await;
    let a1 = uid(common::db::FOC_A1);
    let fetch = |who: &common::db::Actor| {
        let req = Request::builder().uri(format!("/api/v1/console/focs/{a1}/export")).header(header::AUTHORIZATION, format!("Bearer {}", who.token)).body(Body::empty()).unwrap();
        let app = env.app.clone();
        async move { let r = app.oneshot(req).await.unwrap(); let (s, h) = (r.status(), r.headers().clone()); (s, h, to_bytes(r.into_body(), usize::MAX).await.unwrap()) }
    };
    assert_eq!(fetch(&support).await.0, StatusCode::FORBIDDEN);
    assert_eq!(fetch(&env.a1_admin).await.0, StatusCode::FORBIDDEN);

    let (s, h, bytes) = fetch(&owner).await;
    assert_eq!(s, StatusCode::OK);
    assert_eq!(h[header::CONTENT_TYPE], "application/zip");
    assert!(h[header::CONTENT_DISPOSITION].to_str().unwrap().contains(".zip"));
    let mut z = zip::ZipArchive::new(std::io::Cursor::new(bytes.to_vec())).unwrap();
    let names: Vec<String> = (0..z.len()).map(|i| z.by_index(i).unwrap().name().to_string()).collect();
    for f in ["README.txt", "church.csv", "members.csv", "giving.csv", "expenses.csv", "events.csv", "attendance.csv"] { assert!(names.contains(&f.to_string()), "{f} missing from {names:?}"); }
    let mut members = String::new();
    z.by_name("members.csv").unwrap().read_to_string(&mut members).unwrap();
    let in_a1: i64 = sqlx::query_scalar("SELECT count(*) FROM member_profiles WHERE foc_id = $1").bind(a1).fetch_one(&env.pool).await.unwrap();
    assert_eq!(members.lines().count() as i64 - 1, in_a1, "one row per member of this church only");
    assert!(members.starts_with('\u{feff}'));

    // the hand-over is on the record
    let (_, a) = env.call(&owner, "GET", "/console/audit", None).await;
    assert!(a["data"].as_array().unwrap().iter().any(|x| x["action"] == "church.export"), "{a}");
}

#[test]
fn csv_quotes_and_defuses_formulas() {
    use churchpoint_backend::services::export_service::to_csv;
    let csv = String::from_utf8(to_csv(&[json!({"name": "A, \"B\"", "phone": "+263 77 123 4567", "note": "=1+1", "amount": -5.5, "tags": ["x", "y"], "n": null})])).unwrap();
    let mut it = csv.trim_start_matches('\u{feff}').lines();
    assert_eq!(it.next().unwrap(), "amount,n,name,note,phone,tags");
    assert_eq!(it.next().unwrap(), "-5.5,,\"A, \"\"B\"\"\",'=1+1,+263 77 123 4567,x; y");
}
