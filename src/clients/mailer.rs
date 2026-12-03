//! Sends a plain email through Resend (https://resend.com). Used for church status notices.
//! Without MAIL_API_KEY and MAIL_FROM nothing is sent, and nothing fails.

use serde_json::json;

#[derive(Clone)]
pub struct Mailer {
    http: reqwest::Client,
    key: Option<String>,
    from: Option<String>,
}

impl Mailer {
    pub fn new(key: Option<String>, from: Option<String>) -> Self {
        let http = reqwest::Client::builder().timeout(std::time::Duration::from_secs(15)).build().expect("http client");
        Self { http, key, from }
    }

    pub fn is_on(&self) -> bool {
        self.key.is_some() && self.from.is_some()
    }

    pub async fn send(&self, to: &[String], subject: &str, text: &str) -> Result<(), String> {
        let (Some(key), Some(from)) = (&self.key, &self.from) else { return Ok(()) };
        if to.is_empty() {
            return Ok(());
        }
        let r = self
            .http
            .post("https://api.resend.com/emails")
            .bearer_auth(key)
            .json(&json!({ "from": from, "to": to, "subject": subject, "text": text }))
            .send()
            .await
            .map_err(|e| e.to_string())?;
        if r.status().is_success() {
            Ok(())
        } else {
            Err(format!("mail provider answered {}", r.status()))
        }
    }
}
