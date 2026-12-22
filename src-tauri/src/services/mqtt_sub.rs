use crate::database::DbState;
use crate::infrastructure::repository::settings_repo::SettingsRepository;
use crate::{error, info, warn};
use rumqttc::{AsyncClient, Event, Incoming, MqttOptions, QoS, Transport};
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::OnceLock;
use std::time::{Duration, Instant};
use tauri::{AppHandle, Emitter, Manager};
use tauri_plugin_notification::NotificationExt;
use tokio::sync::mpsc;
use tokio::time::sleep;

const MAX_MQTT_PAYLOAD_BYTES: usize = 8 * 1024;
const DUPLICATE_WINDOW: Duration = Duration::from_millis(2000);
const NOTIFICATION_BODY_MAX_CHARS: usize = 180;

#[derive(Clone, Debug)]
struct MqttConfig {
    host: String,
    port: u16,
    username: Option<String>,
    password: Option<String>,
    topic: String,
    client_id: String,
    protocol: String,
    ssl: bool,
    ws_path: String,
    #[allow(dead_code)]
    tls_insecure: bool,
}

// Global MQTT client state
static MQTT_RUNNING: AtomicBool = AtomicBool::new(false);
static MQTT_CONNECTED: AtomicBool = AtomicBool::new(false);
static MQTT_RECONNECT_ATTEMPTS: AtomicU32 = AtomicU32::new(0);
static MQTT_TASK_ACTIVE: AtomicBool = AtomicBool::new(false);
static MQTT_RESTART_NOTIFY: tokio::sync::Notify = tokio::sync::Notify::const_new();

struct MqttTaskGuard;

impl Drop for MqttTaskGuard {
    fn drop(&mut self) {
        MQTT_TASK_ACTIVE.store(false, Ordering::Relaxed);
    }
}

pub fn get_mqtt_status() -> bool {
    MQTT_CONNECTED.load(Ordering::Relaxed)
}

pub fn get_mqtt_running() -> bool {
    MQTT_RUNNING.load(Ordering::Relaxed)
}

// Force restart MQTT client by resetting flags and waking the active task.
pub fn restart_mqtt_client(app: AppHandle) {
    info!(">>> [MQTT] Restart requested.");
    MQTT_RUNNING.store(false, Ordering::Relaxed);
    MQTT_CONNECTED.store(false, Ordering::Relaxed);
    MQTT_RECONNECT_ATTEMPTS.store(0, Ordering::Relaxed);
    MQTT_RESTART_NOTIFY.notify_one();

    // 如果之前任务没在跑（例如达到最大重连次数后退出），重新启动任务
    if !MQTT_TASK_ACTIVE.load(Ordering::Relaxed) {
        start_mqtt_client(app);
    }
}

fn default_port_for_protocol(protocol: &str) -> u16 {
    match protocol {
        p if p.starts_with("mqtts://") => 8883,
        p if p.starts_with("ws://") => 8083,
        p if p.starts_with("wss://") => 8084,
        _ => 1883,
    }
}

fn random_secure_topic() -> String {
    format!("tiez/tiez_{}", uuid::Uuid::new_v4().simple())
}

fn decode_mqtt_payload(payload: &[u8]) -> Option<String> {
    if payload.is_empty() || payload.len() > MAX_MQTT_PAYLOAD_BYTES {
        return None;
    }
    let payload_str = std::str::from_utf8(payload).ok()?;
    let payload_trimmed = payload_str.trim();
    if payload_trimmed.is_empty() {
        return None;
    }

    if let Ok(json_val) = serde_json::from_str::<serde_json::Value>(payload_trimmed) {
        let content_fields = ["msg", "content", "body", "text", "message"];
        for field in content_fields {
            if let Some(val) = json_val.get(field) {
                if let Some(s) = val.as_str() {
                    let trimmed = s.trim();
                    return if trimmed.is_empty() {
                        None
                    } else {
                        Some(trimmed.to_string())
                    };
                } else if val.is_number() || val.is_boolean() {
                    return Some(val.to_string());
                }
            }
        }
    }

    Some(payload_trimmed.to_string())
}

fn extract_verification_code(text: &str) -> Option<String> {
    static FORWARD_RE: OnceLock<regex::Regex> = OnceLock::new();
    static BACKWARD_RE: OnceLock<regex::Regex> = OnceLock::new();

    let forward = FORWARD_RE.get_or_init(|| {
        regex::Regex::new(
            r"(?i)(?:验证码|校验码|动态码|确认码|安全码|verification\s*code|verify\s*code|code)\D{0,12}(\d{4,8})(?:\D|$)",
        )
        .unwrap()
    });
    let backward = BACKWARD_RE.get_or_init(|| {
        regex::Regex::new(
            r"(?i)(?:^|\D)(\d{4,8})[^\d]{0,20}(?:验证码|校验码|动态码|verification\s*code|verify\s*code|code)",
        )
        .unwrap()
    });

    forward
        .captures(text)
        .or_else(|| backward.captures(text))
        .and_then(|caps| caps.get(1).map(|m| m.as_str().to_string()))
}

fn localized_generic_title(language: &str) -> &'static str {
    match language {
        "en" => "New MQTT message",
        "tw" => "收到新的 MQTT 訊息",
        _ => "收到新的 MQTT 消息",
    }
}

fn build_notification_content(message: &str, language: &str) -> (String, String) {
    let normalized = message.split_whitespace().collect::<Vec<_>>().join(" ");
    let title = match extract_verification_code(&normalized) {
        Some(code) => {
            if language == "en" {
                format!("Verification code {}", code)
            } else {
                format!("验证码 {}", code)
            }
        }
        None => localized_generic_title(language).to_string(),
    };
    let body = if normalized.chars().count() > NOTIFICATION_BODY_MAX_CHARS {
        let mut truncated: String = normalized
            .chars()
            .take(NOTIFICATION_BODY_MAX_CHARS - 3)
            .collect();
        truncated.push_str("...");
        truncated
    } else {
        normalized
    };
    (title, body)
}

fn is_duplicate_message(last: &mut Option<(u64, Instant)>, hash: u64, now: Instant) -> bool {
    if let Some((last_hash, last_at)) = *last {
        if last_hash == hash && now.saturating_duration_since(last_at) < DUPLICATE_WINDOW {
            return true;
        }
    }
    *last = Some((hash, now));
    false
}

// Function to read config from DB
fn get_mqtt_config(app: &AppHandle) -> Option<MqttConfig> {
    let db_state = match app.try_state::<DbState>() {
        Some(s) => s,
        None => return None,
    };

    let enabled_str = db_state
        .settings_repo
        .get("mqtt_enabled")
        .ok()
        .flatten()
        .unwrap_or("false".to_string());
    if enabled_str != "true" {
        return None;
    }

    let host = db_state
        .settings_repo
        .get("mqtt_server")
        .ok()
        .flatten()
        .filter(|s| !s.is_empty())
        .or_else(|| {
            std::env::var("DEFAULT_MQTT_SERVER")
                .ok()
                .filter(|s| !s.is_empty())
        });

    if host.is_none() || host.as_ref().unwrap().is_empty() {
        return None;
    }
    let host = host.unwrap();

    let db_port = db_state
        .settings_repo
        .get("mqtt_port")
        .ok()
        .flatten()
        .and_then(|p| p.parse::<u16>().ok());
    let db_protocol = db_state
        .settings_repo
        .get("mqtt_protocol")
        .ok()
        .flatten()
        .filter(|s| !s.is_empty());
    let protocol = db_protocol.unwrap_or_else(|| match db_port {
        Some(8883) | Some(443) => "mqtts://".to_string(),
        _ => "mqtt://".to_string(),
    });
    let port = db_port.unwrap_or_else(|| default_port_for_protocol(&protocol));

    let password = db_state
        .settings_repo
        .get("mqtt_password")
        .ok()
        .flatten()
        .filter(|s| !s.is_empty())
        .or_else(|| {
            std::env::var("DEFAULT_MQTT_PASSWORD")
                .ok()
                .filter(|s| !s.is_empty())
        });

    let anon_id = db_state
        .settings_repo
        .get("app.anon_id")
        .ok()
        .flatten()
        .and_then(|v| crate::app::system::normalize_anon_id(&v))
        .unwrap_or_else(|| {
            let machine_id = crate::app::system::get_machine_id();
            let new_id = crate::app::system::build_anon_id(&machine_id);
            let _ = db_state.settings_repo.set("app.anon_id", &new_id);
            new_id
        });
    let short_id = &anon_id;

    let db_topic = db_state
        .settings_repo
        .get("mqtt_topic")
        .ok()
        .flatten()
        .filter(|s| !s.is_empty());
    let topic = db_topic.unwrap_or_else(|| {
        let generated = random_secure_topic();
        let _ = db_state.settings_repo.set("mqtt_topic", &generated);
        generated
    });

    let custom_client_id = db_state
        .settings_repo
        .get("mqtt_client_id")
        .ok()
        .flatten()
        .filter(|s| !s.is_empty());
    let default_client_id = format!("tiez_pc_{}", short_id);
    let client_id = custom_client_id.unwrap_or(default_client_id);

    let username = db_state
        .settings_repo
        .get("mqtt_username")
        .ok()
        .flatten()
        .filter(|s| !s.is_empty())
        .or_else(|| {
            std::env::var("DEFAULT_MQTT_USERNAME")
                .ok()
                .filter(|s| !s.is_empty())
        });

    // Prefer the explicit protocol selection. `mqtt_ssl` is a legacy flag and
    // should not force TLS when the user selected mqtt:// or ws://.
    let legacy_ssl = db_state
        .settings_repo
        .get("mqtt_ssl")
        .ok()
        .flatten()
        .map(|s| s == "true");
    let ssl = if protocol.starts_with("mqtt://") || protocol.starts_with("ws://") {
        false
    } else if protocol.starts_with("mqtts://") || protocol.starts_with("wss://") {
        true
    } else {
        legacy_ssl.unwrap_or(port == 8883 || port == 443)
    };

    let ws_path = db_state
        .settings_repo
        .get("mqtt_ws_path")
        .ok()
        .flatten()
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| "/mqtt".to_string());

    let tls_insecure = db_state
        .settings_repo
        .get("mqtt_tls_insecure")
        .ok()
        .flatten()
        .map(|s| s == "true")
        .unwrap_or(false);

    Some(MqttConfig {
        host,
        port,
        username,
        password,
        topic,
        client_id,
        protocol,
        ssl,
        ws_path,
        tls_insecure,
    })
}

async fn handle_inbound_message(app: AppHandle, message: String) {
    if let Err(e) = crate::services::clipboard_ops::prepare_clipboard_payload(
        &message,
        "text",
        None,
        false,
    )
    .await
    {
        warn!(">>> [MQTT] Failed to write clipboard: {:?}", e);
    }

    crate::services::clipboard::process_new_entry(
        &app,
        crate::services::clipboard::ClipboardData::Text(message.clone()),
        Some("mqtt".to_string()),
        None,
    );

    let (notify_enabled, language) = match app.try_state::<DbState>() {
        Some(db_state) => {
            let enabled = db_state
                .settings_repo
                .get("mqtt_notification_enabled")
                .ok()
                .flatten()
                .unwrap_or_else(|| "true".to_string())
                != "false";
            let language = db_state
                .settings_repo
                .get("app.language")
                .ok()
                .flatten()
                .unwrap_or_else(|| "zh".to_string());
            (enabled, language)
        }
        None => (true, "zh".to_string()),
    };

    if notify_enabled {
        let (title, body) = build_notification_content(&message, &language);
        if let Err(e) = app.notification().builder().title(title).body(body).show() {
            warn!(">>> [MQTT] Failed to send notification: {:?}", e);
        }
    }
}

pub fn start_mqtt_client(app: AppHandle) {
    if MQTT_TASK_ACTIVE.swap(true, Ordering::Relaxed) {
        return;
    }

    let (tx, mut rx) = mpsc::unbounded_channel::<String>();
    let consumer_app = app.clone();
    tauri::async_runtime::spawn(async move {
        let mut last_message: Option<(u64, Instant)> = None;
        while let Some(message) = rx.recv().await {
            let hash = crate::services::clipboard::clipboard_text_hash(&message);
            if is_duplicate_message(&mut last_message, hash, Instant::now()) {
                info!(">>> [MQTT] Duplicate delivery ignored.");
                continue;
            }
            handle_inbound_message(consumer_app.clone(), message).await;
        }
    });

    tauri::async_runtime::spawn(async move {
        let _guard = MqttTaskGuard;
        // Loop forever if enabled, using exponential backoff inside.

        'outer: loop {
            let config = get_mqtt_config(&app);

            if let Some(cfg) = config {
                if !MQTT_RUNNING.load(Ordering::Relaxed) {
                    info!(">>> [MQTT] Enabling MQTT client");
                    MQTT_RUNNING.store(true, Ordering::Relaxed);
                    let _ = app.emit("mqtt-status", "connecting");
                }

                // Extract host from config (strip scheme, path, and optional port)
                let host_clean = cfg
                    .host
                    .trim_start_matches("wss://")
                    .trim_start_matches("ws://")
                    .trim_start_matches("mqtt://")
                    .trim_start_matches("mqtts://")
                    .split('/')
                    .next()
                    .unwrap_or(&cfg.host)
                    .to_string();
                let host_clean = if host_clean.starts_with('[') {
                    if let Some(idx) = host_clean.rfind("]:") {
                        let (h, p) = host_clean.split_at(idx + 1);
                        if p.trim_start_matches(':')
                            .chars()
                            .all(|c| c.is_ascii_digit())
                        {
                            h.to_string()
                        } else {
                            host_clean
                        }
                    } else {
                        host_clean
                    }
                } else if let Some((h, p)) = host_clean.rsplit_once(':') {
                    if p.chars().all(|c| c.is_ascii_digit()) {
                        h.to_string()
                    } else {
                        host_clean
                    }
                } else {
                    host_clean
                };

                let use_wss = cfg.protocol.starts_with("wss://");
                let use_tls = cfg.protocol.starts_with("mqtts://") || (cfg.ssl && !use_wss);
                let use_ws = cfg.protocol.starts_with("ws://");
                let ws_path = if cfg.ws_path.starts_with('/') {
                    cfg.ws_path.clone()
                } else {
                    format!("/{}", cfg.ws_path)
                };

                info!(
                    ">>> [MQTT] Connecting to '{}:{}' (Protocol: {}, ID: {})",
                    host_clean, cfg.port, cfg.protocol, cfg.client_id
                );

                // Build mqtt options. For websockets we must store a full URL in broker_addr.
                let mut mqttoptions = if use_wss {
                    let url = format!("wss://{}:{}{}", host_clean, cfg.port, ws_path);
                    MqttOptions::new(cfg.client_id.clone(), url, cfg.port)
                } else if use_ws {
                    let url = format!("ws://{}:{}{}", host_clean, cfg.port, ws_path);
                    MqttOptions::new(cfg.client_id.clone(), url, cfg.port)
                } else {
                    MqttOptions::new(cfg.client_id.clone(), host_clean.clone(), cfg.port)
                };

                // Apply transport settings explicitly for security
                if use_wss || use_tls {
                    // Manually build TlsConfiguration to avoid panic on invalid system certs
                    // We only use webpki-roots which are safe and don't contain enterprise/AV certs that cause panic
                    let mut root_store = rustls::RootCertStore::empty();
                    root_store.extend(webpki_roots::TLS_SERVER_ROOTS.iter().cloned());

                    let mut config = rustls::ClientConfig::builder()
                        .with_root_certificates(root_store)
                        .with_no_client_auth();

                    // If insecure flag is set, disable verification (dangerous but requested)
                    if cfg.tls_insecure {
                        #[derive(Debug)]
                        struct NoVerifier;
                        impl rustls::client::danger::ServerCertVerifier for NoVerifier {
                            fn verify_server_cert(
                                &self,
                                _end_entity: &rustls::pki_types::CertificateDer<'_>,
                                _intermediates: &[rustls::pki_types::CertificateDer<'_>],
                                _server_name: &rustls::pki_types::ServerName<'_>,
                                _ocsp_response: &[u8],
                                _now: rustls::pki_types::UnixTime,
                            ) -> Result<rustls::client::danger::ServerCertVerified, rustls::Error>
                            {
                                Ok(rustls::client::danger::ServerCertVerified::assertion())
                            }

                            fn verify_tls12_signature(
                                &self,
                                _message: &[u8],
                                _cert: &rustls::pki_types::CertificateDer<'_>,
                                _dss: &rustls::DigitallySignedStruct,
                            ) -> Result<
                                rustls::client::danger::HandshakeSignatureValid,
                                rustls::Error,
                            > {
                                Ok(rustls::client::danger::HandshakeSignatureValid::assertion())
                            }

                            fn verify_tls13_signature(
                                &self,
                                _message: &[u8],
                                _cert: &rustls::pki_types::CertificateDer<'_>,
                                _dss: &rustls::DigitallySignedStruct,
                            ) -> Result<
                                rustls::client::danger::HandshakeSignatureValid,
                                rustls::Error,
                            > {
                                Ok(rustls::client::danger::HandshakeSignatureValid::assertion())
                            }

                            fn supported_verify_schemes(&self) -> Vec<rustls::SignatureScheme> {
                                vec![
                                    rustls::SignatureScheme::RSA_PKCS1_SHA1,
                                    rustls::SignatureScheme::ECDSA_SHA1_Legacy,
                                    rustls::SignatureScheme::RSA_PKCS1_SHA256,
                                    rustls::SignatureScheme::ECDSA_NISTP256_SHA256,
                                    rustls::SignatureScheme::RSA_PKCS1_SHA384,
                                    rustls::SignatureScheme::ECDSA_NISTP384_SHA384,
                                    rustls::SignatureScheme::RSA_PKCS1_SHA512,
                                    rustls::SignatureScheme::ECDSA_NISTP521_SHA512,
                                    rustls::SignatureScheme::RSA_PSS_SHA256,
                                    rustls::SignatureScheme::RSA_PSS_SHA384,
                                    rustls::SignatureScheme::RSA_PSS_SHA512,
                                    rustls::SignatureScheme::ED25519,
                                    rustls::SignatureScheme::ED448,
                                ]
                            }
                        }
                        config
                            .dangerous()
                            .set_certificate_verifier(std::sync::Arc::new(NoVerifier));
                    }

                    if use_wss {
                        // Use Rustls transport with Arc<ClientConfig>
                        mqttoptions.set_transport(Transport::wss_with_config(config.into()));
                    } else {
                        // Use Rustls transport with Arc<ClientConfig>
                        mqttoptions.set_transport(Transport::tls_with_config(config.into()));
                    }
                } else if use_ws {
                    mqttoptions.set_transport(Transport::ws());
                }

                mqttoptions.set_keep_alive(Duration::from_secs(30));

                if let Some(u) = cfg.username.clone() {
                    let p = cfg.password.clone().unwrap_or_default();
                    mqttoptions.set_credentials(u, p);
                }

                // Initialize client
                let (client, mut eventloop) = AsyncClient::new(mqttoptions, 10);

                let connect_result = tokio::select! {
                    res = tokio::time::timeout(Duration::from_secs(30), async {
                        loop {
                            match eventloop.poll().await {
                                Ok(Event::Incoming(Incoming::ConnAck(_))) => {
                                    return Ok::<(), rumqttc::ConnectionError>(());
                                }
                                Ok(_) => continue,
                                Err(e) => return Err(e),
                            }
                        }
                    }) => res,
                    _ = MQTT_RESTART_NOTIFY.notified() => {
                        info!(">>> [MQTT] Restart requested while connecting.");
                        MQTT_RUNNING.store(false, Ordering::Relaxed);
                        MQTT_CONNECTED.store(false, Ordering::Relaxed);
                        continue 'outer;
                    }
                };

                let connected = match connect_result {
                    Ok(Ok(())) => {
                        info!(">>> [MQTT] Connection Established.");
                        MQTT_CONNECTED.store(true, Ordering::Relaxed);
                        MQTT_RECONNECT_ATTEMPTS.store(0, Ordering::Relaxed);
                        let _ = app.emit("mqtt-status", "connected");
                        true
                    }
                    Ok(Err(e)) => {
                        error!(">>> [MQTT] Connection error: {}", e);
                        false
                    }
                    Err(_) => {
                        error!(">>> [MQTT] Connection timeout.");
                        false
                    }
                };

                if !connected {
                    let current_attempts =
                        MQTT_RECONNECT_ATTEMPTS.fetch_add(1, Ordering::Relaxed) + 1;
                    MQTT_RUNNING.store(false, Ordering::Relaxed);
                    MQTT_CONNECTED.store(false, Ordering::Relaxed);
                    let _ = app.emit("mqtt-status", "disconnected");

                    // Cap backoff at 60 seconds
                    let wait_secs =
                        (5 * u64::pow(2, (current_attempts as u32).saturating_sub(1))).min(60);
                    info!(
                        ">>> [MQTT] Retrying in {}s (Attempt {})...",
                        wait_secs, current_attempts
                    );
                    tokio::select! {
                        _ = sleep(Duration::from_secs(wait_secs)) => {}
                        _ = MQTT_RESTART_NOTIFY.notified() => {}
                    }
                    continue 'outer;
                }

                if let Err(e) = client.subscribe(cfg.topic.clone(), QoS::AtLeastOnce).await {
                    error!(">>> [MQTT] Subscribe failed: {:?}", e);
                    MQTT_RUNNING.store(false, Ordering::Relaxed);
                    MQTT_CONNECTED.store(false, Ordering::Relaxed);
                    let _ = app.emit("mqtt-status", "disconnected");
                    tokio::select! {
                        _ = sleep(Duration::from_secs(2)) => {}
                        _ = MQTT_RESTART_NOTIFY.notified() => {}
                    }
                    continue 'outer;
                }
                info!(">>> [MQTT] Subscribed successfully.");

                loop {
                    tokio::select! {
                        biased;
                        _ = MQTT_RESTART_NOTIFY.notified() => {
                            info!(">>> [MQTT] Restart requested, reconnecting.");
                            let _ = client.disconnect().await;
                            MQTT_RUNNING.store(false, Ordering::Relaxed);
                            MQTT_CONNECTED.store(false, Ordering::Relaxed);
                            let _ = app.emit("mqtt-status", "disconnected");
                            break;
                        }
                        event = eventloop.poll() => match event {
                            Ok(Event::Incoming(Incoming::Publish(publish))) => {
                                if publish.retain {
                                    info!(">>> [MQTT] Ignored retained message.");
                                    continue;
                                }
                                match decode_mqtt_payload(&publish.payload) {
                                    Some(content) => {
                                        let has_code = extract_verification_code(&content).is_some();
                                        info!(
                                            ">>> [MQTT] Received message ({} bytes, code={})",
                                            content.len(),
                                            has_code
                                        );
                                        let _ = tx.send(content);
                                    }
                                    None => info!(
                                        ">>> [MQTT] Ignored invalid or oversized payload ({} bytes).",
                                        publish.payload.len()
                                    ),
                                }
                            }
                            Ok(Event::Incoming(Incoming::ConnAck(_))) => {
                                MQTT_CONNECTED.store(true, Ordering::Relaxed);
                                let _ = app.emit("mqtt-status", "connected");
                            }
                            Ok(_) => {}
                            Err(e) => {
                                error!(">>> [MQTT] Event loop error: {:?}", e);
                                MQTT_RUNNING.store(false, Ordering::Relaxed);
                                MQTT_CONNECTED.store(false, Ordering::Relaxed);
                                let _ = app.emit("mqtt-status", "disconnected");
                                break;
                            }
                        },
                        _ = sleep(Duration::from_secs(5)) => {
                            if get_mqtt_config(&app).is_none() {
                                info!(">>> [MQTT] Disabled. Stopping connection.");
                                let _ = client.disconnect().await;
                                MQTT_RUNNING.store(false, Ordering::Relaxed);
                                MQTT_CONNECTED.store(false, Ordering::Relaxed);
                                let _ = app.emit("mqtt-status", "disconnected");
                                break;
                            }
                        }
                    }
                }
            } else {
                if MQTT_RUNNING.load(Ordering::Relaxed) {
                    info!(">>> [MQTT] Configuration invalid or disabled.");
                    MQTT_RUNNING.store(false, Ordering::Relaxed);
                    MQTT_CONNECTED.store(false, Ordering::Relaxed);
                    let _ = app.emit("mqtt-status", "disconnected");
                }
                tokio::select! {
                    _ = sleep(Duration::from_secs(5)) => {}
                    _ = MQTT_RESTART_NOTIFY.notified() => {}
                }
            }
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{Duration, Instant};

    #[test]
    fn decode_plain_text_payload() {
        assert_eq!(
            decode_mqtt_payload(b"  hello world \r\n").as_deref(),
            Some("hello world")
        );
    }

    #[test]
    fn decode_json_payload_prefers_known_fields() {
        assert_eq!(
            decode_mqtt_payload(br#"{"from":"10086","content":"\u9a8c\u8bc1\u7801 123456"}"#)
                .as_deref(),
            Some("验证码 123456")
        );
        assert_eq!(
            decode_mqtt_payload(br#"{"msg":123456}"#).as_deref(),
            Some("123456")
        );
    }

    #[test]
    fn decode_json_without_known_field_falls_back_to_raw() {
        assert_eq!(
            decode_mqtt_payload(br#"{"foo":"bar"}"#).as_deref(),
            Some(r#"{"foo":"bar"}"#)
        );
    }

    #[test]
    fn decode_rejects_empty_oversized_and_invalid_utf8() {
        assert_eq!(decode_mqtt_payload(b"   \n\t"), None);
        assert_eq!(
            decode_mqtt_payload(&vec![b'a'; MAX_MQTT_PAYLOAD_BYTES + 1]),
            None
        );
        assert_eq!(decode_mqtt_payload(&[0xff, 0xfe]), None);
    }

    #[test]
    fn extracts_chinese_verification_code() {
        assert_eq!(
            extract_verification_code("【淘宝】验证码：482913，请在5分钟内使用").as_deref(),
            Some("482913")
        );
        assert_eq!(
            extract_verification_code("您的校验码为 1234").as_deref(),
            Some("1234")
        );
    }

    #[test]
    fn extracts_code_from_english_and_postfix_template() {
        assert_eq!(
            extract_verification_code("Your verification code is 778899").as_deref(),
            Some("778899")
        );
        assert_eq!(
            extract_verification_code("123456 is your Google verification code.").as_deref(),
            Some("123456")
        );
    }

    #[test]
    fn does_not_extract_long_numbers_or_unrelated_text() {
        assert_eq!(extract_verification_code("订单号 123456789012 已发货"), None);
        assert_eq!(extract_verification_code("验证码 123456789"), None);
        assert_eq!(extract_verification_code("hello world"), None);
    }

    #[test]
    fn notification_title_prefers_extracted_code() {
        let (title, body) =
            build_notification_content("【淘宝】验证码：482913，5分钟内有效", "zh");
        assert_eq!(title, "验证码 482913");
        assert_eq!(body, "【淘宝】验证码：482913，5分钟内有效");

        let (title_en, _) = build_notification_content("Your verification code is 778899", "en");
        assert_eq!(title_en, "Verification code 778899");
    }

    #[test]
    fn notification_falls_back_to_generic_title_by_language() {
        assert_eq!(build_notification_content("hello there", "zh").0, "收到新的 MQTT 消息");
        assert_eq!(build_notification_content("hello there", "en").0, "New MQTT message");
        assert_eq!(build_notification_content("hello there", "tw").0, "收到新的 MQTT 訊息");
    }

    #[test]
    fn notification_body_keeps_full_message_without_cutting_code() {
        let message = format!(
            "{}验证码 123456{}",
            "前缀".repeat(100),
            "后缀".repeat(100)
        );
        let (title, body) = build_notification_content(&message, "zh");
        assert_eq!(title, "验证码 123456");
        assert!(body.chars().count() <= 180);
        assert!(body.ends_with("..."));
    }

    #[test]
    fn notification_body_collapses_whitespace() {
        let (_, body) = build_notification_content(" line1 \r\n line2 ", "zh");
        assert_eq!(body, "line1 line2");
    }

    #[test]
    fn random_secure_topic_has_128_bits_of_hex_suffix() {
        let first = random_secure_topic();
        let second = random_secure_topic();
        assert!(first.starts_with("tiez/tiez_"));
        let suffix = first.strip_prefix("tiez/tiez_").unwrap();
        assert_eq!(suffix.len(), 32);
        assert!(suffix.chars().all(|c| c.is_ascii_hexdigit()));
        assert_ne!(first, second);
    }

    #[test]
    fn default_port_follows_protocol() {
        assert_eq!(default_port_for_protocol("mqtt://"), 1883);
        assert_eq!(default_port_for_protocol("mqtts://"), 8883);
        assert_eq!(default_port_for_protocol("ws://"), 8083);
        assert_eq!(default_port_for_protocol("wss://"), 8084);
    }

    #[test]
    fn duplicate_message_within_window_is_dropped() {
        let mut last = None;
        let t0 = Instant::now();
        assert!(!is_duplicate_message(&mut last, 42, t0));
        assert!(is_duplicate_message(
            &mut last,
            42,
            t0 + Duration::from_millis(500)
        ));
        assert!(is_duplicate_message(
            &mut last,
            42,
            t0 + Duration::from_millis(1500)
        ));
        assert!(!is_duplicate_message(
            &mut last,
            42,
            t0 + Duration::from_millis(2500)
        ));
        assert!(!is_duplicate_message(&mut last, 43, t0));
    }
}
