use serenity::all::{ChannelId, Context, Message, MessageId};
use serenity::builder::{CreateAllowedMentions, CreateMessage};
use sha2::{Sha256, Digest};
use reqwest::Client;
use serde::Deserialize;
use tempfile::NamedTempFile;
use std::io::Write;
use tracing::{info, warn, error};

const MAX_FILE_SIZE_BYTES: u64 = 50 * 1024 * 1024;
const VT_API_URL: &str = "https://www.virustotal.com/api/v3";

#[derive(Deserialize, Debug)]
struct VTResponse {
    data: Option<VTData>,
}

#[derive(Deserialize, Debug)]
struct VTData {
    attributes: VTAttributes,
}

#[derive(Deserialize, Debug)]
struct VTAttributes {
    last_analysis_stats: VTStats,
}

#[derive(Deserialize, Debug)]
struct VTStats {
    malicious: u32,
    suspicious: u32,
    harmless: u32,
    undetected: u32,
}

enum GuardAction {
    Allow,
    Warn(String),
    DeleteAndNotify(String),
}

pub async fn handle_message_attachments(ctx: &Context, msg: &Message) -> Result<(), String> {
    if msg.attachments.is_empty() {
        return Ok(());
    }

    let api_key = match std::env::var("VIRUSTOTAL_API_KEY") {
        Ok(key) => key,
        Err(_) => {
            warn!("VIRUSTOTAL_API_KEY не найден. Пропуск проверки.");
            return Ok(());
        }
    };

    let client = Client::new();

    for attachment in &msg.attachments {
        let bytes = match attachment.download().await {
            Ok(b) => b,
            Err(e) => {
                error!("Не удалось скачать вложение {}: {}", attachment.filename, e);
                continue;
            }
        };

        if bytes.len() as u64 > MAX_FILE_SIZE_BYTES {
            msg.channel_id.say(&ctx.http, format!(
                "⛔ Файл `{}` слишком большой (лимит 50МБ).", 
                attachment.filename
            )).await.ok();
            continue;
        }

        let mut temp_file = match NamedTempFile::new() {
            Ok(f) => f,
            Err(e) => {
                error!("Ошибка создания временного файла: {}", e);
                continue;
            }
        };

        if let Err(e) = temp_file.write_all(&bytes) {
            error!("Ошибка записи во временный файл: {}", e);
            continue;
        }
        
        let mut hasher = Sha256::new();
        hasher.update(&bytes);
        let hash = format!("{:x}", hasher.finalize());

        info!("Проверка файла: {} | Hash: {}", attachment.filename, hash);

        let url = format!("{}/files/{}", VT_API_URL, hash);
        let response = client
            .get(&url)
            .header("x-apikey", &api_key)
            .send()
            .await;

        let action = match response {
            Ok(resp) => {
                if resp.status() == 200 {
                    match resp.json::<VTResponse>().await {
                        Ok(vt_data) => {
                            if let Some(data) = vt_data.data {
                                determine_action(data.attributes.last_analysis_stats)
                            } else {
                                GuardAction::Warn("Странный ответ от VirusTotal".to_string())
                            }
                        },
                        Err(e) => {
                            error!("Ошибка парсинга JSON от VT: {}", e);
                            GuardAction::Allow
                        }
                    }
                } else if resp.status() == 404 {
                    GuardAction::Warn(format!(
                        "Файл `{}` новый и ранее не анализировался.", 
                        attachment.filename
                    ))
                } else {
                    warn!("Ошибка запроса к VT (код {})", resp.status());
                    GuardAction::Allow
                }
            },
            Err(e) => {
                error!("Ошибка сети при запросе к VT: {}", e);
                GuardAction::Allow
            }
        };

        if let Err(e) = execute_action(ctx, msg.channel_id, msg.id, action, &attachment.filename).await {
            error!("Ошибка выполнения действия FileGuard: {}", e);
        }
    }

    Ok(())
}

fn determine_action(stats: VTStats) -> GuardAction {
    let total = stats.malicious + stats.suspicious + stats.harmless + stats.undetected;
    if total == 0 {
        return GuardAction::Allow;
    }

    let ratio = stats.malicious as f64 / total as f64;

    if stats.malicious >= 5 || ratio >= 0.2 {
        GuardAction::DeleteAndNotify(format!(
            "🦠 Обнаружено вредоносное ПО! Движков: {}/{} (Malicious: {})", 
            stats.malicious, total, stats.malicious
        ))
    } else if stats.malicious > 0 || stats.suspicious > 2 {
        GuardAction::Warn(format!(
            "⚠️ Подозрительный файл. Malicious: {}, Suspicious: {}", 
            stats.malicious, stats.suspicious
        ))
    } else {
        GuardAction::Allow
    }
}

async fn execute_action(
    ctx: &Context,
    channel_id: ChannelId,
    message_id: MessageId,
    action: GuardAction,
    filename: &str,
) -> Result<(), String> {
    match action {
        GuardAction::Allow => Ok(()),
        GuardAction::Warn(reason) => {
            channel_id.send_message(
                &ctx.http,
                CreateMessage::new()
                    .content(format!(
                        "🛡️ **Vivian FileGuard**\nФайл: `{}`\nСтатус: Подозрительный\n\n{}",
                        filename, reason
                    ))
                    .reference_message((channel_id, message_id))
                    .allowed_mentions(CreateAllowedMentions::new().replied_user(true)),
            ).await.map_err(|e| e.to_string())?;
            Ok(())
        }
        GuardAction::DeleteAndNotify(reason) => {
            if let Err(e) = channel_id.delete_message(&ctx.http, message_id).await {
                return Err(format!("Не удалось удалить сообщение: {}", e));
            }

            channel_id.send_message(
                &ctx.http,
                CreateMessage::new().content(format!(
                    "🚫 **Vivian FileGuard**\nФайл `{}` был удален.\nПричина: Подтвержденная угроза\n\n{}", 
                    filename, reason
                )),
            ).await.map_err(|e| e.to_string())?;
            
            Ok(())
        }
    }
}
