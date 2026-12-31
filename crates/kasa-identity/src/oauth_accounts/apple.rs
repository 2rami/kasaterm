use super::*;
use ring::signature::{self, EcdsaKeyPair};
use std::path::Path;

const ISSUER: &str = "https://appleid.apple.com";
const TOKEN: &str = "https://appleid.apple.com/auth/token";
const REVOKE: &str = "https://appleid.apple.com/auth/revoke";
const KEYS: &str = "https://appleid.apple.com/auth/keys";

pub(super) struct Client {
    pub client_id: String,
    app_id: String,
    team_id: String,
    key_id: String,
    key: EcdsaKeyPair,
    http: reqwest::Client,
}

impl Client {
    pub(super) fn load(get: &impl Fn(&str) -> Option<String>) -> Option<Self> {
        let client_id = get("KASA_OAUTH_APPLE_CLIENT_ID").filter(|s| valid_identifier(s))?;
        let app_id = get("KASA_OAUTH_APPLE_APP_ID").filter(|s| valid_identifier(s))?;
        let team_id = get("KASA_OAUTH_APPLE_TEAM_ID").filter(|s| valid_apple_id(s))?;
        let key_id = get("KASA_OAUTH_APPLE_KEY_ID").filter(|s| valid_apple_id(s))?;
        let path = get("KASA_OAUTH_APPLE_KEY_PATH")?;
        let key = match read_key(Path::new(&path)) {
            Ok(key) => key,
            Err(_) => {
                eprintln!("[gateway] Apple sign-in disabled: signing key unavailable");
                return None;
            }
        };
        let http = reqwest::Client::builder()
            .timeout(Duration::from_secs(15))
            .redirect(reqwest::redirect::Policy::none())
            .user_agent("KASA-OAuth/1")
            .build().ok()?;
        Some(Self { client_id, app_id, team_id, key_id, key, http })
    }

    fn secret(&self) -> Result<String, &'static str> {
        let now = crate::relay_auth::now_secs();
        let head = json!({"alg":"ES256","kid":self.key_id});
        let claims = json!({"iss":self.team_id,"iat":now,"exp":now + 3600,"aud":ISSUER,"sub":self.client_id});
        let encode = |value: &Value| base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(value.to_string());
        let body = format!("{}.{}", encode(&head), encode(&claims));
        let signature = self.key.sign(&ring::rand::SystemRandom::new(), body.as_bytes())
            .map_err(|_| "provider_unavailable")?;
        Ok(format!("{body}.{}", base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(signature.as_ref())))
    }

    async fn claims(&self, jwt: &str) -> Result<Value, &'static str> {
        let keys = super::bounded_json(self.http.get(KEYS).send().await.map_err(|_| "provider_unavailable")?).await?;
        super::rsa_claims(jwt, &keys)
    }

    pub(super) async fn exchange(&self, exchange: &Exchange, code: &str) -> Result<(Identity, Option<Grant>), &'static str> {
        let secret = self.secret()?;
        let callback = exchange.callback_url();
        let result = self.http.post(TOKEN).form(&[
            ("client_id", self.client_id.as_str()), ("client_secret", secret.as_str()),
            ("grant_type", "authorization_code"), ("code", code), ("redirect_uri", callback.as_str()),
        ]).send().await.map_err(|_| "provider_unavailable")?;
        let tokens = super::bounded_json(result).await?;
        let jwt = tokens["id_token"].as_str().filter(|token| token.len() <= 32 * 1024).ok_or("invalid_token")?;
        let claims = self.claims(jwt).await?;
        let now = crate::relay_auth::now_secs();
        let identity = identity(&claims, &self.client_id, &exchange.nonce, now)?;
        let refresh = tokens["refresh_token"].as_str().filter(|token| !token.is_empty() && token.len() <= 4096)
            .ok_or("invalid_token")?;
        let grant = Grant {
            provider: Provider::Apple,
            subject: identity.subject.clone(),
            display: identity.display.clone(),
            access_token: String::new(),
            access_expires: 0,
            refresh_token: Some(refresh.into()),
            refresh_expires: 0,
        };
        Ok((identity, Some(grant)))
    }

    pub(super) async fn revoke(&self, refresh: &str) -> Result<(), &'static str> {
        let secret = self.secret()?;
        self.http.post(REVOKE).form(&[
            ("client_id", self.client_id.as_str()), ("client_secret", secret.as_str()),
            ("token", refresh), ("token_type_hint", "refresh_token"),
        ]).send().await.map_err(|_| "provider_unavailable")?
            .error_for_status().map_err(|_| "provider_unavailable")?;
        Ok(())
    }

    pub(super) async fn notification(&self, jwt: &str) -> Result<Event, &'static str> {
        if jwt.len() > 32 * 1024 {
            return Err("invalid_token");
        }
        let claims = self.claims(jwt).await?;
        notification(&claims, &self.client_id, &self.app_id, crate::relay_auth::now_secs())
    }
}

pub struct Event {
    pub subject: String,
    pub revoke: bool,
    pub delete: bool,
    pub at: u64,
}

fn identity(claims: &Value, audience: &str, nonce: &str, now: u64) -> Result<Identity, &'static str> {
    if claims["iss"] != ISSUER || claims["aud"] != audience || claims["nonce"] != nonce
        || !claims["exp"].as_u64().is_some_and(|expiry| expiry > now) || !valid_issued(claims, now)
    {
        return Err("invalid_token");
    }
    let subject = subject(&claims["sub"])?;
    let verified = claims["email_verified"] == true || claims["email_verified"] == "true";
    Ok(Identity {
        provider: Provider::Apple,
        subject: subject.into(),
        display: if verified { super::display_label(claims["email"].as_str()) } else { String::new() },
        picture: None,
    })
}

fn notification(claims: &Value, audience: &str, app_id: &str, now: u64) -> Result<Event, &'static str> {
    if claims["iss"] != ISSUER || (claims["aud"] != audience && claims["aud"] != app_id)
        || !valid_issued(claims, now)
        || claims.get("exp").is_some_and(|exp| !exp.as_u64().is_some_and(|end| end > now))
    {
        return Err("invalid_token");
    }
    let events = if let Some(raw) = claims["events"].as_str() {
        serde_json::from_str(raw).map_err(|_| "invalid_token")?
    } else {
        claims["events"].clone()
    };
    let revoke = match events["type"].as_str() {
        Some("consent-revoked" | "account-deleted") => true,
        Some("email-disabled" | "email-enabled") => false,
        _ => return Err("invalid_token"),
    };
    Ok(Event {
        subject: subject(&events["sub"])?.into(), revoke, delete: events["type"] == "account-deleted",
        at: claims["iat"].as_u64().ok_or("invalid_token")?,
    })
}

fn subject(value: &Value) -> Result<&str, &'static str> {
    value.as_str().filter(|sub| !sub.is_empty() && sub.len() <= 255 && sub.bytes().all(|byte| byte.is_ascii_graphic()))
        .ok_or("invalid_identity")
}

fn valid_issued(claims: &Value, now: u64) -> bool {
    claims["iat"].as_u64().is_some_and(|at| at <= now.saturating_add(60) && now.saturating_sub(at) <= 604_800)
}

fn valid_identifier(value: &str) -> bool {
    !value.is_empty() && value.len() <= 255 && value.bytes().all(|byte| byte.is_ascii_alphanumeric() || b".-_".contains(&byte))
}

fn valid_apple_id(value: &str) -> bool {
    value.len() == 10 && value.bytes().all(|byte| byte.is_ascii_uppercase() || byte.is_ascii_digit())
}

/// 그룹 읽기는 root 가 놓은 파일만 — 관문이 제 열쇠를 고치지 못하게 root 소유로 두고 전용 그룹에만 읽힌 자리다(docs/home-gateway.md).
#[cfg(unix)]
fn private(mode: u32, owner: u32) -> bool {
    mode & if owner == 0 { 0o037 } else { 0o077 } == 0
}

fn read_key(path: &Path) -> Result<EcdsaKeyPair, ()> {
    let metadata = std::fs::symlink_metadata(path).map_err(|_| ())?;
    if !metadata.is_file() || metadata.len() > 4096 { return Err(()); }
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt as _;
        if !private(metadata.mode(), metadata.uid()) { return Err(()); }
    }
    let text = std::fs::read_to_string(path).map_err(|_| ())?;
    let encoded = text.lines().filter(|line| !line.starts_with("-----")).collect::<String>();
    let bytes = base64::engine::general_purpose::STANDARD.decode(encoded).map_err(|_| ())?;
    EcdsaKeyPair::from_pkcs8(&signature::ECDSA_P256_SHA256_FIXED_SIGNING, &bytes, &ring::rand::SystemRandom::new())
        .map_err(|_| ())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(unix)]
    #[test]
    fn a_signing_key_is_readable_by_its_group_only_when_root_owns_it() {
        assert!(private(0o100600, 501) && private(0o100600, 0) && private(0o100640, 0));
        assert!(!private(0o100640, 501) && !private(0o100660, 0) && !private(0o100644, 0));
    }

    #[test]
    fn apple_sign_in_and_notifications_bind_claims_to_the_app() {
        let claims = json!({
            "iss":ISSUER,"aud":"page.kasa.auth","sub":"fixture-subject",
            "nonce":"browser-nonce","email_verified":"true","email":"person@privaterelay.appleid.com",
            "iat":1000,"exp":1300
        });
        let id = identity(&claims, "page.kasa.auth", "browser-nonce", 1100).unwrap();
        assert_eq!(id.provider, Provider::Apple);
        assert_eq!(id.subject, "fixture-subject");
        assert!(identity(&claims, "wrong", "browser-nonce", 1100).is_err());
        assert!(identity(&claims, "page.kasa.auth", "wrong", 1100).is_err());
        assert!(identity(&claims, "page.kasa.auth", "browser-nonce", 1300).is_err());
        let message = json!({"iss":ISSUER,"aud":"app.kasa.ios","iat":1000,
            "events":"{\"type\":\"consent-revoked\",\"sub\":\"fixture-subject\"}"});
        assert!(notification(&message, "page.kasa.auth", "app.kasa.ios", 1100).unwrap().revoke);
        assert!(notification(&message, "page.kasa.auth", "other", 1100).is_err());
    }
}

#[cfg(test)]
mod flow_tests {
    use super::*;

    #[test]
    fn apple_callback_requires_the_browser_cookie_and_app_pkce_before_sealing_the_grant() {
        let directory = std::env::temp_dir().join(format!("kasa-apple-flow-{}", uuid::Uuid::new_v4()));
        let key = EcdsaKeyPair::generate_pkcs8(
            &signature::ECDSA_P256_SHA256_FIXED_SIGNING, &ring::rand::SystemRandom::new(),
        ).unwrap();
        let encoded = base64::engine::general_purpose::STANDARD.encode(key.as_ref());
        let key_path = directory.join("fixture.p8");
        crate::relay_auth::write_private(
            &key_path,
            &format!("-----BEGIN PRIVATE KEY-----\n{encoded}\n-----END PRIVATE KEY-----\n"),
        ).unwrap();
        let origin = "https://relay.example";
        let config = Config::from_values(|key| match key {
            "KASA_OAUTH_PUBLIC_ORIGIN" => Some(origin.into()),
            "KASA_OAUTH_ALLOW_SIGNUP" => Some("1".into()),
            "KASA_OAUTH_APPLE_CLIENT_ID" => Some("page.kasa.kasaterm.signin".into()),
            "KASA_OAUTH_APPLE_APP_ID" => Some("com.example.app".into()),
            "KASA_OAUTH_APPLE_TEAM_ID" => Some("ABCDE12345".into()),
            "KASA_OAUTH_APPLE_KEY_ID" => Some("12345ABCDE".into()),
            "KASA_OAUTH_APPLE_KEY_PATH" => Some(key_path.to_string_lossy().into_owned()),
            _ => None,
        });
        let state_path = directory.join("relay-state.json");
        let mut oauth = OAuth::new(Some(directory.join("oauth.json")), config);
        oauth.open_apple_tokens(Some(&state_path), true);
        let verifier = secret();
        let redirect_uri = "http://127.0.0.1:52531/oauth/callback";
        let pending = oauth.start(
            Device { provider: Provider::Apple, kind: "desktop".into(), machine_id: "fixture-machine".into() },
            "Fixture".into(), None,
            Some(Native { challenge: pkce_challenge(&verifier), redirect_uri: redirect_uri.into(), state: None }),
            false, None, origin,
        ).unwrap();
        let (cookie, provider_url) = oauth.redirect(pending["request_id"].as_str().unwrap(), origin).unwrap().unwrap();
        assert!(cookie.contains("SameSite=None"));
        let params: HashMap<_, _> = reqwest::Url::parse(&provider_url).unwrap().query_pairs().into_owned().collect();
        assert_eq!(params.get("response_mode").map(String::as_str), Some("form_post"));
        assert!(params.contains_key("nonce") && !params.contains_key("code_challenge"));
        assert!(oauth.callback(Provider::Apple, origin, &params["state"], "").is_err());
        let (id, _) = oauth.callback(Provider::Apple, origin, &params["state"], &cookie).unwrap();
        let identity = Identity { provider: Provider::Apple, subject: "fixture-subject".into(), display: String::new(), picture: None };
        let grant = Grant {
            provider: Provider::Apple, subject: identity.subject.clone(), display: String::new(), access_token: String::new(),
            access_expires: 0, refresh_token: Some("synthetic-refresh-token".into()), refresh_expires: 0,
        };
        let app_redirect = oauth.finish(&id, Ok((identity, Some(grant)))).unwrap();
        let code = reqwest::Url::parse(&app_redirect).unwrap().query_pairs()
            .find(|(key, _)| key == "code").unwrap().1.into_owned();
        let exchange = Token { code, code_verifier: verifier, redirect_uri: redirect_uri.into() };
        let ready = oauth.token(&exchange).unwrap();
        assert!(oauth.token(&exchange).is_err());
        let account = oauth.resolve(&ready.identity, None, |_| false).unwrap();
        oauth.remember_apple(&account, &ready).unwrap();
        let sealed = directory.join("apple-signin").join(format!("{account}.sealed"));
        assert!(sealed.exists());
        assert!(!std::fs::read_to_string(&sealed).unwrap().contains("synthetic-refresh-token"));
        assert!(oauth.apple_event_obsolete(&account, &ready.identity.subject, 0).unwrap());
        oauth.apple_end_session(&account, &ready.identity.subject, 0, false).unwrap();
        assert!(sealed.exists());
        oauth.apple_end_session(&account, &ready.identity.subject, crate::relay_auth::now_secs(), false).unwrap();
        assert!(!sealed.exists());
        assert_eq!(oauth.apple_owner(&ready.identity.subject).as_deref(), Some(account.as_str()));
    }
}
