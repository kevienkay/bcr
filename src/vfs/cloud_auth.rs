use anyhow::{anyhow, ensure, Result};
use base64::{engine::general_purpose::URL_SAFE_NO_PAD, Engine as _};
use reqwest::{blocking::Client, Url};
use ring::{
    digest,
    rand::{SecureRandom, SystemRandom},
};
use serde::Deserialize;
use std::{
    collections::BTreeMap,
    io::{BufRead, BufReader, Read as _, Write as _},
    net::{Ipv4Addr, TcpListener, TcpStream},
    sync::{
        atomic::{AtomicBool, Ordering},
        Mutex,
    },
    time::{Duration, Instant},
};

const CALLBACK: &str = "http://127.0.0.1:53682/bcr-oauth";
static SESSIONS: Mutex<BTreeMap<Provider, Session>> = Mutex::new(BTreeMap::new());

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum Provider {
    OneDrive,
    Dropbox,
}

impl Provider {
    fn configuration(self) -> (&'static str, &'static str, &'static str, &'static str) {
        match self {
            Self::OneDrive => (
                "BCR_ONEDRIVE_CLIENT_ID",
                "https://login.microsoftonline.com/common/oauth2/v2.0/authorize",
                "https://login.microsoftonline.com/common/oauth2/v2.0/token",
                "https://graph.microsoft.com/Files.ReadWrite",
            ),
            Self::Dropbox => (
                "BCR_DROPBOX_CLIENT_ID",
                "https://www.dropbox.com/oauth2/authorize",
                "https://api.dropboxapi.com/oauth2/token",
                "files.metadata.read files.content.read files.content.write",
            ),
        }
    }
}

struct Session {
    access: String,
    until: Instant,
    remembered: bool,
}

#[derive(Deserialize)]
struct Reply {
    access_token: String,
    expires_in: u64,
    refresh_token: Option<String>,
}

impl Provider {
    fn client_id(self) -> Result<String> {
        let key = self.configuration().0;
        std::env::var(key)
            .ok()
            .filter(|id| !id.trim().is_empty())
            .ok_or_else(|| anyhow!("请先配置 {key}，并为 OAuth 应用登记回调 {CALLBACK}"))
    }

    fn entry(self, id: &str) -> Result<keyring::Entry> {
        Ok(keyring::Entry::new(
            "com.duetdiff.cloud",
            &format!("{}-{id}", self.configuration().0),
        )?)
    }

    fn request(self, params: &[(&str, &str)]) -> Result<Reply> {
        let client = Client::builder()
            .timeout(Duration::from_secs(15))
            .redirect(reqwest::redirect::Policy::none())
            .build()?;
        let response = client.post(self.configuration().2).form(params).send()?;
        ensure!(
            response.status().is_success(),
            "云盘授权交换失败 · HTTP {}",
            response.status()
        );
        let reply: Reply = serde_json::from_reader(response.take(128 * 1024))?;
        ensure!(
            !reply.access_token.is_empty() && reply.expires_in > 0,
            "云盘未返回有效授权"
        );
        Ok(reply)
    }

    fn refresh(self) -> Result<Session> {
        let id = self.client_id()?;
        let entry = self.entry(&id)?;
        let secret = entry.get_password()?;
        let reply = self.request(&[
            ("grant_type", "refresh_token"),
            ("client_id", &id),
            ("refresh_token", &secret),
        ])?;
        if let Some(next) = reply
            .refresh_token
            .as_deref()
            .filter(|s| !s.is_empty() && *s != secret)
        {
            entry.set_password(next)?;
        }
        Session::new(reply, true)
    }

    pub fn saved_login(self, forget: bool) -> Result<()> {
        let mut sessions = SESSIONS.lock().map_err(|_| anyhow!("云盘授权状态不可用"))?;
        if forget {
            sessions.remove(&self);
            match self.entry(&self.client_id()?)?.delete_credential() {
                Ok(()) | Err(keyring::Error::NoEntry) => {}
                Err(e) => return Err(e.into()),
            }
        } else {
            sessions.insert(self, self.refresh()?);
        }
        Ok(())
    }
}

impl Session {
    fn new(reply: Reply, remembered: bool) -> Result<Self> {
        let until = Instant::now()
            .checked_add(Duration::from_secs(reply.expires_in))
            .ok_or_else(|| anyhow!("云盘授权有效期无效"))?;
        Ok(Self {
            access: reply.access_token,
            until,
            remembered,
        })
    }
}

pub(crate) fn token(provider: Provider) -> Result<Option<String>> {
    let mut sessions = SESSIONS.lock().map_err(|_| anyhow!("云盘授权状态不可用"))?;
    let Some(session) = sessions.get_mut(&provider) else {
        return Ok(None);
    };
    if session.until <= Instant::now() {
        ensure!(session.remembered, "云盘授权已过期，请重新登录");
        *session = provider.refresh()?;
    }
    Ok(Some(session.access.clone()))
}

pub(crate) struct Authorization {
    pub url: Url,
    listener: TcpListener,
    provider: Provider,
    client_id: String,
    verifier: String,
    state: String,
    remember: bool,
}

fn random_secret() -> Result<String> {
    let mut bytes = [0; 32];
    SystemRandom::new()
        .fill(&mut bytes)
        .map_err(|_| anyhow!("无法生成授权随机值"))?;
    Ok(URL_SAFE_NO_PAD.encode(bytes))
}

impl Authorization {
    pub fn begin(provider: Provider, remember: bool) -> Result<Self> {
        let client_id = provider.client_id()?;
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 53682))?;
        listener.set_nonblocking(true)?;
        let verifier = random_secret()?;
        let state = random_secret()?;
        let url = Self::login_url(provider, remember, &client_id, &verifier, &state)?;
        Ok(Self {
            remember,
            url,
            listener,
            provider,
            client_id,
            verifier,
            state,
        })
    }

    fn login_url(
        provider: Provider,
        remember: bool,
        client_id: &str,
        verifier: &str,
        state: &str,
    ) -> Result<Url> {
        let (_, authorize, _, scope) = provider.configuration();
        let mut url = Url::parse(authorize)?;
        let scope = if remember && provider == Provider::OneDrive {
            format!("{scope} offline_access")
        } else {
            scope.to_owned()
        };
        let challenge =
            URL_SAFE_NO_PAD.encode(digest::digest(&digest::SHA256, verifier.as_bytes()));
        url.query_pairs_mut().extend_pairs([
            ("client_id", client_id),
            ("redirect_uri", CALLBACK),
            ("response_type", "code"),
            ("scope", scope.as_str()),
            ("state", state),
            ("code_challenge_method", "S256"),
            ("code_challenge", challenge.as_str()),
        ]);
        if remember && provider == Provider::Dropbox {
            url.query_pairs_mut()
                .append_pair("token_access_type", "offline");
        }
        Ok(url)
    }

    pub fn finish(self, cancelled: &AtomicBool) -> Result<()> {
        let wait_until = Instant::now() + Duration::from_secs(180);
        while !cancelled.load(Ordering::Relaxed) && Instant::now() < wait_until {
            let mut stream = match self.listener.accept() {
                Ok((stream, _)) => stream,
                Err(error) if error.kind() == std::io::ErrorKind::WouldBlock => {
                    std::thread::sleep(Duration::from_millis(100));
                    continue;
                }
                Err(error) => return Err(error.into()),
            };
            if let Some(query) = callback_query(&mut stream, &self.state) {
                if let Some(code) = query.get("code").filter(|code| !code.is_empty()) {
                    let result = self.exchange(code);
                    send_response(
                        &mut stream,
                        if result.is_ok() {
                            "Authorization complete."
                        } else {
                            "Authorization failed."
                        },
                    );
                    return result;
                }
                send_response(&mut stream, "Authorization declined.");
                return Err(anyhow!("云盘授权未完成"));
            }
            send_response(&mut stream, "Invalid authorization callback.");
        }
        Err(anyhow!("云盘授权已取消或超时"))
    }

    fn exchange(&self, code: &str) -> Result<()> {
        let reply = self.provider.request(&[
            ("grant_type", "authorization_code"),
            ("client_id", self.client_id.as_str()),
            ("code", code),
            ("redirect_uri", CALLBACK),
            ("code_verifier", self.verifier.as_str()),
        ])?;
        let mut sessions = SESSIONS.lock().map_err(|_| anyhow!("云盘授权状态不可用"))?;
        if self.remember {
            let secret = reply
                .refresh_token
                .as_deref()
                .filter(|s| !s.is_empty())
                .ok_or_else(|| anyhow!("未获得离线授权，请重新登录"))?;
            self.provider.entry(&self.client_id)?.set_password(secret)?;
        }
        sessions.insert(self.provider, Session::new(reply, self.remember)?);
        Ok(())
    }
}

fn callback_query(stream: &mut TcpStream, state: &str) -> Option<BTreeMap<String, String>> {
    stream.set_read_timeout(Some(Duration::from_secs(2))).ok()?;
    let mut reader = BufReader::new(stream.take(8 * 1024));
    let mut line = String::new();
    reader.read_line(&mut line).ok()?;
    let query = parse_callback(&line, state)?;
    loop {
        line.clear();
        if reader.read_line(&mut line).ok()? == 0 {
            return None;
        }
        if line == "\r\n" {
            return Some(query);
        }
    }
}

fn parse_callback(request_line: &str, state: &str) -> Option<BTreeMap<String, String>> {
    let mut parts = request_line.split_ascii_whitespace();
    if parts.next()? != "GET" {
        return None;
    }
    let target = parts.next()?;
    if !target.starts_with("/bcr-oauth?") || !request_line.ends_with('\n') {
        return None;
    }
    let url = Url::parse(&format!("http://127.0.0.1{target}")).ok()?;
    let mut query = BTreeMap::new();
    for (key, value) in url.query_pairs() {
        if query.insert(key.into_owned(), value.into_owned()).is_some() {
            return None;
        }
    }
    (query.get("state")?.as_str() == state).then_some(query)
}

fn send_response(stream: &mut TcpStream, message: &str) {
    let _ = stream.set_write_timeout(Some(Duration::from_secs(2)));
    let _ = write!(stream, "HTTP/1.1 200 OK\r\nContent-Type: text/plain\r\nCache-Control: no-store\r\nReferrer-Policy: no-referrer\r\nConnection: close\r\nContent-Length: {}\r\n\r\n{message}", message.len());
}

#[cfg(test)]
mod tests {
    use super::{parse_callback, Authorization, Provider};

    #[test]
    fn offline_access_is_opt_in_and_provider_specific() {
        for provider in [Provider::Dropbox, Provider::OneDrive] {
            for remember in [true, false] {
                let url = Authorization::login_url(
                    provider,
                    remember,
                    "client",
                    "private verifier",
                    "state",
                )
                .unwrap();
                let query = url
                    .query_pairs()
                    .collect::<std::collections::BTreeMap<_, _>>();
                assert_eq!(
                    query["scope"].contains("offline_access"),
                    remember && provider == Provider::OneDrive
                );
                assert_eq!(
                    query.get("token_access_type").map(|v| v.as_ref()),
                    (remember && provider == Provider::Dropbox).then_some("offline")
                );
                assert_eq!(query["code_challenge_method"], "S256");
                assert!(!query.values().any(|v| v.contains("private verifier")));
            }
        }
    }

    #[test]
    fn local_callback_checks_state_path_and_duplicate_values() {
        let valid = "GET /bcr-oauth?state=correct&code=one%2Btwo HTTP/1.1\r\n";
        assert_eq!(parse_callback(valid, "correct").unwrap()["code"], "one+two");
        assert!(parse_callback(valid, "wrong").is_none());
        assert!(parse_callback(
            "GET /bcr-oauth?state=correct&code=a&code=b HTTP/1.1\r\n",
            "correct"
        )
        .is_none());
        assert!(
            parse_callback("GET /other?state=correct&code=a HTTP/1.1\r\n", "correct").is_none()
        );
    }
}
