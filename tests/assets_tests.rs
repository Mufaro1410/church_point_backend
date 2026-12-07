mod common;

use common::db::{A1_MEMBER, setup, uid};
use serde_json::json;

#[tokio::test]
async fn asset_register_lifecycle() {
    let Some(env) = setup().await else { return };
    let (a, m, other) = (&env.a1_admin, &env.a1_member, &env.a2_admin);
    let (_, s) = env.call(a, "POST", "/finance/currencies", Some(json!({"name":"usd","symbol":"$"}))).await;
    let usd = s["data"]["currencies"].as_array().unwrap().iter().find(|c| c["name"] == "USD").unwrap()["id"].as_str().unwrap().to_string();
    let mem = uid(A1_MEMBER).to_string();

    assert_eq!(env.call(m, "GET", "/assets", None).await.0, 403, "members cannot see the register");
    assert_eq!(env.call(a, "POST", "/assets", Some(json!({"name": " "}))).await.0, 422, "needs a name");
    assert_eq!(env.call(a, "POST", "/assets", Some(json!({"name": "Mixer", "category": "boat"}))).await.0, 422, "unknown category");
    assert_eq!(env.call(a, "POST", "/assets", Some(json!({"name": "Mixer", "cost": "100"}))).await.0, 422, "a cost needs a currency");
    assert_eq!(env.call(a, "POST", "/assets", Some(json!({"name": "Mixer", "custodian_id": uid(25).to_string()}))).await.0, 422, "other church's member");
    assert_eq!(env.call(a, "POST", "/assets", Some(json!({"name": "Mixer", "status": "disposed"}))).await.0, 422, "disposal has its own action");
    assert_eq!(env.call(a, "POST", "/assets", Some(json!({"name": "Mixer", "cost": "-5", "currency_id": usd}))).await.0, 422, "negative cost");

    let (st, r) = env.call(a, "POST", "/assets", Some(json!({"name": "Sound mixer", "category": "equipment", "location": "Main hall", "custodian_id": mem, "cost": "1200", "currency_id": usd, "serial_no": "SN-77"}))).await;
    assert_eq!(st, 201, "{r}");
    let id = r["data"]["id"].as_str().unwrap().to_string();
    assert_eq!(r["data"]["asset_tag"], "A-0001");
    assert_eq!(r["data"]["cost"], "1200.00");
    assert!(r["data"]["custodian_name"].is_string());
    let (st, r2) = env.call(a, "POST", "/assets", Some(json!({"name": "Plastic chairs (200)", "category": "furniture"}))).await;
    assert_eq!(st, 201, "{r2}");
    let id2 = r2["data"]["id"].as_str().unwrap().to_string();
    assert_eq!(r2["data"]["asset_tag"], "A-0002");
    // the other church numbers its own assets from 1
    let (_, o) = env.call(other, "POST", "/assets", Some(json!({"name": "Piano"}))).await;
    assert_eq!(o["data"]["asset_tag"], "A-0001");
    assert_eq!(env.call(other, "GET", &format!("/assets/{id}"), None).await.0, 422, "other church cannot see it");
    assert_eq!(env.call(other, "PATCH", &format!("/assets/{id}"), Some(json!({"location": "x"}))).await.0, 422);

    let (_, s) = env.call(a, "GET", "/assets/summary", None).await;
    assert_eq!(s["data"]["active"], 2);
    assert_eq!(s["data"]["value"][0]["total"], "1200.00");

    // moving, handing over and changing status each leave a history entry
    let (st, u) = env.call(a, "PATCH", &format!("/assets/{id}"), Some(json!({"location": "Store room", "custodian_id": null, "status": "under_repair"}))).await;
    assert_eq!(st, 200, "{u}");
    assert_eq!((u["data"]["location"].as_str(), u["data"]["custodian_id"].is_null(), u["data"]["status"].as_str()), (Some("Store room"), true, Some("under_repair")));
    let actions: Vec<String> = u["data"]["history"].as_array().unwrap().iter().map(|h| h["action"].as_str().unwrap().to_string()).collect();
    for want in ["added", "moved", "handed_over", "status"] { assert!(actions.contains(&want.to_string()), "{want} missing in {actions:?}"); }
    assert_eq!(env.call(a, "PATCH", &format!("/assets/{id}"), Some(json!({"status": "disposed"}))).await.0, 422);
    assert_eq!(env.call(a, "PATCH", &format!("/assets/{id}"), Some(json!({"cost": null}))).await.0, 200);
    let (_, g) = env.call(a, "GET", &format!("/assets/{id}"), None).await;
    assert!(g["data"]["currency"].is_null(), "clearing the cost clears the currency");

    // finding things
    let n = |r: &(axum::http::StatusCode, serde_json::Value)| r.1["data"].as_array().unwrap().len();
    assert_eq!(n(&env.call(a, "GET", "/assets?q=A-0002", None).await), 1);
    assert_eq!(n(&env.call(a, "GET", "/assets?q=sn-77", None).await), 1);
    assert_eq!(n(&env.call(a, "GET", "/assets?category=furniture", None).await), 1);
    assert_eq!(n(&env.call(a, "GET", "/assets?status=under_repair", None).await), 1);
    assert_eq!(env.call(a, "GET", "/assets?status=weird", None).await.0, 422);

    // disposal: needs a reason, hides the asset by default, keeps it on record, can be undone
    assert_eq!(env.call(a, "POST", &format!("/assets/{id2}/dispose"), Some(json!({"reason": " "}))).await.0, 422);
    let (st, d) = env.call(a, "POST", &format!("/assets/{id2}/dispose"), Some(json!({"reason": "Broken beyond repair"}))).await;
    assert_eq!(st, 200, "{d}");
    assert_eq!(d["data"]["status"], "disposed");
    assert!(d["data"]["disposed_on"].is_string());
    assert_eq!(env.call(a, "POST", &format!("/assets/{id2}/dispose"), Some(json!({"reason": "again"}))).await.0, 422);
    assert_eq!(env.call(a, "PATCH", &format!("/assets/{id2}"), Some(json!({"location": "x"}))).await.0, 422, "disposed assets are frozen");
    assert_eq!(n(&env.call(a, "GET", "/assets", None).await), 1);
    assert_eq!(n(&env.call(a, "GET", "/assets?include_disposed=true", None).await), 2);
    assert_eq!(n(&env.call(a, "GET", "/assets?status=disposed", None).await), 1);
    let (_, s) = env.call(a, "GET", "/assets/summary", None).await;
    assert_eq!(s["data"]["active"], 1);
    assert_eq!(env.call(a, "DELETE", &format!("/assets/{id2}"), None).await.0, 405, "assets are never deleted");
    assert_eq!(env.call(a, "POST", &format!("/assets/{id}/reinstate"), Some(json!({"reason": "oops"}))).await.0, 422, "not disposed");
    let (st, r) = env.call(a, "POST", &format!("/assets/{id2}/reinstate"), Some(json!({"reason": "Recorded by mistake"}))).await;
    assert_eq!((st.as_u16(), r["data"]["status"].as_str()), (200, Some("in_storage")));
    let actions: Vec<&str> = r["data"]["history"].as_array().unwrap().iter().map(|h| h["action"].as_str().unwrap()).collect();
    assert!(actions.contains(&"disposed") && actions.contains(&"reinstated"));
    env.cleanup().await;
}

#[tokio::test]
async fn asset_permission_can_be_given_to_a_role() {
    let Some(env) = setup().await else { return };
    let (st, cat) = env.call(&env.a1_admin, "GET", "/permissions", None).await;
    assert_eq!(st, 200);
    assert!(cat["data"].to_string().contains("\"assets\""), "the role editor lists the asset register");
    env.cleanup().await;
}
