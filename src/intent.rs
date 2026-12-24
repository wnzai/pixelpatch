use std::time::Duration;

use serde::{Deserialize, Serialize};

use crate::error::{PixelPatchError, Result};
use crate::recipe::{Operation, Recipe, ResizeFit};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SuggestionSource {
    OfflineRules,
    OpenAiCompatible,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RecipeSuggestion {
    pub prompt: String,
    pub source: SuggestionSource,
    /// Explicitly distinguishes an AI/rule suggestion from edits actually applied to pixels.
    pub status: String,
    pub confidence: f32,
    pub matched_intents: Vec<String>,
    pub rationale: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub unsupported_hints: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub suggested_target_kb: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub suggested_format: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub fallback_reason: Option<String>,
    pub recipe: Recipe,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AiEndpointConfig {
    pub base_url: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub api_key: Option<String>,
    pub model: String,
}

impl AiEndpointConfig {
    pub fn from_env() -> Option<Self> {
        let base_url = std::env::var("PIXELPATCH_AI_URL").ok()?;
        let trimmed = base_url.trim().to_string();
        if trimmed.is_empty() {
            return None;
        }
        let api_key = std::env::var("PIXELPATCH_AI_KEY")
            .ok()
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty());
        let model = std::env::var("PIXELPATCH_AI_MODEL")
            .ok()
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| "gpt-4o-mini".to_string());
        Some(Self {
            base_url: trimmed,
            api_key,
            model,
        })
    }
}

/// Suggests a recipe using the optional OpenAI-compatible endpoint if provided,
/// automatically falling back to the deterministic offline parser on error.
/// Image pixels are NEVER uploaded; only the text prompt and optional dimensions are sent.
pub async fn suggest_recipe(
    prompt: &str,
    dimensions: Option<(u32, u32)>,
    ai_config: Option<&AiEndpointConfig>,
) -> RecipeSuggestion {
    if let Some(cfg) = ai_config {
        match request_openai_compatible(prompt, dimensions, cfg).await {
            Ok(suggestion) => return suggestion,
            Err(err) => {
                let mut fallback = suggest_recipe_offline(prompt);
                fallback.fallback_reason = Some(format!(
                    "External endpoint unavailable ({err}); fell back to offline deterministic parser."
                ));
                return fallback;
            }
        }
    }

    suggest_recipe_offline(prompt)
}

/// Deterministic, 100% offline natural-language intent parser.
pub fn suggest_recipe_offline(prompt: &str) -> RecipeSuggestion {
    let raw = prompt.trim();
    let lower = raw.to_ascii_lowercase();
    let is_zh = contains_cjk(raw);

    let mut matched = Vec::<String>::new();
    let mut notes = Vec::<String>::new();
    let mut unsupported_hints = detect_unsupported_capabilities(&lower, is_zh);

    let mut strip_metadata = true;
    let mut center_crop: Option<(u32, u32)> = None;
    let mut pad_square: Option<(u32, f32, [u8; 4])> = None;
    let mut resize: Option<(Option<u32>, Option<u32>, ResizeFit)> = None;
    let mut auto_level: Option<f32> = None;
    let mut exposure: Option<f32> = None;
    let mut brightness: Option<f32> = None;
    let mut contrast: Option<f32> = None;
    let mut saturation: Option<f32> = None;
    let mut temperature: Option<f32> = None;
    let mut grayscale = false;
    let mut sharpen: Option<(f32, f32)> = None;
    let mut suggested_target_kb: Option<u64> = None;
    let mut suggested_format: Option<String> = None;

    let intensity = if contains_any(
        &lower,
        &[
            "slightly", "subtle", "gentle", "light", "a bit", "稍微", "轻微", "略微", "一点",
            "轻度", "微调",
        ],
    ) {
        0.65_f32
    } else if contains_any(
        &lower,
        &[
            "very", "strong", "heavy", "much", "extra", "dramatic", "大幅", "强烈", "重度", "非常",
            "明显",
        ],
    ) {
        1.45_f32
    } else {
        1.0_f32
    };

    // High-level studio/workflow intents.
    let metadata_cleanup_only = contains_any(
        &lower,
        &[
            "清理元数据",
            "清理exif",
            "清理 exif",
            "清除元数据",
            "清除exif",
            "清除 exif",
            "去除元数据",
            "去除exif",
            "去除 exif",
            "去掉元数据",
            "去掉exif",
            "去掉 exif",
            "删除元数据",
            "删除exif",
            "删除 exif",
        ],
    );
    if contains_any(
        &lower,
        &[
            "clean product",
            "product photo",
            "ecommerce",
            "e-commerce",
            "catalog",
            "clean up",
            "cleanup",
            "studio clean",
            "清理产品图",
            "产品图",
            "商品图",
            "电商图",
            "清理图片",
            "清理照片",
        ],
    ) || (lower.contains("清理") && !metadata_cleanup_only)
    {
        matched.push("clean_product_photo".into());
        auto_level = Some(1.0);
        exposure = Some(0.16);
        contrast = Some(0.10);
        saturation = Some(0.05);
        sharpen = Some((0.45, 1.1));
        notes.push("applied balanced product cleanup (auto-level, lift, contrast, sharpen)".into());
    }

    if contains_any(
        &lower,
        &[
            "social avatar",
            "avatar",
            "profile pic",
            "profile photo",
            "pfp",
            "headshot",
            "社交头像",
            "个人头像",
            "头像",
        ],
    ) {
        matched.push("social_avatar".into());
        center_crop = Some((1, 1));
        resize = Some((Some(512), Some(512), ResizeFit::Cover));
        auto_level.get_or_insert(0.8);
        contrast.get_or_insert(0.08);
        sharpen.get_or_insert((0.35, 1.0));
        notes.push("framed 1:1 512px avatar with subtle tonal polish".into());
    }

    let is_marketplace_square = contains_any(
        &lower,
        &[
            "marketplace square",
            "marketplace",
            "catalog square",
            "white square",
            "pad square",
            "电商白底",
            "白底方图",
            "商品方图",
            "电商方图",
        ],
    );
    if is_marketplace_square {
        matched.push("marketplace_square".into());
        auto_level.get_or_insert(1.0);
        exposure.get_or_insert(0.14);
        contrast.get_or_insert(0.10);
        sharpen.get_or_insert((0.45, 1.0));
        pad_square = Some((1080, 8.0, [255, 255, 255, 255]));
        notes
            .push("framed 1080x1080 white padded marketplace square without cropping edges".into());
    }

    if contains_any(
        &lower,
        &[
            "document scan",
            "scan document",
            "receipt scan",
            "whiteboard",
            "扫描件",
            "文档扫描",
            "合同清晰",
            "纸质文档",
            "发票清晰",
        ],
    ) {
        matched.push("document_scan".into());
        auto_level = Some(2.5);
        grayscale = true;
        exposure = Some(0.18);
        contrast = Some(0.36);
        sharpen = Some((0.55, 1.0));
        notes.push("applied high-legibility monochrome document scan cleanup".into());
    }

    // Dehaze / remove gray haze ("去灰", "去雾", "灰蒙蒙", "dehaze").
    if contains_any(
        &lower,
        &[
            "dehaze",
            "de-haze",
            "remove haze",
            "hazy",
            "washed out",
            "milky",
            "去灰",
            "除灰",
            "去雾",
            "灰蒙蒙",
            "发灰",
            "不通透",
        ],
    ) {
        matched.push("dehaze".into());
        auto_level = Some((1.2 * intensity).clamp(0.4, 3.5));
        contrast = Some((0.18 * intensity).clamp(-1.0, 1.0));
        saturation.get_or_insert((0.08 * intensity).clamp(-1.0, 2.0));
        sharpen.get_or_insert(((0.35 * intensity).clamp(0.1, 2.0), 1.0));
        notes.push("removed haziness via auto-level, midtone contrast, and micro-clarity".into());
    }

    // Exposure / brightness (check darken before brighten so "降低亮度" does not match "亮度").
    if contains_any(
        &lower,
        &[
            "darken",
            "darker",
            "overexposed",
            "too bright",
            "dim",
            "降低亮度",
            "调暗",
            "变暗",
            "压暗",
            "暗一点",
            "过曝",
            "太亮",
            "偏亮",
            "降曝光",
            "减曝光",
        ],
    ) {
        matched.push("darken".into());
        exposure = Some((-0.45 * intensity).clamp(-4.0, 4.0));
        notes.push("pulled down exposure to recover highlights".into());
    } else if contains_any(
        &lower,
        &[
            "brighten",
            "brighter",
            "too dark",
            "underexposed",
            "lift",
            "lighter",
            "提亮",
            "变亮",
            "增亮",
            "亮一点",
            "太暗",
            "偏暗",
            "欠曝",
            "拉亮",
            "提高亮度",
            "增加亮度",
            "加曝光",
            "提曝光",
            "亮度",
        ],
    ) {
        matched.push("brighten".into());
        exposure = Some((0.45 * intensity).clamp(-4.0, 4.0));
        brightness = Some((0.03 * intensity).clamp(-1.0, 1.0));
        notes.push("lifted exposure for brighter midtones".into());
    }

    // White balance / color cast correction (check specific yellow/blue casts before generic warm/cool).
    let yellow_cast = contains_any(
        &lower,
        &[
            "yellow cast",
            "too yellow",
            "remove yellow",
            "fix yellow",
            "less yellow",
            "neutralize yellow",
            "白平衡偏黄",
            "偏黄",
            "太黄",
            "发黄",
            "去黄",
            "泛黄",
        ],
    );
    let blue_cast = contains_any(
        &lower,
        &[
            "blue cast",
            "too blue",
            "remove blue",
            "fix blue",
            "less blue",
            "too cool",
            "白平衡偏蓝",
            "偏蓝",
            "太蓝",
            "发蓝",
            "去蓝",
            "泛蓝",
        ],
    );
    if yellow_cast {
        matched.push("fix_yellow_cast".into());
        temperature = Some((-0.24 * intensity).clamp(-1.0, 1.0));
        auto_level.get_or_insert(0.8);
        notes.push("cooled color temperature and balanced channels to remove yellow cast".into());
    } else if blue_cast {
        matched.push("fix_blue_cast".into());
        temperature = Some((0.24 * intensity).clamp(-1.0, 1.0));
        auto_level.get_or_insert(0.8);
        notes.push("warmed color temperature and balanced channels to neutralize blue cast".into());
    } else if contains_any(
        &lower,
        &[
            "white balance",
            "auto wb",
            "color cast",
            "白平衡",
            "自动白平衡",
            "校色",
            "偏色",
            "色偏",
        ],
    ) {
        matched.push("white_balance".into());
        auto_level.get_or_insert((1.0 * intensity).clamp(0.4, 3.0));
        notes.push("balanced RGB channels via percentile auto-level white balance".into());
    }

    // Auto-level / normalize.
    if contains_any(
        &lower,
        &[
            "auto level",
            "auto-level",
            "autolevel",
            "normalize",
            "balance",
            "fix levels",
            "自动色阶",
            "归一化",
            "自动均衡",
            "色阶",
        ],
    ) && !matched.iter().any(|m| m == "white_balance")
    {
        matched.push("auto_level".into());
        auto_level = Some((1.0 * intensity).clamp(0.2, 4.0));
        notes.push("normalized tonal range via percentile auto-level".into());
    }

    // Contrast.
    if contains_any(
        &lower,
        &[
            "low contrast",
            "softer contrast",
            "reduce contrast",
            "flat look",
            "降低对比度",
            "低对比",
            "柔和对比",
        ],
    ) {
        matched.push("reduce_contrast".into());
        contrast = Some((-0.18 * intensity).clamp(-1.0, 1.0));
        notes.push("softened contrast".into());
    } else if contains_any(
        &lower,
        &[
            "contrast",
            "punchy",
            "pop",
            "bold",
            "高对比",
            "对比度",
            "通透",
        ],
    ) {
        matched.push("contrast".into());
        contrast = Some((0.20 * intensity).clamp(-1.0, 1.0));
        notes.push("increased tonal contrast".into());
    }

    // Grayscale / monochrome.
    if contains_any(
        &lower,
        &[
            "grayscale",
            "greyscale",
            "black and white",
            "black & white",
            "b&w",
            "monochrome",
            "mono",
            "黑白",
            "灰度",
            "去色",
            "单色",
        ],
    ) || has_word(&lower, "bw")
    {
        matched.push("grayscale".into());
        grayscale = true;
        contrast.get_or_insert(0.14);
        notes.push("converted to Rec. 709 monochrome".into());
    }

    // Warm / cool temperature (skip if already handled by yellow/blue white balance cast fix).
    if !yellow_cast && !blue_cast {
        if contains_any(
            &lower,
            &[
                "warm", "warmer", "golden", "cozy", "amber", "sunset", "暖色", "暖调", "偏暖",
                "温暖", "日落",
            ],
        ) {
            matched.push("warm".into());
            temperature = Some((0.24 * intensity).clamp(-1.0, 1.0));
            notes.push("shifted color temperature warmer".into());
        } else if contains_any(
            &lower,
            &[
                "cool",
                "cooler",
                "cold",
                "icy",
                "crisp blue",
                "neutralize warm",
                "冷色",
                "冷调",
                "偏冷",
                "清冷",
                "冷白",
            ],
        ) {
            matched.push("cool".into());
            temperature = Some((-0.22 * intensity).clamp(-1.0, 1.0));
            notes.push("shifted color temperature cooler".into());
        }
    }

    // Saturation.
    if contains_any(
        &lower,
        &[
            "vibrant",
            "vivid",
            "more color",
            "saturate",
            "colorful",
            "鲜艳",
            "高饱和",
            "提高饱和度",
            "增加饱和度",
            "浓郁",
        ],
    ) {
        matched.push("vibrant".into());
        saturation = Some((0.28 * intensity).clamp(-1.0, 2.0));
        notes.push("boosted color saturation".into());
    } else if contains_any(
        &lower,
        &[
            "muted",
            "desaturate",
            "less saturated",
            "subtle color",
            "低饱和",
            "降低饱和度",
            "淡雅",
        ],
    ) {
        matched.push("muted".into());
        saturation = Some((-0.28 * intensity).clamp(-1.0, 2.0));
        notes.push("reduced color saturation".into());
    }

    // Sharpen.
    if contains_any(
        &lower,
        &[
            "sharpen",
            "sharp",
            "crisp",
            "clarity",
            "deblur",
            "锐化",
            "清晰度",
            "更清晰",
            "去模糊",
        ],
    ) {
        matched.push("sharpen".into());
        sharpen = Some(((0.55 * intensity).clamp(0.1, 2.0), 1.1));
        notes.push("added unsharp-mask edge sharpening".into());
    }

    // Aspect ratios / crop (parse explicit W:H ratios first, plus social platform shorthands).
    // Important: when marketplace_square is active, do NOT auto-crop from "square"/"方图"
    // unless the user explicitly requested a crop or explicit aspect ratio.
    let explicit_crop_request = contains_any(&lower, &["crop", "裁", "切"]);
    if let Some((aw, ah)) = parse_aspect_ratio_intent(&lower) {
        matched.push(format!("crop_{aw}_{ah}"));
        center_crop = Some((aw, ah));
        notes.push(format!("center-cropped to {aw}:{ah}"));
    } else if contains_any(&lower, &["小红书", "xiaohongshu", "rednote"]) {
        matched.push("crop_3_4".into());
        center_crop = Some((3, 4));
        notes.push("center-cropped to 3:4 portrait cover".into());
    } else if contains_any(
        &lower,
        &["抖音", "快手", "竖屏", "reels", "tiktok", "story"],
    ) {
        matched.push("crop_9_16".into());
        center_crop = Some((9, 16));
        notes.push("center-cropped to 9:16 vertical frame".into());
    } else if contains_any(&lower, &["widescreen", "宽屏"]) {
        matched.push("crop_16_9".into());
        center_crop = Some((16, 9));
        notes.push("center-cropped to 16:9".into());
    } else if contains_any(&lower, &["portrait crop", "instagram", "竖图"]) {
        matched.push("crop_4_5".into());
        center_crop = Some((4, 5));
        notes.push("center-cropped to 4:5".into());
    } else if (!is_marketplace_square || explicit_crop_request)
        && contains_any(&lower, &["square", "正方形", "方图"])
    {
        matched.push("crop_1_1".into());
        center_crop = Some((1, 1));
        notes.push("center-cropped to 1:1 square".into());
    }

    // Explicit resize dimensions (e.g. "1200x800", "resize 1024", "800px", "导出 1200px", "thumbnail", "web").
    if let Some((rw, rh, fit)) = parse_resize_intent(&lower) {
        if is_marketplace_square && rw == rh && rw.is_some_and(|s| (32..=16_384).contains(&s)) {
            let sz = rw.unwrap();
            pad_square = Some((sz, 8.0, [255, 255, 255, 255]));
            matched.push("resize".into());
            notes.push(format!("set white square canvas target to {sz}x{sz}"));
        } else {
            matched.push("resize".into());
            resize = Some((rw, rh, fit));
            notes.push(format!(
                "resized target to {}x{} ({:?})",
                rw.map_or_else(|| "auto".into(), |v| v.to_string()),
                rh.map_or_else(|| "auto".into(), |v| v.to_string()),
                fit
            ));
        }
    } else if contains_any(&lower, &["thumbnail", "thumb", "缩略图"]) {
        matched.push("resize_thumbnail".into());
        resize = Some((Some(320), Some(320), ResizeFit::Contain));
        notes.push("sized down to 320px thumbnail".into());
    } else if contains_any(
        &lower,
        &[
            "web optimize",
            "for web",
            "smaller size",
            "网页优化",
            "网页用",
        ],
    ) {
        matched.push("web_resize".into());
        resize = Some((Some(1600), Some(1600), ResizeFit::Contain));
        notes.push("fit within 1600px web bounding box".into());
    }

    // Target file size compression intent (e.g. "压到 500KB 以内", "under 500KB", "compress to 200KB").
    if let Some(kb) = parse_target_kb_intent(&lower) {
        matched.push("target_size_kb".into());
        suggested_target_kb = Some(kb);
        let fmt = if contains_any(&lower, &["png"]) {
            "png"
        } else if contains_any(&lower, &["webp"]) {
            "webp"
        } else {
            "jpeg"
        };
        suggested_format = Some(fmt.to_string());
        notes.push(format!(
            "configured target file size budget <= {kb} KB ({})",
            fmt.to_uppercase()
        ));
    }

    // Metadata privacy.
    if contains_any(
        &lower,
        &[
            "keep metadata",
            "preserve exif",
            "keep exif",
            "保留元数据",
            "保留exif",
            "保留 exif",
        ],
    ) {
        matched.push("keep_metadata".into());
        strip_metadata = false;
        notes.push("configured to keep metadata where pass-through is possible".into());
    } else if contains_any(
        &lower,
        &[
            "strip metadata",
            "remove metadata",
            "remove exif",
            "strip exif",
            "no exif",
            "privacy",
            "remove gps",
            "strip gps",
            "去元数据",
            "去除元数据",
            "去掉元数据",
            "清除元数据",
            "删除元数据",
            "清理元数据",
            "去exif",
            "去 exif",
            "去除exif",
            "去除 exif",
            "去掉exif",
            "去掉 exif",
            "清除exif",
            "清除 exif",
            "清理exif",
            "清理 exif",
            "删除exif",
            "删除 exif",
            "抹除exif",
            "抹掉exif",
            "隐私",
            "去定位",
            "去gps",
            "去 gps",
        ],
    ) {
        matched.push("strip_metadata".into());
        strip_metadata = true;
        notes.push("stripped EXIF/GPS/container metadata".into());
    }

    let mut ops = Vec::new();
    if let Some((aw, ah)) = center_crop {
        ops.push(Operation::CenterCrop {
            aspect_w: aw,
            aspect_h: ah,
        });
    }
    if let Some((w, h, fit)) = resize {
        ops.push(Operation::Resize {
            width: w,
            height: h,
            fit,
        });
    }
    if let Some(clip) = auto_level {
        ops.push(Operation::AutoLevel {
            clip_percent: round2_f32(clip),
        });
    }
    if let Some(stops) = exposure {
        ops.push(Operation::Exposure {
            stops: round2_f32(stops),
        });
    }
    if let Some(delta) = brightness {
        ops.push(Operation::Brightness {
            delta: round2_f32(delta),
        });
    }
    if grayscale {
        ops.push(Operation::Grayscale);
    }
    if let Some(amount) = contrast {
        ops.push(Operation::Contrast {
            amount: round2_f32(amount),
        });
    }
    if let Some(shift) = temperature
        && !grayscale
    {
        ops.push(Operation::Temperature {
            shift: round2_f32(shift),
        });
    }
    if let Some(amount) = saturation
        && !grayscale
    {
        ops.push(Operation::Saturation {
            amount: round2_f32(amount),
        });
    }
    if let Some((amount, radius)) = sharpen {
        ops.push(Operation::Sharpen {
            amount: round2_f32(amount),
            radius: round2_f32(radius),
        });
    }
    if let Some((size, padding_percent, background)) = pad_square {
        ops.push(Operation::PadSquare {
            size,
            padding_percent,
            background,
        });
    }

    // Deduplicate unsupported hints while keeping order.
    let mut dedup_hints = Vec::new();
    for h in unsupported_hints.drain(..) {
        if !dedup_hints.contains(&h) {
            dedup_hints.push(h);
        }
    }
    unsupported_hints = dedup_hints;

    let (confidence, rationale) = if matched.is_empty() && !unsupported_hints.is_empty() {
        // Honestly report out-of-scope capability without adding unrelated pixel edits.
        (0.20, unsupported_hints.join(" "))
    } else if matched.is_empty() {
        // Honest fallback when prompt did not match known intents.
        ops.push(Operation::AutoLevel { clip_percent: 0.8 });
        let msg = if is_zh {
            "未识别到具体修图关键词，已提供保守的自动色阶与去元数据建议。可尝试：提亮、去灰、白平衡偏黄、锐化、裁成 1:1、小红书封面 3:4、电商白底方图、压到 500KB 以内、去 EXIF。".to_string()
        } else {
            "No specific repair keywords matched; suggested a conservative auto-level and metadata strip. Try keywords like brighten, dehaze, yellow cast, sharpen, crop 1:1, crop 3:4, marketplace square, under 500KB, or strip EXIF.".to_string()
        };
        (0.35, msg)
    } else {
        let conf = (0.76 + (matched.len().min(4) as f32) * 0.05).min(0.96);
        let mut text = format!("Offline rule match: {}.", notes.join("; "));
        if !unsupported_hints.is_empty() {
            text.push(' ');
            text.push_str(&unsupported_hints.join(" "));
        }
        (conf, text)
    };

    let recipe = Recipe {
        version: 1,
        name: Some(if raw.is_empty() {
            "Suggested Repair".into()
        } else {
            format!("Suggestion: {}", truncate(raw, 48))
        }),
        description: Some(rationale.clone()),
        strip_metadata,
        operations: ops,
    };

    RecipeSuggestion {
        prompt: raw.to_string(),
        source: SuggestionSource::OfflineRules,
        status: "suggested_not_applied".into(),
        confidence: round2_f32(confidence),
        matched_intents: matched,
        rationale,
        unsupported_hints,
        suggested_target_kb,
        suggested_format,
        fallback_reason: None,
        recipe,
    }
}

fn contains_cjk(s: &str) -> bool {
    s.chars()
        .any(|c| ('\u{4E00}'..='\u{9FFF}').contains(&c) || ('\u{3400}'..='\u{4DBF}').contains(&c))
}

fn detect_unsupported_capabilities(lower: &str, is_zh: bool) -> Vec<String> {
    let mut hints = Vec::new();

    if contains_any(
        lower,
        &[
            "证件照底色",
            "证件照换底",
            "换底色",
            "改底色",
            "换蓝底",
            "换红底",
            "换白底",
            "蓝底证件照",
            "红底证件照",
            "白底证件照",
            "抠图",
            "去背景",
            "去除背景",
            "移除背景",
            "换背景",
            "透明背景",
            "remove background",
            "remove bg",
            "replace background",
            "change background",
            "id photo background",
            "passport background",
            "matting",
            "cutout",
            "transparent background",
        ],
    ) {
        hints.push(if is_zh {
            "暂不支持 AI 抠图或更换证件照底色：PixelPatch 为纯本地确定性像素引擎，不含 AI 人像分割模型。支持白底留白方图（电商白底方图）、比例裁切（如 3:4 / 1:1）及亮度/白平衡调整。".into()
        } else {
            "AI background removal / ID photo background replacement is not supported: PixelPatch is a deterministic offline pixel engine without AI matting models. Supported alternatives include white padded squares ('marketplace square'), aspect cropping (e.g. 3:4, 1:1), and tonal cleanup.".into()
        });
    } else if contains_any(lower, &["证件照", "id photo", "passport photo"]) {
        hints.push(if is_zh {
            "提示：PixelPatch 不支持 AI 抠图换底色；若仅需裁剪比例或调整亮度/体积，可指定如「裁成 3:4，提亮，压到 500KB 以内」。".into()
        } else {
            "Note: PixelPatch does not perform AI background replacement for ID photos; for cropping or compression, try e.g. 'crop 3:4, brighten, under 500KB'.".into()
        });
    }

    if contains_any(
        lower,
        &[
            "去水印",
            "除水印",
            "消除笔",
            "去路人",
            "去杂物",
            "remove watermark",
            "watermark removal",
            "inpaint",
            "magic eraser",
            "erase object",
        ],
    ) {
        hints.push(if is_zh {
            "暂不支持 AI 去水印或物体消除（需要生成式修补模型，超出纯确定性管线范围）。".into()
        } else {
            "AI watermark or object removal (generative inpainting) is out of scope for PixelPatch's deterministic pipeline.".into()
        });
    }

    if contains_any(
        lower,
        &[
            "美颜",
            "磨皮",
            "瘦脸",
            "祛痘",
            "液化",
            "skin smooth",
            "face retouch",
            "blemish",
            "liquify",
        ],
    ) {
        hints.push(if is_zh {
            "暂不支持人像美颜、磨皮或液化变形，仅支持确定性曝光/色彩/锐化/裁剪。".into()
        } else {
            "Portrait beauty retouching, skin smoothing, and face warping are not supported; only deterministic tonal, color, sharpening, and geometry ops are available.".into()
        });
    }

    if contains_any(
        lower,
        &[
            "超分",
            "ai放大",
            "ai 放大",
            "无损放大",
            "super resolution",
            "ai upscale",
            "diffusion",
            "generative",
        ],
    ) {
        hints.push(if is_zh {
            "暂不支持 AI 超分辨率放大或生成式重绘，缩放采用确定性 Lanczos3/Catmull-Rom 插值。".into()
        } else {
            "AI super-resolution and generative synthesis are not supported; resizing uses deterministic Lanczos3/Catmull-Rom interpolation.".into()
        });
    }

    if contains_any(
        lower,
        &[
            "旋转",
            "顺时针",
            "逆时针",
            "翻转",
            "镜像",
            "水平翻转",
            "垂直翻转",
            "rotate",
            "flip horizontal",
            "flip vertical",
            "mirror image",
        ],
    ) {
        hints.push(if is_zh {
            "配方暂未提供手动旋转/翻转算子（JPEG/PNG/WebP 的 EXIF 方向标签会在解码时自动校正）。".into()
        } else {
            "Manual rotate/flip operations are not yet in the v1 recipe schema (EXIF orientation tags are automatically normalized on decode).".into()
        });
    }

    hints
}

fn parse_aspect_ratio_intent(lower: &str) -> Option<(u32, u32)> {
    let normalized = lower.replace('：', ":");
    let chars: Vec<char> = normalized.chars().collect();
    for (i, &c) in chars.iter().enumerate() {
        if c != ':' {
            continue;
        }
        // Scan digits immediately before ':'
        let mut left_start = i;
        while left_start > 0 && chars[left_start - 1].is_ascii_digit() {
            left_start -= 1;
        }
        // Scan digits immediately after ':'
        let mut right_end = i + 1;
        while right_end < chars.len() && chars[right_end].is_ascii_digit() {
            right_end += 1;
        }
        if left_start == i || right_end == i + 1 {
            continue;
        }
        let left_str: String = chars[left_start..i].iter().collect();
        let right_str: String = chars[i + 1..right_end].iter().collect();
        if let (Ok(w), Ok(h)) = (left_str.parse::<u32>(), right_str.parse::<u32>())
            && (1..=21).contains(&w)
            && (1..=21).contains(&h)
        {
            return Some((w, h));
        }
    }
    None
}

fn parse_target_kb_intent(lower: &str) -> Option<u64> {
    let bytes = lower.as_bytes();
    let len = bytes.len();
    let mut i = 0;
    while i < len {
        if bytes[i].is_ascii_digit() {
            let start = i;
            let mut has_dot = false;
            while i < len && (bytes[i].is_ascii_digit() || (bytes[i] == b'.' && !has_dot)) {
                if bytes[i] == b'.' {
                    has_dot = true;
                }
                i += 1;
            }
            let num_str = &lower[start..i];
            let mut j = i;
            while j < len && bytes[j].is_ascii_whitespace() {
                j += 1;
            }
            let rest = &lower[j..];
            let unit_kb = if rest.starts_with("kb") {
                Some(1.0_f64)
            } else if rest.starts_with("mb") {
                Some(1024.0_f64)
            } else if rest.starts_with('k')
                && !rest
                    .as_bytes()
                    .get(1)
                    .is_some_and(|b| b.is_ascii_alphabetic())
                && contains_any(
                    lower,
                    &[
                        "压",
                        "缩",
                        "以内",
                        "以下",
                        "小于",
                        "不超过",
                        "限制",
                        "控制",
                        "under",
                        "max",
                        "limit",
                        "compress",
                        "size",
                        "budget",
                    ],
                )
            {
                Some(1.0_f64)
            } else {
                None
            };

            if let Some(mult) = unit_kb
                && let Ok(val) = num_str.parse::<f64>()
                && val.is_finite()
                && val > 0.0
            {
                let kb = (val * mult).round() as u64;
                if (1..=50_000).contains(&kb) {
                    return Some(kb);
                }
            }
        } else {
            i += 1;
        }
    }
    None
}

fn contains_any(haystack: &str, needles: &[&str]) -> bool {
    needles.iter().any(|n| haystack.contains(n))
}

fn has_word(haystack: &str, word: &str) -> bool {
    haystack
        .split(|c: char| !c.is_alphanumeric())
        .any(|tok| tok == word)
}

fn parse_resize_intent(lower: &str) -> Option<(Option<u32>, Option<u32>, ResizeFit)> {
    let fit = if contains_any(lower, &["cover", "fill", "填充", "铺满"]) {
        ResizeFit::Cover
    } else if contains_any(lower, &["exact", "stretch", "拉伸"]) {
        ResizeFit::Exact
    } else {
        ResizeFit::Contain
    };

    let split_delim = |c: char| {
        c.is_whitespace()
            || matches!(
                c,
                ',' | ';' | '，' | '、' | '；' | '。' | '：' | '(' | ')' | '（' | '）'
            )
    };

    let tokens: Vec<&str> = lower.split(split_delim).filter(|t| !t.is_empty()).collect();

    // Pattern 1: WxH such as "1200x800", "512×512", or "缩放1200x800px".
    for token in &tokens {
        let trimmed = token.trim_end_matches("px");
        let cleaned = trimmed.trim_start_matches(|c: char| !c.is_ascii_digit());
        if let Some((a, b)) = cleaned.split_once('x').or_else(|| cleaned.split_once('×'))
            && let (Ok(w), Ok(h)) = (a.parse::<u32>(), b.parse::<u32>())
            && (16..=16_384).contains(&w)
            && (16..=16_384).contains(&h)
        {
            return Some((Some(w), Some(h), fit));
        }
    }

    // Pattern 2: "<N>px", "导出1200px", "resize <N>", "width <N>", "height <N>", "宽 1080", "高 720".
    for (idx, tok) in tokens.iter().enumerate() {
        if let Some(before_px) = tok.strip_suffix("px") {
            let digits_start = before_px
                .rfind(|c: char| !c.is_ascii_digit())
                .map(|i| i + before_px[i..].chars().next().map_or(1, char::len_utf8))
                .unwrap_or(0);
            let prefix = &before_px[..digits_start];
            let num_str = &before_px[digits_start..];
            if let Ok(dim) = num_str.parse::<u32>()
                && (16..=16_384).contains(&dim)
            {
                let prev = idx.checked_sub(1).and_then(|i| tokens.get(i)).copied();
                if matches!(prev, Some("height" | "h" | "高" | "高度"))
                    || matches!(prefix, "高" | "高度" | "h")
                {
                    return Some((None, Some(dim), fit));
                }
                if matches!(prev, Some("width" | "w" | "宽" | "宽度"))
                    || matches!(prefix, "宽" | "宽度" | "w")
                {
                    return Some((Some(dim), None, fit));
                }
                return Some((Some(dim), Some(dim), fit));
            }
        }

        if matches!(
            *tok,
            "resize"
                | "scale"
                | "width"
                | "height"
                | "max"
                | "缩放"
                | "尺寸"
                | "导出"
                | "宽"
                | "宽度"
                | "高"
                | "高度"
        ) {
            for lookahead in 1..=3 {
                if let Some(cand) = tokens.get(idx + lookahead)
                    && let Ok(dim) = cand.trim_end_matches("px").parse::<u32>()
                    && (16..=16_384).contains(&dim)
                {
                    return if matches!(*tok, "width" | "宽" | "宽度") {
                        Some((Some(dim), None, fit))
                    } else if matches!(*tok, "height" | "高" | "高度") {
                        Some((None, Some(dim), fit))
                    } else {
                        Some((Some(dim), Some(dim), fit))
                    };
                }
            }
        }
    }

    None
}

fn truncate(s: &str, max_chars: usize) -> String {
    let mut out: String = s.chars().take(max_chars).collect();
    if s.chars().count() > max_chars {
        out.push('…');
    }
    out
}

fn round2_f32(v: f32) -> f32 {
    (v * 100.0).round() / 100.0
}

#[derive(Serialize)]
struct ChatRequest {
    model: String,
    temperature: f32,
    messages: Vec<ChatMessage>,
}

#[derive(Serialize)]
struct ChatMessage {
    role: &'static str,
    content: String,
}

#[derive(Deserialize)]
struct ChatResponse {
    choices: Vec<ChatChoice>,
}

#[derive(Deserialize)]
struct ChatChoice {
    message: ChatChoiceMessage,
}

#[derive(Deserialize)]
struct ChatChoiceMessage {
    content: String,
}

async fn request_openai_compatible(
    prompt: &str,
    dimensions: Option<(u32, u32)>,
    cfg: &AiEndpointConfig,
) -> Result<RecipeSuggestion> {
    let endpoint = format!("{}/chat/completions", cfg.base_url.trim_end_matches('/'));
    let dim_note = dimensions
        .map(|(w, h)| format!("Image dimensions: {w}x{h}px (no pixel data sent)."))
        .unwrap_or_else(|| "Image dimensions unknown (no pixel data sent).".into());

    let system = concat!(
        "You convert natural-language photo repair requests into a deterministic PixelPatch JSON recipe. ",
        "Return ONLY valid JSON matching: ",
        "{\"version\":1,\"name\":\"...\",\"description\":\"...\",\"strip_metadata\":true,\"operations\":[...]}. ",
        "Allowed operations: ",
        "{\"op\":\"exposure\",\"stops\":-4..4}, ",
        "{\"op\":\"brightness\",\"delta\":-1..1}, ",
        "{\"op\":\"contrast\",\"amount\":-1..1}, ",
        "{\"op\":\"saturation\",\"amount\":-1..2}, ",
        "{\"op\":\"temperature\",\"shift\":-1..1}, ",
        "{\"op\":\"sharpen\",\"amount\":0..3,\"radius\":0.5..5}, ",
        "{\"op\":\"grayscale\"}, ",
        "{\"op\":\"auto_level\",\"clip_percent\":0..10}, ",
        "{\"op\":\"resize\",\"width\":int?,\"height\":int?,\"fit\":\"contain\"|\"cover\"|\"exact\"}, ",
        "{\"op\":\"center_crop\",\"aspect_w\":int,\"aspect_h\":int}. ",
        "No markdown fences, no commentary."
    );

    let body = ChatRequest {
        model: cfg.model.clone(),
        temperature: 0.1,
        messages: vec![
            ChatMessage {
                role: "system",
                content: system.to_string(),
            },
            ChatMessage {
                role: "user",
                content: format!("{dim_note}\nUser intent: {prompt}"),
            },
        ],
    };

    let client = reqwest::Client::builder()
        .timeout(Duration::from_secs(12))
        .build()
        .map_err(|e| PixelPatchError::AiRequest(e.to_string()))?;

    let mut req = client.post(&endpoint).json(&body);
    if let Some(key) = &cfg.api_key {
        req = req.bearer_auth(key);
    }

    let resp = req
        .send()
        .await
        .map_err(|e| PixelPatchError::AiRequest(e.to_string()))?;

    if !resp.status().is_success() {
        return Err(PixelPatchError::AiRequest(format!(
            "HTTP {}",
            resp.status()
        )));
    }

    let parsed: ChatResponse = resp
        .json()
        .await
        .map_err(|e| PixelPatchError::AiRequest(e.to_string()))?;

    let content = parsed
        .choices
        .first()
        .map(|c| c.message.content.trim().to_string())
        .ok_or_else(|| PixelPatchError::AiRequest("empty choices from AI endpoint".into()))?;

    let cleaned = strip_code_fences(&content);
    let recipe = Recipe::from_json_str(cleaned)?;

    Ok(RecipeSuggestion {
        prompt: prompt.trim().to_string(),
        source: SuggestionSource::OpenAiCompatible,
        status: "suggested_not_applied".into(),
        confidence: 0.90,
        matched_intents: recipe
            .operations
            .iter()
            .map(|o| o.kind().to_string())
            .collect(),
        rationale: format!(
            "Suggested via OpenAI-compatible model `{}` (text-only; zero pixels uploaded).",
            cfg.model
        ),
        unsupported_hints: Vec::new(),
        suggested_target_kb: None,
        suggested_format: None,
        fallback_reason: None,
        recipe,
    })
}

fn strip_code_fences(raw: &str) -> &str {
    let trimmed = raw.trim();
    if let Some(rest) = trimmed.strip_prefix("```") {
        let after_lang = rest.split_once('\n').map(|(_, body)| body).unwrap_or(rest);
        after_lang.trim().trim_end_matches("```").trim()
    } else {
        trimmed
    }
}
