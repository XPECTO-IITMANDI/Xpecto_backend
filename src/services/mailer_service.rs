//! Sends password-reset and registration decision emails.
//!
//! Configured through environment variables (see backend/.env.example).
//! Resend's HTTPS API is preferred when configured; SMTP remains available as an alternative.
//! If email delivery is not configured, OTP sends fail and decision emails are skipped with a warning.
//! Sending never fails the admin's approve/reject action - errors are only logged.

use lettre::{
    message::{Mailbox, MultiPart},
    transport::smtp::authentication::Credentials,
    AsyncSmtpTransport, AsyncTransport, Message, Tokio1Executor,
};
use tracing::{info, warn};

use crate::models::registration::RegistrationView;

pub async fn send_otp_email(to_email: &str, to_name: &str, otp: &str, purpose: &str) -> anyhow::Result<()> {
    let Some(cfg) = MailConfig::from_env() else {
        return Err(anyhow::anyhow!("Email delivery is not configured"));
    };
    let subject = if purpose == "password-reset" {
        "XPECTO password reset OTP"
    } else {
        "Verify your XPECTO email"
    };
    let heading = if purpose == "password-reset" {
        "Password reset"
    } else {
        "Email verification"
    };
    let text = format!(
        "{} OTP: {}\nThis OTP expires in 10 minutes and can only be used once.",
        heading, otp
    );
    let html = format!(
        "<div style=\"font-family:Arial,sans-serif\"><h2>XPECTO {heading}</h2><p>Hello {name},</p><p>Your OTP is:</p><h1 style=\"letter-spacing:.25em\">{otp}</h1><p>This OTP expires in 10 minutes and can only be used once.</p></div>",
        heading = heading,
        name = to_name,
        otp = otp,
    );
    let provider = cfg.transport.provider_name();
    match send(&cfg, to_email, to_name, subject, text, html).await {
        Ok(()) => {
            info!("{} OTP email accepted by {} for {}", purpose, provider, to_email);
            Ok(())
        }
        Err(e) => {
            warn!(
                "failed to send {} OTP email via {} to {}: {}",
                purpose, provider, to_email, e
            );
            Err(e)
        }
    }
}

enum MailTransport {
    Resend { api_key: String, from: String },
    Smtp {
        host: String,
        port: u16,
        username: String,
        password: String,
        from_email: String,
    },
}

impl MailTransport {
    fn provider_name(&self) -> &'static str {
        match self {
            Self::Resend { .. } => "Resend API",
            Self::Smtp { .. } => "SMTP",
        }
    }
}

struct MailConfig {
    transport: MailTransport,
    from_name: String,
    venue: String,
    dates: String,
    contact_email: String,
}

fn load_mail_env() -> std::collections::HashMap<String, String> {
    // Load the backend-local file even when the process was started from another directory.
    let package_env = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join(".env");
    let file_values = package_mail_env_values(&package_env);
    let _ = dotenvy::from_path(&package_env);
    // Deployment variables take precedence. dotenvy also handles quoting and comments.
    let _ = dotenvy::dotenv();
    let _ = dotenvy::from_path("backend/.env");
    file_values
}

fn package_mail_env_values(package_env: &std::path::Path) -> std::collections::HashMap<String, String> {
    let mut file_values = std::collections::HashMap::new();
    if package_env.is_file() {
        match dotenvy::from_path_iter(&package_env) {
            Ok(entries) => {
                for entry in entries {
                    if let Ok((key, value)) = entry {
                        file_values.insert(key, value);
                    } else {
                        warn!("Could not parse an entry in the backend .env file.");
                    }
                }
            }
            Err(_) => warn!("Could not read the backend .env file."),
        }
    }
    file_values
}

impl MailConfig {
    fn from_env() -> Option<Self> {
        let file_values = load_mail_env();
        let get = |k: &str| mail_env_value(std::env::var(k).ok(), file_values.get(k));
        let transport = if let Some(api_key) = get("RESEND_API_KEY") {
            let Some(from) = get("RESEND_FROM") else {
                warn!("Resend is configured but RESEND_FROM is missing");
                return None;
            };
            MailTransport::Resend { api_key, from }
        } else {
            let host = get("SMTP_HOST");
            let username = get("SMTP_USERNAME");
            let password = get("SMTP_APP_PASSWORD").or_else(|| get("SMTP_PASSWORD"));
            let mut missing = Vec::new();
            if host.is_none() {
                missing.push("SMTP_HOST");
            }
            if username.is_none() {
                missing.push("SMTP_USERNAME");
            }
            if password.is_none() {
                missing.push("SMTP_APP_PASSWORD or SMTP_PASSWORD");
            }
            if !missing.is_empty() {
                warn!(
                    "Email delivery is not configured; set RESEND_API_KEY and RESEND_FROM or configure {}",
                    missing.join(", ")
                );
                return None;
            }
            let host = host?;
            let username = username?;
            let password = password.map(|value| {
                if host.eq_ignore_ascii_case("smtp.gmail.com") {
                    value.split_whitespace().collect()
                } else {
                    value
                }
            })?;
            MailTransport::Smtp {
                host,
                port: get("SMTP_PORT").and_then(|v| v.parse().ok()).unwrap_or(587),
                from_email: get("MAIL_FROM").unwrap_or_else(|| username.clone()),
                username,
                password,
            }
        };
        Some(Self {
            transport,
            from_name: get("MAIL_FROM_NAME").unwrap_or_else(|| "XPECTO".into()),
            venue: get("FEST_VENUE").unwrap_or_else(|| "IIT Mandi".into()),
            dates: get("FEST_DATES").unwrap_or_else(|| "20-22 February 2027".into()),
            contact_email: get("CONTACT_EMAIL").unwrap_or_else(|| "xpecto@students.iitmandi.ac.in".into()),
        })
    }
}

fn mail_env_value(environment_value: Option<String>, file_value: Option<&String>) -> Option<String> {
    environment_value
        .filter(|value| !value.trim().is_empty())
        .or_else(|| file_value.cloned().filter(|value| !value.trim().is_empty()))
        .map(|value| value.trim().to_string())
}

/// Call after `decide_registration` succeeds. Never returns an error; failures are logged.
pub async fn send_decision_email(reg: &RegistrationView) {
    let Some(cfg) = MailConfig::from_env() else {
        warn!("Email delivery is not configured; skipping decision email for registration {}", reg.id);
        return;
    };
    let Some(user) = reg.user.as_ref().filter(|u| !u.email.trim().is_empty()) else {
        warn!("registration {} has no user email; skipping decision email", reg.id);
        return;
    };

    let approved = match reg.status.as_str() {
        "approved" => true,
        "rejected" => false,
        _ => return,
    };

    let (subject, text, html) = build_email(&cfg, reg, &user.name, approved);

    let provider = cfg.transport.provider_name();
    match send(&cfg, &user.email, &user.name, &subject, text, html).await {
        Ok(()) => info!(
            "{} email accepted by {} for {} for registration {}",
            reg.status, provider, user.email, reg.id
        ),
        Err(e) => warn!(
            "failed to send {} email via {} to {} for registration {}: {}",
            reg.status, provider, user.email, reg.id, e
        ),
    }
}

async fn send(
    cfg: &MailConfig,
    to_email: &str,
    to_name: &str,
    subject: &str,
    text: String,
    html: String,
) -> anyhow::Result<()> {
    match &cfg.transport {
        MailTransport::Resend { api_key, from } => {
            let client = reqwest::Client::builder()
                .timeout(std::time::Duration::from_secs(15))
                .build()?;
            let response = client
                .post("https://api.resend.com/emails")
                .bearer_auth(api_key)
                .json(&serde_json::json!({
                    "from": from,
                    "to": [to_email.trim()],
                    "subject": subject,
                    "reply_to": cfg.contact_email,
                    "text": text,
                    "html": html,
                }))
                .send()
                .await?;
            if !response.status().is_success() {
                let status = response.status();
                let body = response.text().await?;
                anyhow::bail!("Resend API returned HTTP {status}: {body}");
            }
            Ok(())
        }
        MailTransport::Smtp {
            host,
            port,
            username,
            password,
            from_email,
        } => {
            let from: Mailbox = format!("{} <{}>", cfg.from_name, from_email).parse()?;
            let to: Mailbox =
                format!("{} <{}>", to_name.replace(['<', '>', '"'], ""), to_email.trim()).parse()?;

            let message = Message::builder()
                .from(from)
                .reply_to(cfg.contact_email.parse()?)
                .to(to)
                .subject(subject)
                .multipart(MultiPart::alternative_plain_html(text, html))?;

            let creds = Credentials::new(username.clone(), password.clone());
            // Port 465 = implicit TLS; anything else (587) = STARTTLS.
            let builder = if *port == 465 {
                AsyncSmtpTransport::<Tokio1Executor>::relay(host)?
            } else {
                AsyncSmtpTransport::<Tokio1Executor>::starttls_relay(host)?
            };
            let mailer = builder
                .port(*port)
                .credentials(creds)
                .timeout(Some(std::time::Duration::from_secs(10)))
                .build();
            mailer.send(message).await?;
            Ok(())
        }
    }
}

// ---------------------------------------------------------------------------
// Content
// ---------------------------------------------------------------------------

fn kind_label(kind: &str) -> &'static str {
    match kind {
        "event" => "event registration",
        "workshop" => "workshop registration",
        "pronite" => "pronite pass",
        "mess" => "mess registration",
        "accommodation" => "accommodation booking",
        _ => "registration",
    }
}

fn payment_label(m: &str) -> Option<&'static str> {
    match m {
        "upi" => Some("UPI"),
        "neft" => Some("NEFT"),
        "cheque" => Some("Cheque"),
        _ => None,
    }
}

/// The detail rows shown in both emails (label, value).
fn detail_rows(reg: &RegistrationView, user_name: &str, user_email: &str, user_college: &str) -> Vec<(String, String)> {
    let item = if reg.kind == "mess" { &reg.mess_name } else { &reg.target_name };
    let mut rows: Vec<(String, String)> = vec![
        ("Registration ID".into(), reg.id.clone()),
        ("Name".into(), user_name.to_string()),
        ("Email".into(), user_email.to_string()),
    ];
    if !user_college.trim().is_empty() {
        rows.push(("College".into(), user_college.to_string()));
    }
    rows.push(("Registered for".into(), item.clone()));
    if let Some(t) = reg.team_name.as_ref().filter(|t| !t.trim().is_empty()) {
        rows.push(("Team".into(), t.clone()));
    }
    if !reg.team_members.is_empty() {
        let names: Vec<&str> = reg.team_members.iter().map(|m| m.name.as_str()).collect();
        rows.push(("Team members".into(), names.join(", ")));
    }
    if reg.kind == "accommodation" {
        if reg.visit_days > 0 {
            rows.push(("Number of days".into(), reg.visit_days.to_string()));
        }
        if !reg.competition_names.is_empty() {
            rows.push(("Competitions".into(), reg.competition_names.join(", ")));
        }
    }
    rows.push(("Amount paid".into(), format!("Rs. {}", reg.amount)));
    if let Some(p) = payment_label(&reg.payment_method) {
        rows.push(("Payment method".into(), p.to_string()));
    }
    rows.push(("Transaction ID".into(), reg.transaction_id.clone()));
    rows
}

fn build_email(cfg: &MailConfig, reg: &RegistrationView, user_name: &str, approved: bool) -> (String, String, String) {
    let user = reg.user.as_ref();
    let email = user.map(|u| u.email.as_str()).unwrap_or("");
    let college = user.map(|u| u.college.as_str()).unwrap_or("");
    let rows = detail_rows(reg, user_name, email, college);
    let item = if reg.kind == "mess" { &reg.mess_name } else { &reg.target_name };
    let kind = kind_label(&reg.kind);

    let (subject, headline, intro, extra_title, extra_lines): (String, String, String, &str, Vec<String>) = if approved {
        (
            format!("XPECTO - Your {} is approved", kind),
            "Registration approved".to_string(),
            format!(
                "Hi {}, your payment has been verified and your {} for \"{}\" is approved.",
                user_name, kind, item
            ),
            "When you arrive at the campus",
            vec![
                format!("XPECTO takes place at {} on {}.", cfg.venue, cfg.dates),
                "Show this email (on your phone or printed) at the registration desk. The Registration ID above is what the team will use to verify you.".to_string(),
                "Carry your college ID card.".to_string(),
            ],
        )
    } else {
        let reason = reg
            .rejection_reason
            .as_deref()
            .map(str::trim)
            .filter(|r| !r.is_empty())
            .unwrap_or("No specific reason was recorded.");
        (
            format!("XPECTO - Your {} could not be approved", kind),
            "Registration not approved".to_string(),
            format!(
                "Hi {}, we could not approve your {} for \"{}\".",
                user_name, kind, item
            ),
            "Reason",
            vec![
                reason.to_string(),
                format!(
                    "If you think this is a mistake, or you need help, write to {} and quote your Registration ID.",
                    cfg.contact_email
                ),
            ],
        )
    };

    // ----- plain text -----
    let mut text = format!("{}\n\n{}\n\n", headline.to_uppercase(), intro);
    for (k, v) in &rows {
        text.push_str(&format!("{}: {}\n", k, v));
    }

    text.push_str(&format!("\n{}:\n", extra_title));
    for l in &extra_lines {
        text.push_str(&format!("- {}\n", l));
    }
    text.push_str("\n- Team XPECTO, IIT Mandi\n");

    // ----- HTML -----
    let accent = if approved { "#16a34a" } else { "#dc2626" };
    let row_html: String = rows
        .iter()
        .map(|(k, v)| {
            format!(
                "<tr><td style=\"padding:6px 12px 6px 0;color:#6b7280;font-size:13px;white-space:nowrap;vertical-align:top\">{}</td>\
                 <td style=\"padding:6px 0;font-size:14px;color:#111827;word-break:break-word\">{}</td></tr>",
                esc(k),
                esc(v)
            )
        })
        .collect();
    let extra_html: String = extra_lines
        .iter()
        .map(|l| format!("<li style=\"margin:4px 0\">{}</li>", esc(l)))
        .collect();

    let html = format!(
        "<!doctype html><html><body style=\"margin:0;padding:24px;background:#f3f4f6;font-family:Arial,Helvetica,sans-serif\">\
         <div style=\"max-width:560px;margin:0 auto;background:#ffffff;border-radius:10px;overflow:hidden\">\
         <div style=\"background:{accent};color:#ffffff;padding:18px 24px;font-size:20px;font-weight:bold\">{headline}</div>\
         <div style=\"padding:24px\">\
         <p style=\"margin:0 0 16px;font-size:15px;color:#111827;line-height:1.5\">{intro}</p>\
         <table style=\"border-collapse:collapse;width:100%\">{rows}</table>\
         <h3 style=\"margin:24px 0 8px;font-size:15px;color:#111827\">{extra_title}</h3>\
         <ul style=\"margin:0;padding-left:20px;font-size:14px;color:#374151;line-height:1.5\">{extra}</ul>\
         <p style=\"margin:24px 0 0;font-size:13px;color:#6b7280\">Team XPECTO, IIT Mandi</p>\
         </div></div></body></html>",
        accent = accent,
        headline = esc(&headline),
        intro = esc(&intro),
        rows = row_html,
        extra_title = esc(extra_title),
        extra = extra_html,
    );

    (subject, text, html)
}

/// Escape user-supplied text (names, reasons, team names) before putting it in HTML.
fn esc(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
        .replace('\'', "&#39;")
}

#[cfg(test)]
mod tests {
    use super::mail_env_value;

    #[test]
    fn blank_process_value_falls_back_to_env_file() {
        let file_value = "from-file".to_string();
        assert_eq!(
            mail_env_value(Some(" ".to_string()), Some(&file_value)),
            Some("from-file".to_string())
        );
    }

    #[test]
    fn nonblank_process_value_overrides_env_file() {
        let file_value = "from-file".to_string();
        assert_eq!(
            mail_env_value(Some("from-process".to_string()), Some(&file_value)),
            Some("from-process".to_string())
        );
    }

    #[test]
    fn package_env_file_includes_a_smtp_password_when_present() {
        let package_env = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join(".env");
        if package_env.is_file() {
            let values = super::package_mail_env_values(&package_env);
            let password = mail_env_value(None, values.get("SMTP_APP_PASSWORD"))
                .or_else(|| mail_env_value(None, values.get("SMTP_PASSWORD")));
            assert!(password.is_some());
        }
    }
}
