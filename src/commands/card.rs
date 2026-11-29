use super::Context;
use anyhow::Result;
use poise::serenity_prelude as serenity;
use std::time::Duration;

#[poise::command(slash_command, prefix_command, guild_only)]
pub async fn card(
    ctx: Context<'_>,
    #[description = "Цвет фона: #58a832, green, rgb(88, 168, 50) или пусто для авто"] color: Option<
        String,
    >,
    #[description = "Участник (по умолчанию ты)"] user: Option<serenity::User>,
) -> Result<()> {
    let user = user.unwrap_or_else(|| ctx.author().clone());
    let background = crate::card::CardBackground::parse(color.as_deref(), user.id.get())?;
    let guild_id = super::guild_key(ctx);
    let (xp, voice_seconds, messages, coins) = ctx
        .data()
        .store
        .card_progress(guild_id, user.id.get())
        .await?;
    let (status, _) = ctx
        .data()
        .store
        .profile_status(guild_id, user.id.get())
        .await?;
    let display_name = user
        .global_name
        .clone()
        .unwrap_or_else(|| user.name.clone());
    let status = if status.trim().is_empty() {
        "Участник сервера".to_owned()
    } else {
        status
    };

    // Acknowledge slash commands before fetching the avatar or drawing the image.
    ctx.defer().await?;
    let avatar = fetch_avatar(&ctx.data().http, &user).await;
    let png = crate::card::render(
        &crate::card::CardStats {
            name: &display_name,
            username: &user.name,
            status: &status,
            user_id: user.id.get(),
            xp,
            voice_seconds,
            messages,
            coins,
        },
        avatar.as_deref(),
        background,
    )?;

    ctx.send(
        poise::CreateReply::default()
            .attachment(serenity::CreateAttachment::bytes(png, "card.png")),
    )
    .await?;
    Ok(())
}

async fn fetch_avatar(http: &reqwest::Client, user: &serenity::User) -> Option<Vec<u8>> {
    const MAX_AVATAR_BYTES: u64 = 4 * 1024 * 1024;
    let url = user
        .avatar_url()
        .unwrap_or_else(|| user.default_avatar_url());
    let mut url = reqwest::Url::parse(&url).ok()?;
    url.query_pairs_mut()
        .clear()
        .append_pair("size", "256")
        .append_pair("format", "png");
    let response = http
        .get(url)
        .timeout(Duration::from_secs(8))
        .send()
        .await
        .ok()?;
    if !response.status().is_success()
        || response
            .content_length()
            .is_some_and(|length| length > MAX_AVATAR_BYTES)
    {
        return None;
    }
    let bytes = response.bytes().await.ok()?;
    (bytes.len() as u64 <= MAX_AVATAR_BYTES).then(|| bytes.to_vec())
}
