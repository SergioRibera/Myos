//! Sending one-time sign-in codes.
//!
//! The code and the address are never logged: failures are reported by
//! kind only.

use std::future::Future;
use std::pin::Pin;
use std::sync::{Arc, Mutex, PoisonError};

use lettre::message::header::ContentType;
use lettre::message::{Mailbox, Message};
use lettre::transport::smtp::AsyncSmtpTransport;
use lettre::{AsyncTransport as _, Tokio1Executor};

/// A future a [`Mailer`] returns.
pub type MailFuture<'a> = Pin<Box<dyn Future<Output = Result<(), MailError>> + Send + 'a>>;

/// Sending failed.
#[derive(Debug, thiserror::Error)]
pub enum MailError {
    /// The address cannot be used as a recipient.
    #[error("invalid recipient")]
    Recipient,
    /// The message could not be built.
    #[error("message could not be built")]
    Build,
    /// The SMTP server refused or could not be reached.
    #[error("SMTP delivery failed")]
    Smtp,
    /// The SMTP URL is not valid.
    #[error("invalid SMTP URL")]
    Config,
}

/// Language of the code mail.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MailLanguage {
    /// English.
    English,
    /// Spanish.
    Spanish,
}

impl MailLanguage {
    /// Pick from a BCP 47 tag (`es`, `es-AR`, …); English otherwise.
    #[must_use]
    pub fn from_tag(tag: Option<&str>) -> Self {
        match tag.map(|tag| {
            tag.split(['-', '_'])
                .next()
                .unwrap_or("")
                .to_ascii_lowercase()
        }) {
            Some(primary) if primary == "es" => Self::Spanish,
            _ => Self::English,
        }
    }

    /// Subject and body of the code mail.
    #[must_use]
    pub fn compose(self, code: &str, minutes: u32) -> (String, String) {
        match self {
            Self::English => (
                format!("{code} is your Myos code"),
                format!(
                    "Your Myos sign-in code is {code}.\n\nIt expires in {minutes} minutes. If you did not ask for it, ignore this message.\n"
                ),
            ),
            Self::Spanish => (
                format!("{code} es tu código de Myos"),
                format!(
                    "Tu código para entrar en Myos es {code}.\n\nVence en {minutes} minutos. Si no lo pediste, ignora este mensaje.\n"
                ),
            ),
        }
    }
}

/// Sends sign-in codes.
pub trait Mailer: Send + Sync + 'static {
    /// Mail `code` to `to`.
    fn send_code<'a>(
        &'a self,
        to: &'a str,
        code: &'a str,
        language: MailLanguage,
        minutes: u32,
    ) -> MailFuture<'a>;
}

/// SMTP over TLS, configured by `MYOS_SMTP_URL`
/// (`smtps://user:password@host:465` or `smtp://user:password@host:587?tls=required`)
/// and `MYOS_MAIL_FROM` (`Myos <no-reply@example.com>`).
pub struct SmtpMailer {
    transport: AsyncSmtpTransport<Tokio1Executor>,
    from: Mailbox,
}

impl std::fmt::Debug for SmtpMailer {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SmtpMailer").finish_non_exhaustive()
    }
}

impl SmtpMailer {
    /// Mailer from an SMTP URL and a sender.
    pub fn new(url: &str, from: &str) -> Result<Self, MailError> {
        let transport = AsyncSmtpTransport::<Tokio1Executor>::from_url(url)
            .map_err(|_| MailError::Config)?
            .build();
        let from = from.parse().map_err(|_| MailError::Config)?;
        Ok(Self { transport, from })
    }
}

impl Mailer for SmtpMailer {
    fn send_code<'a>(
        &'a self,
        to: &'a str,
        code: &'a str,
        language: MailLanguage,
        minutes: u32,
    ) -> MailFuture<'a> {
        Box::pin(async move {
            let (subject, body) = language.compose(code, minutes);
            let message = Message::builder()
                .from(self.from.clone())
                .to(to.parse().map_err(|_| MailError::Recipient)?)
                .subject(subject)
                .header(ContentType::TEXT_PLAIN)
                .body(body)
                .map_err(|_| MailError::Build)?;
            self.transport
                .send(message)
                .await
                .map(|_| ())
                .map_err(|_| MailError::Smtp)
        })
    }
}

/// No mail transport configured: sending fails, so sign-in by mail is
/// unavailable while Apple and Google keep working.
#[derive(Debug, Clone, Copy, Default)]
pub struct NoMailer;

impl Mailer for NoMailer {
    fn send_code<'a>(
        &'a self,
        _to: &'a str,
        _code: &'a str,
        _language: MailLanguage,
        _minutes: u32,
    ) -> MailFuture<'a> {
        Box::pin(async { Err(MailError::Config) })
    }
}

/// A sent code, kept by [`MemoryMailer`].
#[derive(Clone, PartialEq, Eq)]
pub struct SentCode {
    /// Recipient.
    pub to: String,
    /// Code.
    pub code: String,
}

impl std::fmt::Debug for SentCode {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("SentCode(..)")
    }
}

/// Keeps codes in memory instead of mailing them (tests, local
/// development without SMTP).
#[derive(Debug, Clone, Default)]
pub struct MemoryMailer {
    sent: Arc<Mutex<Vec<SentCode>>>,
}

impl MemoryMailer {
    /// The last code sent to `to`.
    #[must_use]
    pub fn last_code(&self, to: &str) -> Option<String> {
        self.sent
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .iter()
            .rev()
            .find(|sent| sent.to == to)
            .map(|sent| sent.code.clone())
    }

    /// Codes sent so far.
    #[must_use]
    pub fn count(&self) -> usize {
        self.sent
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .len()
    }
}

impl Mailer for MemoryMailer {
    fn send_code<'a>(
        &'a self,
        to: &'a str,
        code: &'a str,
        _language: MailLanguage,
        _minutes: u32,
    ) -> MailFuture<'a> {
        self.sent
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .push(SentCode {
                to: to.to_owned(),
                code: code.to_owned(),
            });
        Box::pin(async { Ok(()) })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn language_and_text() {
        assert_eq!(MailLanguage::from_tag(Some("es-AR")), MailLanguage::Spanish);
        assert_eq!(MailLanguage::from_tag(Some("pt")), MailLanguage::English);
        assert_eq!(MailLanguage::from_tag(None), MailLanguage::English);
        let (subject, body) = MailLanguage::Spanish.compose("123456", 10);
        assert!(subject.starts_with("123456"));
        assert!(body.contains("10 minutos"));
        assert!(SmtpMailer::new("not a url", "a@b.c").is_err());
        assert!(
            SmtpMailer::new(
                "smtps://u:p@smtp.example.com:465",
                "Myos <no-reply@example.com>"
            )
            .is_ok()
        );
    }
}
