//! Invitation emails (DECISIONS D99; docs/sync-protocol.md → Projects → Invitation emails).
//!
//! When an owner invites an address, the server emails it a link to `<PUBLIC_URL>/invite#<project id>`: the
//! website's page that opens the project in Workdesk (`workdesk://project/<id>`) or, on a computer without the app,
//! goes on to the download section. The email is sent in the background once the invitation is stored; a failure is
//! logged (without addresses) and changes nothing else: the invitation still waits in the app. [`MailLimits`] keep
//! the server from being used to flood an address or to use up the sender's daily quota.

use std::num::NonZeroU32;
use std::sync::Arc;
use std::time::Duration;

use governor::{DefaultDirectRateLimiter, DefaultKeyedRateLimiter, Quota, RateLimiter};
use lettre::message::{Mailbox, MultiPart};
use lettre::transport::smtp::authentication::Credentials;
use lettre::{AsyncSmtpTransport, AsyncTransport, Message, Tokio1Executor};
use uuid::Uuid;

use crate::config::{MailConfig, SmtpTls};

/// How long one SMTP conversation may take.
const SMTP_TIMEOUT: Duration = Duration::from_secs(30);

/// A rendered email, before it gets its `From` (the server's `SMTP_FROM`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Email {
    /// The recipient's address.
    pub to: String,
    /// Replies go to the person who invited.
    pub reply_to: Option<Mailbox>,
    pub subject: String,
    pub text: String,
    pub html: String,
}

/// Emails a test server captured instead of sending (`test_support::spawn_with_mail`).
#[cfg(feature = "test-support")]
pub type Outbox = Arc<std::sync::Mutex<Vec<Email>>>;

enum Transport {
    Smtp(AsyncSmtpTransport<Tokio1Executor>),
    #[cfg(feature = "test-support")]
    Outbox(Outbox),
}

/// Why an email was not sent. Its text never contains an address or a credential, so it can be logged.
#[derive(Debug, thiserror::Error)]
pub enum MailError {
    #[error("the recipient address is not one an email can be sent to")]
    BadAddress,
    #[error("the email could not be built")]
    Build,
    #[error("{0}")]
    Smtp(String),
}

/// A short description of an SMTP failure: its kind and reply code, not the server's text (it may quote addresses).
fn describe(err: &lettre::transport::smtp::Error) -> String {
    let kind = if err.is_timeout() {
        "timed out"
    } else if err.is_tls() {
        "TLS failed"
    } else if err.is_permanent() {
        "refused (permanent)"
    } else if err.is_transient() {
        "refused (transient)"
    } else if err.is_client() {
        "client error"
    } else {
        "connection failed"
    };
    match err.status() {
        Some(code) => format!("SMTP {kind}, reply code {code}"),
        None => format!("SMTP {kind}"),
    }
}

/// Sends the server's emails.
pub struct Mailer {
    from: Mailbox,
    transport: Transport,
    limits: MailLimits,
}

impl Mailer {
    /// An SMTP mailer for `config` (no connection is made until the first email).
    pub fn smtp(config: &MailConfig) -> Result<Self, lettre::transport::smtp::Error> {
        let builder = match config.tls {
            SmtpTls::StartTls => {
                AsyncSmtpTransport::<Tokio1Executor>::starttls_relay(&config.host)?
            }
            SmtpTls::Tls => AsyncSmtpTransport::<Tokio1Executor>::relay(&config.host)?,
            SmtpTls::None => AsyncSmtpTransport::<Tokio1Executor>::builder_dangerous(&config.host),
        };
        let mut builder = builder.port(config.port).timeout(Some(SMTP_TIMEOUT));
        if let Some((user, password)) = &config.credentials {
            builder = builder.credentials(Credentials::new(user.clone(), password.clone()));
        }
        Ok(Mailer {
            from: config.from.clone(),
            transport: Transport::Smtp(builder.build()),
            limits: MailLimits::default(),
        })
    }

    /// A mailer that keeps what it sends in the returned outbox (tests).
    #[cfg(feature = "test-support")]
    pub fn outbox(from: Mailbox) -> (Self, Outbox) {
        let outbox = Outbox::default();
        let mailer = Mailer {
            from,
            transport: Transport::Outbox(outbox.clone()),
            limits: MailLimits::default(),
        };
        (mailer, outbox)
    }

    /// The sender of every email (`SMTP_FROM`).
    pub fn from(&self) -> &Mailbox {
        &self.from
    }

    pub fn limits(&self) -> &MailLimits {
        &self.limits
    }

    fn message(&self, email: &Email) -> Result<Message, MailError> {
        let to: Mailbox = email.to.parse().map_err(|_| MailError::BadAddress)?;
        let mut builder = Message::builder()
            .from(self.from.clone())
            .to(to)
            .subject(email.subject.clone());
        if let Some(reply_to) = &email.reply_to {
            builder = builder.reply_to(reply_to.clone());
        }
        builder
            .multipart(MultiPart::alternative_plain_html(
                email.text.clone(),
                email.html.clone(),
            ))
            .map_err(|_| MailError::Build)
    }

    /// Sends `email` now, without the limits (the `--send-test-email` check). The error is safe to log.
    pub async fn send(&self, email: &Email) -> Result<(), MailError> {
        let message = self.message(email)?;
        match &self.transport {
            Transport::Smtp(smtp) => smtp
                .send(message)
                .await
                .map(drop)
                .map_err(|err| MailError::Smtp(describe(&err))),
            #[cfg(feature = "test-support")]
            Transport::Outbox(outbox) => {
                outbox
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .push(email.clone());
                Ok(())
            }
        }
    }

    /// Sends an invitation in the background. `false` (and nothing is sent) when the address can't receive email or
    /// a limit is reached; the outcome of the sending itself is only logged.
    pub fn queue_invitation(
        self: &Arc<Self>,
        inviter: Uuid,
        project_id: Uuid,
        email: Email,
    ) -> bool {
        if self.message(&email).is_err() {
            tracing::info!(%project_id, "invitation email skipped: the address can't receive email");
            return false;
        }
        if !self.limits.allow(inviter, &email.to) {
            tracing::info!(%project_id, inviter = %inviter, "invitation email skipped: a sending limit was reached");
            return false;
        }
        let mailer = Arc::clone(self);
        tokio::spawn(async move {
            match mailer.send(&email).await {
                Ok(()) => tracing::info!(%project_id, "invitation email sent"),
                Err(err) => tracing::warn!(%project_id, error = %err, "invitation email not sent"),
            }
        });
        true
    }
}

// ---------------------------------------------------------------------------------------------------------------
// Limits
// ---------------------------------------------------------------------------------------------------------------

fn quota(burst: u32, refill_every: Duration) -> Quota {
    let burst = NonZeroU32::new(burst).unwrap_or(NonZeroU32::MIN);
    Quota::with_period(refill_every)
        .unwrap_or_else(|| Quota::per_hour(burst))
        .allow_burst(burst)
}

/// How many invitation emails go out. Each limit is a bucket that refills steadily:
///
/// | | burst | then |
/// |---|---|---|
/// | one address | 3 | one every 6 hours |
/// | one inviting account | 20 | one every 30 minutes |
/// | the whole server | 50 | one every 5 minutes (about 300 a day, under a mailbox provider's daily cap) |
///
/// An invitation over a limit is still stored; only its email is skipped (`emailed: false`).
pub struct MailLimits {
    per_address: DefaultKeyedRateLimiter<String>,
    per_inviter: DefaultKeyedRateLimiter<Uuid>,
    total: DefaultDirectRateLimiter,
}

impl Default for MailLimits {
    fn default() -> Self {
        MailLimits {
            per_address: RateLimiter::keyed(quota(3, Duration::from_secs(6 * 3600))),
            per_inviter: RateLimiter::keyed(quota(20, Duration::from_secs(30 * 60))),
            total: RateLimiter::direct(quota(50, Duration::from_secs(5 * 60))),
        }
    }
}

impl MailLimits {
    /// Counts one email from `inviter` to `address`; `false` when any limit is reached.
    pub fn allow(&self, inviter: Uuid, address: &str) -> bool {
        self.per_address.check_key(&address.to_string()).is_ok()
            && self.per_inviter.check_key(&inviter).is_ok()
            && self.total.check().is_ok()
    }

    /// Drops buckets that are full again (called periodically to bound memory).
    pub fn retain_recent(&self) {
        self.per_address.retain_recent();
        self.per_inviter.retain_recent();
    }
}

// ---------------------------------------------------------------------------------------------------------------
// The invitation email
// ---------------------------------------------------------------------------------------------------------------

/// The language of an email: the inviter's app language.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Locale {
    En,
    Vi,
    Zh,
}

impl Locale {
    /// The language of a tag such as `vi`, `vi-VN` or `zh-Hans`; English for anything else (or nothing).
    pub fn from_tag(tag: Option<&str>) -> Self {
        let primary = tag
            .unwrap_or_default()
            .trim()
            .split(['-', '_'])
            .next()
            .unwrap_or_default()
            .to_ascii_lowercase();
        match primary.as_str() {
            "vi" => Locale::Vi,
            "zh" => Locale::Zh,
            _ => Locale::En,
        }
    }

    fn tag(self) -> &'static str {
        match self {
            Locale::En => "en",
            Locale::Vi => "vi",
            Locale::Zh => "zh",
        }
    }
}

/// `<public_url>/invite#<project id>`: the website's page that opens the project in Workdesk.
pub fn invitation_link(public_url: &str, project_id: Uuid) -> String {
    format!("{public_url}/invite#{project_id}")
}

/// What an invitation email says.
#[derive(Debug, Clone)]
pub struct Invitation<'a> {
    pub project_id: Uuid,
    pub project_name: &'a str,
    /// The inviter's name ("" when the Google account has none: the address stands in).
    pub inviter_name: &'a str,
    pub inviter_email: &'a str,
    /// The invited address.
    pub invitee: &'a str,
    /// Joining makes the invitee a developer (sees only the tasks assigned to it), else a manager.
    pub developer: bool,
    pub locale: Locale,
}

/// One line of user-supplied text, safe for a subject: control characters (line breaks included) become spaces,
/// runs of spaces one, and it is cut to `max` characters.
fn one_line(raw: &str, max: usize) -> String {
    let cleaned: String = raw
        .chars()
        .map(|c| if c.is_control() { ' ' } else { c })
        .collect();
    let words: Vec<&str> = cleaned.split_whitespace().collect();
    let joined = words.join(" ");
    if joined.chars().count() <= max {
        joined
    } else {
        let mut cut: String = joined.chars().take(max.saturating_sub(1)).collect();
        cut.push('…');
        cut
    }
}

/// `text` for HTML content and attribute values.
fn escape(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&#39;"),
            c => out.push(c),
        }
    }
    out
}

/// The sentences of the email in one language. `who` is the inviter's name, `project` the project's.
struct Texts {
    subject: fn(&str, &str) -> String,
    preheader: &'static str,
    heading: &'static str,
    /// The lead sentence around three pieces: the inviter (name and address), the project.
    lead: (&'static str, &'static str, &'static str),
    /// What the role allows: as a manager, as a developer.
    role: (&'static str, &'static str),
    button: &'static str,
    after: &'static str,
    /// Around the invited address.
    account: (&'static str, &'static str),
    ignore: &'static str,
    fallback: &'static str,
    /// Around the inviter's address, the invited address and the inviter's name.
    footer: (&'static str, &'static str, &'static str, &'static str),
}

fn texts(locale: Locale) -> Texts {
    match locale {
        Locale::En => Texts {
            subject: |who, project| format!("{who} invited you to “{project}” on Workdesk"),
            preheader: "Open the project in Workdesk to join it.",
            heading: "You’re invited to a project",
            lead: ("", " invited you to work together on ", ", a shared board in Workdesk."),
            role: (
                "You join as a manager: you can work on every task of the board.",
                "You join as a developer: you see and work on the tasks assigned to you.",
            ),
            button: "Open the project",
            after: "The button opens Workdesk on your computer and takes you straight to the board. If Workdesk \
                    isn’t installed yet, it takes you to the download page instead. Workdesk is free.",
            account: (
                "Join with the Google account ",
                ": the invitation is for that address. Once you’re signed in, it also waits under the bell in Workdesk.",
            ),
            ignore: "Not expecting this? Just ignore this email. Nothing happens unless you join.",
            fallback: "If the button doesn’t work, copy this link into your browser:",
            footer: (
                "Workdesk is a kanban board and notes app that works offline. You got this email because ",
                " invited ",
                ". Reply to reach ",
                ".",
            ),
        },
        Locale::Vi => Texts {
            subject: |who, project| format!("{who} mời bạn vào “{project}” trên Workdesk"),
            preheader: "Mở project trong Workdesk để tham gia.",
            heading: "Bạn được mời vào một project",
            lead: ("", " đã mời bạn cùng làm việc trên ", ", một board dùng chung trong Workdesk."),
            role: (
                "Bạn tham gia với vai trò Manager: bạn làm việc được trên mọi task của board.",
                "Bạn tham gia với vai trò Developer: bạn thấy và làm việc trên các task được giao cho mình.",
            ),
            button: "Mở project",
            after: "Nút này mở Workdesk trên máy tính của bạn và đưa bạn thẳng tới board. Nếu máy chưa cài Workdesk, \
                    bạn sẽ được chuyển tới trang tải về. Workdesk miễn phí.",
            account: (
                "Hãy tham gia bằng tài khoản Google ",
                ", vì lời mời được gửi tới địa chỉ này. Sau khi đăng nhập, lời mời cũng hiện ở biểu tượng chuông trong Workdesk.",
            ),
            ignore: "Nếu bạn không biết về lời mời này, cứ bỏ qua email. Sẽ không có gì xảy ra nếu bạn không tham gia.",
            fallback: "Nếu nút không hoạt động, hãy sao chép liên kết này vào trình duyệt:",
            footer: (
                "Workdesk là ứng dụng bảng kanban và ghi chú dùng được cả khi offline. Bạn nhận email này vì ",
                " đã mời ",
                ". Trả lời email này để liên hệ ",
                ".",
            ),
        },
        Locale::Zh => Texts {
            subject: |who, project| format!("{who} 邀请你加入 Workdesk 上的“{project}”"),
            preheader: "在 Workdesk 中打开项目即可加入。",
            heading: "你收到了一个项目邀请",
            lead: ("", " 邀请你一起使用 Workdesk 中的共享看板", "。"),
            role: (
                "你将以管理者（Manager）身份加入：可以处理看板上的所有任务。",
                "你将以开发者（Developer）身份加入：可以查看和处理分配给你的任务。",
            ),
            button: "打开项目",
            after: "点击按钮会在你的电脑上打开 Workdesk，并直接进入该看板。如果还没有安装 Workdesk，则会跳转到下载页面。Workdesk 是免费的。",
            account: (
                "请使用 Google 账号 ",
                " 加入，邀请是发给这个地址的。登录后，邀请也会显示在 Workdesk 的铃铛图标下。",
            ),
            ignore: "不认识这个邀请？忽略这封邮件即可。除非你加入，否则什么都不会发生。",
            fallback: "如果按钮无法使用，请将此链接复制到浏览器中打开：",
            footer: (
                "Workdesk 是一款可离线使用的看板和笔记应用。你收到这封邮件，是因为 ",
                " 邀请了 ",
                "。直接回复即可联系 ",
                "。",
            ),
        },
    }
}

const FONT: &str =
    "'Nunito','Segoe UI',Roboto,Helvetica,Arial,'PingFang SC','Microsoft YaHei',sans-serif";
const PAPER: &str = "#fbf7ee";
const SURFACE: &str = "#fffdf8";
const INK: &str = "#26221f";
const INK_MUTED: &str = "#6b635a";
const HIGHLIGHT: &str = "#ffe27a";

impl Invitation<'_> {
    /// The email to the invited address, with links under `public_url` (the server's `PUBLIC_URL`).
    pub fn render(&self, public_url: &str) -> Email {
        let c = texts(self.locale);
        let link = invitation_link(public_url, self.project_id);
        let project = one_line(self.project_name, 100);
        let who = match one_line(self.inviter_name, 80) {
            name if name.is_empty() => self.inviter_email.to_string(),
            name => name,
        };
        let shows_address = who != self.inviter_email;
        let inviter_text = if shows_address {
            match self.locale {
                Locale::Zh => format!("{who}（{}）", self.inviter_email),
                _ => format!("{who} ({})", self.inviter_email),
            }
        } else {
            who.clone()
        };
        let project_quoted = format!("“{project}”");

        let subject = (c.subject)(&one_line(&who, 60), &one_line(&project, 60));
        let lead = format!(
            "{}{inviter_text}{}{project_quoted}{}",
            c.lead.0, c.lead.1, c.lead.2
        );
        let role = if self.developer { c.role.1 } else { c.role.0 };
        let account = format!("{}{}{}", c.account.0, self.invitee, c.account.1);
        let footer = format!(
            "{}{}{}{}{}{who}{}",
            c.footer.0, self.inviter_email, c.footer.1, self.invitee, c.footer.2, c.footer.3
        );

        let text = format!(
            "{heading}\n\n{lead}\n\n{role}\n\n{button}: {link}\n\n{after}\n\n{account}\n\n{ignore}\n\n-- \n{footer}\n",
            heading = c.heading,
            button = c.button,
            after = c.after,
            ignore = c.ignore,
        );

        let inviter_html = if shows_address {
            match self.locale {
                Locale::Zh => format!(
                    "<strong>{}</strong>（{}）",
                    escape(&who),
                    escape(self.inviter_email)
                ),
                _ => format!(
                    "<strong>{}</strong> ({})",
                    escape(&who),
                    escape(self.inviter_email)
                ),
            }
        } else {
            format!("<strong>{}</strong>", escape(&who))
        };
        let project_html = format!(
            "<strong style=\"background:{HIGHLIGHT};padding:0 4px;border-radius:4px;\">{}</strong>",
            escape(&project_quoted)
        );
        let lead_html = format!(
            "{}{inviter_html}{}{project_html}{}",
            escape(c.lead.0),
            escape(c.lead.1),
            escape(c.lead.2)
        );
        let account_html = format!(
            "{}<strong>{}</strong>{}",
            escape(c.account.0),
            escape(self.invitee),
            escape(c.account.1)
        );
        let footer_html = escape(&footer);
        let link_html = escape(&link);
        let icon = escape(&format!("{public_url}/assets/img/icon-256.png"));
        let p = |margin: &str, size: u32, color: &str| {
            format!("margin:{margin};font-family:{FONT};font-size:{size}px;line-height:1.55;color:{color};")
        };

        let html = format!(
            r#"<!doctype html>
<html lang="{lang}">
<head>
<meta charset="utf-8">
<meta name="viewport" content="width=device-width, initial-scale=1">
<meta name="color-scheme" content="light">
<meta name="supported-color-schemes" content="light">
<title>{title}</title>
</head>
<body style="margin:0;padding:0;background:{PAPER};">
<div style="display:none;max-height:0;overflow:hidden;opacity:0;color:{PAPER};">{preheader}</div>
<table role="presentation" width="100%" cellpadding="0" cellspacing="0" border="0" style="background:{PAPER};">
<tr><td align="center" style="padding:32px 16px;">
<table role="presentation" width="100%" cellpadding="0" cellspacing="0" border="0" style="max-width:520px;">
<tr><td style="padding:0 4px 16px;">
<img src="{icon}" width="36" height="36" alt="" style="vertical-align:middle;border:0;">
<span style="vertical-align:middle;padding-left:8px;font-family:{FONT};font-size:20px;font-weight:700;color:{INK};">Workdesk</span>
</td></tr>
<tr><td style="background:{SURFACE};border:2px solid {INK};border-radius:14px;box-shadow:4px 4px 0 {INK};padding:28px;">
<h1 style="margin:0 0 14px;font-family:{FONT};font-size:22px;line-height:1.3;font-weight:700;color:{INK};">{heading}</h1>
<p style="{p_lead}">{lead_html}</p>
<p style="{p_role}">{role_html}</p>
<table role="presentation" cellpadding="0" cellspacing="0" border="0"><tr>
<td style="background:{INK};border-radius:10px;">
<a href="{link_html}" style="display:inline-block;padding:12px 22px;font-family:{FONT};font-size:16px;font-weight:700;line-height:1.2;color:{PAPER};text-decoration:none;border-radius:10px;">{button}</a>
</td></tr></table>
<p style="{p_after}">{after}</p>
<p style="{p_more}">{account_html}</p>
<p style="{p_more}">{ignore}</p>
</td></tr>
<tr><td style="padding:20px 4px 0;">
<p style="{p_foot}">{fallback}<br><a href="{link_html}" style="color:{INK};word-break:break-all;">{link_html}</a></p>
<p style="{p_foot_last}">{footer_html}</p>
</td></tr>
</table>
</td></tr>
</table>
</body>
</html>
"#,
            lang = self.locale.tag(),
            title = escape(&subject),
            preheader = escape(c.preheader),
            heading = escape(c.heading),
            button = escape(c.button),
            after = escape(c.after),
            ignore = escape(c.ignore),
            fallback = escape(c.fallback),
            p_lead = p("0 0 10px", 16, INK),
            p_role = p("0 0 24px", 14, INK),
            role_html = escape(role),
            p_after = p("20px 0 0", 14, INK_MUTED),
            p_more = p("12px 0 0", 14, INK_MUTED),
            p_foot = p("0", 12, INK_MUTED),
            p_foot_last = p("14px 0 0", 12, INK_MUTED),
        );

        let reply_to = self
            .inviter_email
            .parse()
            .ok()
            .map(|email| Mailbox::new(Some(one_line(&who, 80)), email));

        Email {
            to: self.invitee.to_string(),
            reply_to,
            subject,
            text,
            html,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn invitation(locale: Locale) -> Invitation<'static> {
        Invitation {
            project_id: Uuid::parse_str("0b6c1d1e-2f3a-4b5c-8d9e-0f1a2b3c4d5e").unwrap(),
            project_name: "Website <relaunch>",
            inviter_name: "Ada \"A\" Lovelace",
            inviter_email: "ada@example.com",
            invitee: "bo@example.com",
            developer: false,
            locale,
        }
    }

    #[test]
    fn locales_follow_the_primary_tag() {
        assert_eq!(Locale::from_tag(Some("vi")), Locale::Vi);
        assert_eq!(Locale::from_tag(Some(" vi-VN ")), Locale::Vi);
        assert_eq!(Locale::from_tag(Some("zh_Hans")), Locale::Zh);
        assert_eq!(Locale::from_tag(Some("ZH")), Locale::Zh);
        for other in [
            None,
            Some(""),
            Some("en-GB"),
            Some("fr"),
            Some("vietnamese"),
        ] {
            assert_eq!(Locale::from_tag(other), Locale::En, "{other:?}");
        }
    }

    #[test]
    fn the_email_links_to_the_project_and_escapes_names() {
        let email = invitation(Locale::En).render("https://workdesk.example.com");
        let link = "https://workdesk.example.com/invite#0b6c1d1e-2f3a-4b5c-8d9e-0f1a2b3c4d5e";
        assert_eq!(email.to, "bo@example.com");
        assert_eq!(
            email.subject,
            "Ada \"A\" Lovelace invited you to “Website <relaunch>” on Workdesk"
        );
        let reply_to = email.reply_to.clone().expect("reply-to");
        assert_eq!(reply_to.email.to_string(), "ada@example.com");
        assert_eq!(reply_to.name.as_deref(), Some("Ada \"A\" Lovelace"));

        assert!(email.text.contains(&format!("Open the project: {link}")));
        assert!(email
            .text
            .contains("Ada \"A\" Lovelace (ada@example.com) invited you to work together on “Website <relaunch>”"));
        assert!(email
            .text
            .contains("Join with the Google account bo@example.com"));
        assert!(email.text.contains("You join as a manager"));
        let mut developer = invitation(Locale::En);
        developer.developer = true;
        let developer = developer.render("https://workdesk.example.com");
        assert!(developer.text.contains("You join as a developer"));
        assert!(developer.html.contains("You join as a developer"));

        assert_eq!(email.html.matches(&format!("href=\"{link}\"")).count(), 2);
        assert!(email.html.contains("Ada &quot;A&quot; Lovelace"));
        assert!(email.html.contains("Website &lt;relaunch&gt;"));
        assert!(!email.html.contains("<relaunch>"));
        assert!(email.html.contains("<html lang=\"en\">"));
        assert!(email
            .html
            .contains("https://workdesk.example.com/assets/img/icon-256.png"));
    }

    #[test]
    fn each_language_has_its_own_text() {
        let vi = invitation(Locale::Vi).render("https://w.example");
        assert_eq!(
            vi.subject,
            "Ada \"A\" Lovelace mời bạn vào “Website <relaunch>” trên Workdesk"
        );
        assert!(vi.text.contains("Mở project: https://w.example/invite#"));
        assert!(vi.html.contains("<html lang=\"vi\">"));
        let zh = invitation(Locale::Zh).render("https://w.example");
        assert!(zh.subject.contains("邀请你加入"));
        assert!(zh.text.contains("Ada \"A\" Lovelace（ada@example.com）"));
        assert!(zh.html.contains("<html lang=\"zh\">"));
    }

    #[test]
    fn names_are_cleaned_for_the_subject() {
        let mut inv = invitation(Locale::En);
        inv.project_name = "Line one\r\nBcc: someone@example.com";
        inv.inviter_name = "";
        let email = inv.render("https://w.example");
        assert!(!email.subject.contains(['\r', '\n']));
        assert!(email
            .subject
            .starts_with("ada@example.com invited you to “Line one Bcc:"));
        // Without a name, the address is not repeated in brackets.
        assert!(email
            .text
            .contains("ada@example.com invited you to work together"));
        assert!(!email.text.contains("(ada@example.com)"));

        let long = "x".repeat(300);
        assert_eq!(one_line(&long, 60).chars().count(), 60);
        assert!(one_line(&long, 60).ends_with('…'));
        assert_eq!(one_line("  a \t b\u{0}c ", 60), "a b c");
    }

    #[test]
    fn limits_cap_one_address_one_inviter_and_the_server() {
        let limits = MailLimits::default();
        let ada = Uuid::now_v7();
        for _ in 0..3 {
            assert!(limits.allow(ada, "bo@example.com"));
        }
        assert!(
            !limits.allow(ada, "bo@example.com"),
            "a fourth email to one address"
        );
        for i in 0..17 {
            assert!(limits.allow(ada, &format!("p{i}@example.com")));
        }
        assert!(
            !limits.allow(ada, "p99@example.com"),
            "a 21st email from one account"
        );
        // The server-wide bucket: 50 at once, whoever sends.
        let mut sent = 0;
        for i in 0..100 {
            if limits.allow(Uuid::now_v7(), &format!("q{i}@example.com")) {
                sent += 1;
            }
        }
        // 20 of the 50 went out above (a refused email takes no token from the later buckets).
        assert_eq!(sent, 30);
        assert!(!limits.allow(Uuid::now_v7(), "last@example.com"));
    }

    #[cfg(feature = "test-support")]
    #[tokio::test]
    async fn the_outbox_keeps_what_is_sent() {
        let (mailer, outbox) = Mailer::outbox("Workdesk <noreply@example.com>".parse().unwrap());
        let mailer = Arc::new(mailer);
        let email = invitation(Locale::En).render("https://w.example");
        assert!(mailer.queue_invitation(Uuid::now_v7(), Uuid::now_v7(), email.clone()));
        for _ in 0..50 {
            if !outbox.lock().unwrap().is_empty() {
                break;
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        assert_eq!(*outbox.lock().unwrap(), vec![email]);

        let mut bad = invitation(Locale::En).render("https://w.example");
        bad.to = "not an address".into();
        assert!(!mailer.queue_invitation(Uuid::now_v7(), Uuid::now_v7(), bad));
    }
}
