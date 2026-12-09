mod common;

use common::db::{FOC_A1, FOC_A2, setup, uid};
use serde_json::json;
use sqlx::PgPool;

async fn pending(pool: &PgPool, n: u32, first: &str) -> uuid::Uuid {
    let id = uid(n);
    sqlx::query("INSERT INTO member_profiles(id, foc_id, email, first_name, last_name, gender, phone, status) VALUES ($1,$2,$3,$4,'Applicant','F','0771','pending')")
        .bind(id).bind(uid(FOC_A1)).bind(format!("{first}@x.com")).bind(first).execute(pool).await.unwrap();
    id
}

#[tokio::test]
async fn declined_requests_are_kept_and_can_be_approved_again() {
    let Some(env) = setup().await else { return };
    let (a, m, other) = (&env.a1_admin, &env.a1_member, &env.a2_admin);
    let p1 = pending(&env.pool, 7400, "Rudo").await;
    let p2 = pending(&env.pool, 7401, "Tendai").await;
    let p3 = pending(&env.pool, 7402, "Farai").await;

    assert_eq!(env.call(m, "POST", &format!("/members/{p1}/reject"), None).await.0, 403, "members cannot reject");
    assert_eq!(env.call(other, "POST", &format!("/members/{p1}/reject"), None).await.0, 404, "another church cannot reject");
    assert_eq!(env.call(a, "POST", &format!("/members/{p1}/reject"), Some(json!({"reason": "Not known to this church"}))).await.0, 204);
    assert_eq!(env.call(a, "POST", &format!("/members/{p2}/reject"), Some(json!({}))).await.0, 204, "no reason is fine");
    assert_eq!(env.call(a, "POST", &format!("/members/{p3}/release"), Some(json!({"status": "rejected"}))).await.0, 204, "the release route records it too");
    assert_eq!(env.call(a, "POST", &format!("/members/{p1}/reject"), None).await.0, 404, "already released");

    let (st, foc): (String, Option<uuid::Uuid>) = sqlx::query_as("SELECT status::text, foc_id FROM member_profiles WHERE id = $1").bind(p1).fetch_one(&env.pool).await.map(|(s, f)| (s, f)).unwrap();
    assert_eq!((st.as_str(), foc), ("rejected", None), "still released from the church");

    assert_eq!(env.call(m, "GET", "/members/rejections", None).await.0, 403);
    let (_, none) = env.call(other, "GET", "/members/rejections", None).await;
    assert_eq!(none["data"].as_array().unwrap().len(), 0, "other churches see nothing");
    let (st, r) = env.call(a, "GET", "/members/rejections", None).await;
    assert_eq!(st, 200, "{r}");
    let list = r["data"].as_array().unwrap();
    assert_eq!(list.len(), 3);
    let rudo = list.iter().find(|x| x["first_name"] == "Rudo").unwrap();
    assert_eq!((rudo["reason"].as_str(), rudo["current"].as_str(), rudo["email"].as_str()), (Some("Not known to this church"), Some("available"), Some("Rudo@x.com")));
    assert!(rudo["rejected_by_name"].is_string() && rudo["reversed_at"].is_null());
    let rid = rudo["id"].as_str().unwrap().to_string();
    let tid = list.iter().find(|x| x["first_name"] == "Tendai").unwrap()["id"].as_str().unwrap().to_string();

    // approve again
    assert_eq!(env.call(other, "POST", &format!("/members/rejections/{rid}/approve"), None).await.0, 422, "not another church's record");
    assert_eq!(env.call(m, "POST", &format!("/members/rejections/{rid}/approve"), None).await.0, 403);
    assert_eq!(env.call(a, "POST", &format!("/members/rejections/{rid}/approve"), None).await.0, 204);
    let (st, foc): (String, Option<uuid::Uuid>) = sqlx::query_as("SELECT status::text, foc_id FROM member_profiles WHERE id = $1").bind(p1).fetch_one(&env.pool).await.unwrap();
    assert_eq!((st.as_str(), foc), ("approved", Some(uid(FOC_A1))));
    assert_eq!(env.call(a, "POST", &format!("/members/rejections/{rid}/approve"), None).await.0, 422, "only once");
    let (_, r) = env.call(a, "GET", "/members/rejections", None).await;
    let rudo = r["data"].as_array().unwrap().iter().find(|x| x["id"] == rid.as_str()).unwrap().clone();
    assert!(rudo["reversed_at"].is_string() && rudo["current"] == "in_church" && rudo["current_status"] == "approved");

    // someone who has since joined another church cannot be pulled back
    sqlx::query("UPDATE member_profiles SET foc_id = $2, status = 'pending' WHERE id = $1").bind(p2).bind(uid(FOC_A2)).execute(&env.pool).await.unwrap();
    assert_eq!(env.call(a, "POST", &format!("/members/rejections/{tid}/approve"), None).await.0, 422);
    let (_, r) = env.call(a, "GET", "/members/rejections", None).await;
    assert_eq!(r["data"].as_array().unwrap().iter().find(|x| x["id"] == tid.as_str()).unwrap()["current"], "elsewhere");
    env.cleanup().await;
}
