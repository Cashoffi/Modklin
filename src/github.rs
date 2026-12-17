use serde::Deserialize;
use std::{
    sync::mpsc::{Receiver, Sender},
    time::{Duration, Instant},
};
const CLIENT: &str = "Ov23liMgU8WFrAKvYFpK";
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Error {
    Network,
    Denied,
    Expired,
    Service,
    Vault,
}
type Result<T> = std::result::Result<T, Error>;
#[cfg(windows)]
pub mod vault {
    use super::*;
    fn entry() -> Result<keyring::Entry> {
        keyring::Entry::new("Modklin", "github.com").map_err(|_| Error::Vault)
    }
    pub fn read() -> Result<Option<String>> {
        match entry()?.get_password() {
            Ok(s) => Ok(Some(s)),
            Err(keyring::Error::NoEntry) => Ok(None),
            Err(_) => Err(Error::Vault),
        }
    }
    pub fn write(token: &str) -> Result<()> {
        entry()?.set_password(token).map_err(|_| Error::Vault)
    }
    pub fn remove() -> Result<()> {
        match entry()?.delete_credential() {
            Ok(()) | Err(keyring::Error::NoEntry) => Ok(()),
            Err(_) => Err(Error::Vault),
        }
    }
}
#[cfg(not(windows))]
pub mod vault {
    use super::*;
    pub fn read() -> Result<Option<String>> {
        Err(Error::Vault)
    }
    pub fn write(_: &str) -> Result<()> {
        Err(Error::Vault)
    }
    pub fn remove() -> Result<()> {
        Err(Error::Vault)
    }
}
#[derive(Deserialize)]
struct Device {
    device_code: String,
    user_code: String,
    verification_uri: String,
    expires_in: u64,
    interval: Option<u64>,
}
#[derive(Deserialize)]
pub struct User {
    pub login: String,
    pub name: Option<String>,
    pub email: Option<String>,
}
#[derive(Deserialize)]
struct Email {
    email: String,
    primary: bool,
    verified: bool,
}
#[derive(Deserialize)]
struct Reply {
    access_token: Option<String>,
    error: Option<String>,
    interval: Option<u64>,
}
fn parse(reply: Reply, interval: &mut u64) -> Result<Option<String>> {
    match reply.error.as_deref() {
        Some("authorization_pending") => Ok(None),
        Some("slow_down") => {
            *interval = interval
                .saturating_add(5)
                .max(reply.interval.unwrap_or_default());
            Ok(None)
        }
        Some("expired_token") => Err(Error::Expired),
        Some("access_denied") => Err(Error::Denied),
        Some(_) => Err(Error::Service),
        None => reply
            .access_token
            .filter(|s| !s.is_empty())
            .map(Some)
            .ok_or(Error::Service),
    }
}
fn agent() -> ureq::Agent {
    ureq::Agent::config_builder()
        .user_agent("Modklin")
        .timeout_global(Some(Duration::from_secs(20)))
        .max_redirects(0)
        .build()
        .into()
}
fn decode<T: serde::de::DeserializeOwned>(
    response: std::result::Result<ureq::http::Response<ureq::Body>, ureq::Error>,
) -> Result<T> {
    let mut response = response.map_err(|e| match e {
        ureq::Error::StatusCode(_) => Error::Service,
        _ => Error::Network,
    })?;
    response.body_mut().read_json().map_err(|_| Error::Service)
}
pub fn profile(token: &str) -> Result<User> {
    let client = agent();
    let get = |url: &str| {
        client
            .get(url)
            .header("Authorization", format!("Bearer {token}"))
            .call()
    };
    let mut user: User = decode(get("https://api.github.com/user"))?;
    if user.email.as_deref().is_none_or(str::is_empty) {
        let emails: Vec<Email> = decode(get("https://api.github.com/user/emails"))?;
        user.email = emails
            .into_iter()
            .filter(|e| e.verified)
            .max_by_key(|e| e.primary)
            .map(|e| e.email);
    }
    Ok(user)
}
#[derive(Deserialize)]
struct Repository {
    full_name: String,
}
pub fn repositories() -> Result<Vec<String>> {
    let token = vault::read()?.ok_or(Error::Denied)?;
    let client = agent();
    let mut names = Vec::new();
    for page in 1..=100 {
        let repos: Vec<Repository> = decode(
            client
                .get(format!(
                    "https://api.github.com/user/repos?per_page=100&sort=updated&page={page}"
                ))
                .header("Authorization", format!("Bearer {token}"))
                .call(),
        )?;
        let last = repos.len() < 100;
        names.extend(repos.into_iter().map(|repo| repo.full_name));
        if last {
            break;
        }
    }
    Ok(names)
}
pub fn create_repository(name: &str, private: bool) -> Result<String> {
    let token = vault::read()?.ok_or(Error::Denied)?;
    let repo: Repository = decode(
        agent()
            .post("https://api.github.com/user/repos")
            .header("Authorization", format!("Bearer {token}"))
            .send_json(serde_json::json!({"name":name,"private":private})),
    )?;
    Ok(repo.full_name)
}
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Invitation {
    Sent,
    AlreadyMember,
    Granted,
}
fn invitation_status(status: u16) -> Result<Invitation> {
    match status {
        201 => Ok(Invitation::Sent),
        204 => Ok(Invitation::Granted),
        _ => Err(Error::Service),
    }
}
fn invite_error(error: ureq::Error) -> Error {
    match error {
        ureq::Error::StatusCode(401) => Error::Denied,
        ureq::Error::StatusCode(_) => Error::Service,
        _ => Error::Network,
    }
}
pub fn invite(repo: &str, login: &str) -> Result<Invitation> {
    let token = vault::read()?.ok_or(Error::Denied)?;
    let url = format!("https://api.github.com/repos/{repo}/collaborators/{login}");
    let client = agent();
    // PUT can also change an existing collaborator's role. Only invite non-members.
    match client
        .get(&url)
        .header("Authorization", format!("Bearer {token}"))
        .call()
    {
        Ok(response) if response.status().as_u16() == 204 => return Ok(Invitation::AlreadyMember),
        Err(ureq::Error::StatusCode(404)) => {}
        Err(e) => return Err(invite_error(e)),
        _ => return Err(Error::Service),
    }
    let response = client
        .put(&url)
        .header("Authorization", format!("Bearer {token}"))
        .send_json(serde_json::json!({"permission":"push"}))
        .map_err(invite_error)?;
    invitation_status(response.status().as_u16())
}
#[test]
fn invitation_responses() {
    assert_eq!(invitation_status(201), Ok(Invitation::Sent));
    assert_eq!(invitation_status(204), Ok(Invitation::Granted));
    assert_eq!(invitation_status(403), Err(Error::Service));
    assert_eq!(invite_error(ureq::Error::StatusCode(401)), Error::Denied);
}
pub enum Event {
    Code(String, String),
    Authorized(User, String),
    Done(Option<User>),
    Failed(Error),
}
pub fn login(tx: &Sender<Event>, cancel: Receiver<()>, wake: impl Fn()) -> Result<()> {
    let client = agent();
    let device: Device = decode(
        client
            .post("https://github.com/login/device/code")
            .header("Accept", "application/json")
            .send_form([
                ("client_id", CLIENT),
                ("scope", "repo read:user user:email"),
            ]),
    )?;
    if device.verification_uri != "https://github.com/login/device" {
        return Err(Error::Service);
    }
    let start = Instant::now();
    let ttl = Duration::from_secs(device.expires_in.min(3600));
    let mut interval = device.interval.unwrap_or(5).max(1);
    if tx
        .send(Event::Code(device.user_code, device.verification_uri))
        .is_err()
    {
        return Ok(());
    }
    wake();
    loop {
        let wait = Duration::from_secs(interval).min(ttl.saturating_sub(start.elapsed()));
        if !matches!(
            cancel.recv_timeout(wait),
            Err(std::sync::mpsc::RecvTimeoutError::Timeout)
        ) {
            return Ok(());
        }
        if start.elapsed() >= ttl {
            return Err(Error::Expired);
        }
        let reply = decode(
            client
                .post("https://github.com/login/oauth/access_token")
                .header("Accept", "application/json")
                .send_form([
                    ("client_id", CLIENT),
                    ("device_code", device.device_code.as_str()),
                    ("grant_type", "urn:ietf:params:oauth:grant-type:device_code"),
                ]),
        )?;
        if let Some(token) = parse(reply, &mut interval)? {
            if !matches!(cancel.try_recv(), Err(std::sync::mpsc::TryRecvError::Empty)) {
                return Ok(());
            }
            let user = profile(&token)?;
            let _ = tx.send(Event::Authorized(user, token));
            return Ok(());
        }
    }
}
#[test]
fn polling_replies() {
    let mut interval = 5;
    let mut poll = |s| parse(serde_json::from_str(s).unwrap(), &mut interval);
    assert_eq!(poll(r#"{"error":"authorization_pending"}"#), Ok(None));
    assert_eq!(poll(r#"{"error":"slow_down","interval":10}"#), Ok(None));
    assert_eq!(poll(r#"{"error":"expired_token"}"#), Err(Error::Expired));
    assert_eq!(poll(r#"{"error":"access_denied"}"#), Err(Error::Denied));
    assert_eq!(poll(r#"{"error":"other"}"#), Err(Error::Service));
    assert_eq!(
        poll(r#"{"access_token":"sample"}"#),
        Ok(Some("sample".into()))
    );
    assert_eq!(interval, 10);
}
