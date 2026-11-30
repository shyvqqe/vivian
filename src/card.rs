use anyhow::{bail, Context, Result};
use fontdue::{Font, FontSettings};
use image::{imageops, DynamicImage, GenericImageView, ImageFormat, Rgba, RgbaImage};
use std::{io::Cursor, sync::OnceLock};

const WIDTH: u32 = 1000;
const HEIGHT: u32 = 400;
const FONT_BYTES: &[u8] = include_bytes!("../assets/fonts/Inter-Variable.ttf");

static FONT: OnceLock<Font> = OnceLock::new();

#[derive(Clone, Copy, Debug)]
pub struct CardBackground {
    start: [u8; 3],
    end: [u8; 3],
}

#[derive(Debug)]
pub struct CardStats<'a> {
    pub name: &'a str,
    pub username: &'a str,
    pub status: &'a str,
    pub user_id: u64,
    pub xp: i64,
    pub voice_seconds: i64,
    pub messages: i64,
    pub coins: i64,
}

impl CardBackground {
    pub fn parse(value: Option<&str>, user_id: u64) -> Result<Self> {
        let Some(value) = value.map(str::trim).filter(|value| !value.is_empty()) else {
            const PRESETS: [([u8; 3], [u8; 3]); 8] = [
                ([88, 168, 50], [38, 107, 112]),
                ([103, 83, 220], [45, 130, 196]),
                ([221, 75, 129], [241, 144, 78]),
                ([24, 151, 169], [68, 185, 132]),
                ([220, 131, 40], [180, 64, 106]),
                ([54, 116, 210], [108, 79, 190]),
                ([118, 78, 157], [54, 115, 165]),
                ([44, 151, 104], [134, 171, 53]),
            ];
            return Ok(PRESETS[user_id as usize % PRESETS.len()].into());
        };

        let normalized = value.to_lowercase();
        let rgb: Option<[u8; 3]> = match normalized.as_str() {
            "black" | "чёрный" | "черный" => Some([25, 27, 31]),
            "white" | "белый" => Some([245, 245, 245]),
            "red" | "красный" => Some([235, 64, 72]),
            "orange" | "оранжевый" => Some([244, 136, 50]),
            "yellow" | "жёлтый" | "желтый" => Some([244, 202, 68]),
            "green" | "зелёный" | "зеленый" => Some([88, 168, 50]),
            "lime" | "лаймовый" => Some([139, 195, 74]),
            "teal" | "бирюзовый" => Some([35, 170, 157]),
            "cyan" | "голубой" => Some([51, 180, 214]),
            "blue" | "синий" => Some([65, 105, 225]),
            "indigo" | "индиго" => Some([75, 0, 130]),
            "purple" | "фиолетовый" => Some([142, 76, 207]),
            "magenta" | "фуксия" => Some([210, 65, 170]),
            "pink" | "розовый" => Some([235, 105, 160]),
            "rose" | "коралловый" => Some([225, 90, 112]),
            "gray" | "grey" | "серый" => Some([128, 136, 148]),
            "gold" | "золотой" => Some([217, 166, 55]),
            "coral" => Some([245, 117, 90]),
            "skyblue" => Some([91, 181, 235]),
            _ => None,
        };
        if let Some(rgb) = rgb {
            return Ok(rgb.into());
        }

        let hex = normalized
            .strip_prefix('#')
            .or_else(|| normalized.strip_prefix("0x"));
        if let Some(hex) = hex {
            if !hex.bytes().all(|byte| byte.is_ascii_hexdigit()) {
                bail!("HEX-цвет может содержать только цифры и буквы A–F.");
            }
            let expanded = if hex.len() == 3 {
                let mut value = String::with_capacity(6);
                for digit in hex.chars() {
                    value.push(digit);
                    value.push(digit);
                }
                value
            } else {
                hex.to_owned()
            };
            if expanded.len() == 6 {
                let mut channels = [0; 3];
                for (index, channel) in channels.iter_mut().enumerate() {
                    let start = index * 2;
                    if let Ok(parsed) = u8::from_str_radix(&expanded[start..start + 2], 16) {
                        *channel = parsed;
                    } else {
                        bail!("Цвет должен быть корректным HEX, например `#58a832`.");
                    }
                }
                return Ok(channels.into());
            }
            bail!("HEX-цвет должен содержать 3 или 6 символов, например `#58a832`.");
        }

        let rgb_text = normalized
            .strip_prefix("rgb(")
            .and_then(|value| value.strip_suffix(')'))
            .unwrap_or(&normalized);
        if rgb_text.contains(',') {
            let channels = rgb_text
                .split(',')
                .map(str::trim)
                .map(str::parse::<u8>)
                .collect::<std::result::Result<Vec<_>, _>>();
            if let Ok(channels) = channels {
                if let [red, green, blue] = channels.as_slice() {
                    return Ok([*red, *green, *blue].into());
                }
            }
            bail!("RGB задаётся тремя числами от 0 до 255: `rgb(88, 168, 50)`.");
        }

        bail!("Не распознала цвет `{value}`. Используй HEX (`#58a832`), название (`green`) или RGB (`rgb(88, 168, 50)`).")
    }
}

impl From<[u8; 3]> for CardBackground {
    fn from(color: [u8; 3]) -> Self {
        Self {
            start: color,
            end: color,
        }
    }
}

impl From<([u8; 3], [u8; 3])> for CardBackground {
    fn from((start, end): ([u8; 3], [u8; 3])) -> Self {
        Self { start, end }
    }
}

fn font() -> &'static Font {
    FONT.get_or_init(|| {
        Font::from_bytes(FONT_BYTES, FontSettings::default())
            .expect("the bundled Inter font must be valid")
    })
}

pub fn render(
    stats: &CardStats<'_>,
    avatar: Option<&[u8]>,
    background: CardBackground,
) -> Result<Vec<u8>> {
    let mut image = RgbaImage::from_fn(WIDTH, HEIGHT, |x, y| {
        let horizontal = x as f32 / (WIDTH - 1) as f32;
        let vertical = y as f32 / (HEIGHT - 1) as f32;
        let blend = (horizontal * 0.68 + vertical * 0.32).clamp(0.0, 1.0);
        Rgba([
            interpolate(background.start[0], background.end[0], blend),
            interpolate(background.start[1], background.end[1], blend),
            interpolate(background.start[2], background.end[2], blend),
            255,
        ])
    });
    clip_canvas_corners(&mut image, 25, Rgba([19, 21, 25, 255]));

    // The member side stays fully color-backed; the stats panel uses a dark surface for contrast.
    fill_rounded_rect(&mut image, 350, 22, 632, 356, 23, Rgba([26, 28, 33, 255]));
    fill_rounded_rect(&mut image, 366, 38, 600, 117, 17, Rgba([34, 36, 41, 255]));
    fill_rounded_rect(&mut image, 366, 169, 600, 193, 17, Rgba([34, 36, 41, 255]));

    let display_name = single_line(stats.name);
    let username = single_line(stats.username);
    let status = single_line(stats.status);
    let name_color = contrast_color(background);
    let detail_color = Rgba([name_color.0[0], name_color.0[1], name_color.0[2], 218]);
    draw_text(
        &mut image,
        "УЧАСТНИК СЕРВЕРА",
        42,
        224,
        285,
        12.0,
        detail_color,
    );
    draw_text(&mut image, &display_name, 40, 265, 285, 34.0, name_color);
    draw_text(
        &mut image,
        &format!("@{username}"),
        42,
        291,
        285,
        17.0,
        detail_color,
    );
    draw_text(&mut image, &status, 42, 328, 285, 14.0, detail_color);
    draw_text(
        &mut image,
        &format!("ID · {}", stats.user_id),
        42,
        354,
        285,
        12.0,
        detail_color,
    );

    let level = stats.xp.max(0) / 500 + 1;
    let next_level = level * 500;
    let remaining = (next_level - stats.xp.max(0)).max(0);
    let progress = (stats.xp.max(0) as f32 / next_level.max(1) as f32).clamp(0.0, 1.0);
    draw_text(
        &mut image,
        "УРОВЕНЬ",
        391,
        61,
        150,
        12.0,
        Rgba([190, 194, 202, 255]),
    );
    draw_text(
        &mut image,
        &format!("{} / {} XP", grouped(stats.xp.max(0)), grouped(next_level)),
        711,
        61,
        220,
        12.0,
        Rgba([190, 194, 202, 255]),
    );
    draw_text(
        &mut image,
        &level.to_string(),
        390,
        111,
        95,
        38.0,
        Rgba([247, 248, 250, 255]),
    );
    draw_text(
        &mut image,
        &format!("До следующего уровня осталось {} XP", grouped(remaining)),
        459,
        103,
        475,
        14.0,
        Rgba([218, 220, 224, 255]),
    );
    fill_rounded_rect(&mut image, 391, 126, 550, 12, 6, Rgba([59, 62, 69, 255]));
    fill_rounded_rect(
        &mut image,
        391,
        126,
        (550.0 * progress).round() as u32,
        12,
        6,
        Rgba([153, 231, 100, 255]),
    );

    draw_text(
        &mut image,
        "СТАТИСТИКА",
        391,
        195,
        190,
        12.0,
        Rgba([190, 194, 202, 255]),
    );
    let cards = [
        ("Сообщения", grouped(stats.messages.max(0))),
        ("В голосе", voice_label(stats.voice_seconds.max(0))),
        ("Монет", grouped(stats.coins.max(0))),
    ];
    for (index, (label, value)) in cards.iter().enumerate() {
        let x = 390 + index as i32 * 185;
        fill_rounded_rect(&mut image, x, 211, 175, 112, 12, Rgba([44, 46, 52, 255]));
        fill_circle(&mut image, x + 17, 230, 3.0, Rgba([153, 231, 100, 255]));
        draw_text(
            &mut image,
            label,
            x + 27,
            235,
            137,
            13.0,
            Rgba([198, 201, 207, 255]),
        );
        draw_text(
            &mut image,
            value,
            x + 15,
            300,
            151,
            25.0,
            Rgba([244, 245, 247, 255]),
        );
    }

    let avatar = avatar
        .and_then(decode_avatar)
        .unwrap_or_else(|| fallback_avatar(&display_name));
    paste_round_avatar(&mut image, &avatar, 80, 42, 160);

    let mut png = Cursor::new(Vec::new());
    DynamicImage::ImageRgba8(image)
        .write_to(&mut png, ImageFormat::Png)
        .context("Не получилось собрать PNG карточки")?;
    Ok(png.into_inner())
}

fn decode_avatar(bytes: &[u8]) -> Option<DynamicImage> {
    image::load_from_memory(bytes).ok()
}

fn fallback_avatar(name: &str) -> DynamicImage {
    let mut avatar = RgbaImage::from_pixel(160, 160, Rgba([34, 37, 44, 255]));
    fill_circle(&mut avatar, 80, 80, 78.0, Rgba([34, 37, 44, 255]));
    let initials = name
        .split_whitespace()
        .filter_map(|word| word.chars().next())
        .take(2)
        .collect::<String>()
        .to_uppercase();
    draw_text(
        &mut avatar,
        &initials,
        44,
        91,
        74,
        36.0,
        Rgba([226, 232, 240, 255]),
    );
    DynamicImage::ImageRgba8(avatar)
}

fn paste_round_avatar(canvas: &mut RgbaImage, avatar: &DynamicImage, x: i32, y: i32, size: u32) {
    let (source_width, source_height) = avatar.dimensions();
    let side = source_width.min(source_height);
    let crop_x = (source_width - side) / 2;
    let crop_y = (source_height - side) / 2;
    let square = imageops::crop_imm(avatar, crop_x, crop_y, side, side).to_image();
    let mut resized = imageops::resize(&square, size, size, imageops::FilterType::Lanczos3);
    let radius = size as f32 / 2.0 - 1.0;
    let center = (size as f32 - 1.0) / 2.0;
    for py in 0..size {
        for px in 0..size {
            let distance = ((px as f32 - center).powi(2) + (py as f32 - center).powi(2)).sqrt();
            let alpha = ((radius + 0.75 - distance) * 255.0).clamp(0.0, 255.0) as u8;
            let original_alpha = resized.get_pixel(px, py).0[3];
            resized.get_pixel_mut(px, py).0[3] =
                ((original_alpha as u16 * alpha as u16) / 255) as u8;
        }
    }

    let center_x = x + size as i32 / 2;
    let center_y = y + size as i32 / 2;
    fill_circle(
        canvas,
        center_x,
        center_y,
        size as f32 / 2.0 + 5.0,
        Rgba([24, 26, 31, 255]),
    );
    fill_circle(
        canvas,
        center_x,
        center_y,
        size as f32 / 2.0 + 2.0,
        Rgba([244, 246, 248, 255]),
    );
    imageops::overlay(canvas, &resized, i64::from(x), i64::from(y));
}

fn clip_canvas_corners(image: &mut RgbaImage, radius: u32, color: Rgba<u8>) {
    let radius = radius as i32;
    for y in 0..image.height() as i32 {
        for x in 0..image.width() as i32 {
            let dx = if x < radius {
                radius - x
            } else if x >= image.width() as i32 - radius {
                x - (image.width() as i32 - radius - 1)
            } else {
                0
            };
            let dy = if y < radius {
                radius - y
            } else if y >= image.height() as i32 - radius {
                y - (image.height() as i32 - radius - 1)
            } else {
                0
            };
            if dx > 0 && dy > 0 && dx * dx + dy * dy > radius * radius {
                image.put_pixel(x as u32, y as u32, color);
            }
        }
    }
}

fn fill_rounded_rect(
    image: &mut RgbaImage,
    x: i32,
    y: i32,
    width: u32,
    height: u32,
    radius: u32,
    color: Rgba<u8>,
) {
    if width == 0 || height == 0 {
        return;
    }
    let radius = radius.min(width / 2).min(height / 2) as i32;
    for row in 0..height as i32 {
        let inset = if row < radius {
            let dy = radius - row;
            radius - ((radius * radius - dy * dy).max(0) as f32).sqrt().floor() as i32
        } else if row >= height as i32 - radius {
            let dy = row - (height as i32 - radius - 1);
            radius - ((radius * radius - dy * dy).max(0) as f32).sqrt().floor() as i32
        } else {
            0
        };
        let left = (x + inset).max(0) as u32;
        let right = (x + width as i32 - inset).min(image.width() as i32).max(0) as u32;
        let py = y + row;
        if py < 0 || py >= image.height() as i32 {
            continue;
        }
        for px in left..right {
            image.put_pixel(px, py as u32, color);
        }
    }
}

fn fill_circle(image: &mut RgbaImage, center_x: i32, center_y: i32, radius: f32, color: Rgba<u8>) {
    let radius_sq = radius * radius;
    let min_x = (center_x as f32 - radius).floor().max(0.0) as i32;
    let max_x = (center_x as f32 + radius)
        .ceil()
        .min(image.width() as f32 - 1.0) as i32;
    let min_y = (center_y as f32 - radius).floor().max(0.0) as i32;
    let max_y = (center_y as f32 + radius)
        .ceil()
        .min(image.height() as f32 - 1.0) as i32;
    for y in min_y..=max_y {
        for x in min_x..=max_x {
            let dx = x as f32 + 0.5 - center_x as f32;
            let dy = y as f32 + 0.5 - center_y as f32;
            if dx * dx + dy * dy <= radius_sq {
                image.put_pixel(x as u32, y as u32, color);
            }
        }
    }
}

fn draw_text(
    image: &mut RgbaImage,
    text: &str,
    x: i32,
    baseline: i32,
    max_width: u32,
    size: f32,
    color: Rgba<u8>,
) {
    let font = font();
    let mut cursor = x as f32;
    let limit = x + max_width as i32;
    for character in text.chars() {
        let (metrics, bitmap) = font.rasterize(character, size);
        if cursor + metrics.advance_width > limit as f32 {
            break;
        }
        let left = cursor.round() as i32 + metrics.xmin;
        let top = baseline - metrics.height as i32 - metrics.ymin;
        for glyph_y in 0..metrics.height {
            for glyph_x in 0..metrics.width {
                let alpha = bitmap[glyph_y * metrics.width + glyph_x];
                if alpha == 0 {
                    continue;
                }
                let px = left + glyph_x as i32;
                let py = top + glyph_y as i32;
                if px < 0 || py < 0 || px >= image.width() as i32 || py >= image.height() as i32 {
                    continue;
                }
                blend_pixel(image.get_pixel_mut(px as u32, py as u32), color, alpha);
            }
        }
        cursor += metrics.advance_width + size * 0.015;
    }
}

fn blend_pixel(destination: &mut Rgba<u8>, source: Rgba<u8>, coverage: u8) {
    let alpha = u16::from(coverage) * u16::from(source.0[3]) / 255;
    let inverse = 255 - alpha;
    for channel in 0..3 {
        destination.0[channel] = ((u16::from(source.0[channel]) * alpha
            + u16::from(destination.0[channel]) * inverse)
            / 255) as u8;
    }
}

fn interpolate(start: u8, end: u8, amount: f32) -> u8 {
    (f32::from(start) + (f32::from(end) - f32::from(start)) * amount).round() as u8
}

fn contrast_color(background: CardBackground) -> Rgba<u8> {
    let red = (u16::from(background.start[0]) + u16::from(background.end[0])) / 2;
    let green = (u16::from(background.start[1]) + u16::from(background.end[1])) / 2;
    let blue = (u16::from(background.start[2]) + u16::from(background.end[2])) / 2;
    let luminance = (299 * red + 587 * green + 114 * blue) / 1000;
    if luminance > 148 {
        Rgba([24, 27, 32, 255])
    } else {
        Rgba([255, 255, 255, 255])
    }
}

fn single_line(value: &str) -> String {
    value.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn grouped(value: i64) -> String {
    let digits = value.to_string();
    let mut output = String::with_capacity(digits.len() + digits.len() / 3);
    for (index, character) in digits.chars().enumerate() {
        if index > 0 && (digits.len() - index) % 3 == 0 {
            output.push(' ');
        }
        output.push(character);
    }
    output
}

fn voice_label(seconds: i64) -> String {
    let hours = seconds / 3600;
    let minutes = (seconds % 3600) / 60;
    if hours > 0 {
        format!("{hours} ч {minutes} мин")
    } else {
        format!("{minutes} мин")
    }
}
