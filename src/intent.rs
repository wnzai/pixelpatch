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
    let lower = raw.to_ascii_lowercase().replace('：', ":");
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

    // Negation intents: suppress operations the user explicitly opted out of.
    let negate_sharpen = lower.match_indices("锐化").any(|(at, _)| {
        let prefix = lower[..at].trim_end();
        chinese_negated(prefix, &["做", "进行", "加", "添加", "使用", "应用"])
            || prefix.ends_with("关闭")
    }) || contains_any(
        &lower,
        &[
            "no sharpen",
            "no sharpening",
            "without sharpen",
            "without sharpening",
            "don't sharpen",
            "don’t sharpen",
            "do not sharpen",
            "skip sharpen",
        ],
    );
    let negate_auto_level = contains_any(
        &lower,
        &[
            "不要自动色阶",
            "不做自动色阶",
            "不自动色阶",
            "无需自动色阶",
            "no auto level",
            "no auto-level",
            "without auto level",
            "without auto-level",
            "don't auto level",
            "don't auto-level",
        ],
    );
    let grayscale_intent = grayscale_intent(&lower);
    let negate_crop = contains_any(
        &lower,
        &[
            "不要裁剪",
            "不要裁切",
            "不裁剪",
            "不裁切",
            "别裁剪",
            "别裁切",
            "别裁",
            "无需裁剪",
            "无需裁切",
            "no crop",
            "no cropping",
            "don't crop",
            "do not crop",
            "without crop",
            "without cropping",
        ],
    );
    let negate_contrast = contains_any(
        &lower,
        &[
            "不要对比度",
            "不调对比度",
            "不要高对比",
            "不加对比",
            "no contrast",
            "without contrast",
            "don't adjust contrast",
            "skip contrast",
        ],
    );
    let negate_saturation = contains_any(
        &lower,
        &[
            "不要饱和度",
            "不调饱和度",
            "不改饱和度",
            "no saturation",
            "without saturation",
            "don't adjust saturation",
        ],
    );
    let (wants_keep_meta, wants_strip_meta) = metadata_intent(&lower);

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
    ) || (lower.contains("清理") && !wants_keep_meta && !wants_strip_meta)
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
        exposure = Some(0.18);
        sharpen = Some((0.55, 1.0));
        if grayscale_intent == Some(false) {
            notes.push("enhanced document scan while preserving color".into());
        } else {
            grayscale = true;
            contrast = Some(0.36);
            notes.push("applied high-legibility monochrome document scan cleanup".into());
        }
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

    // Exposure / brightness (detect conflicts when both brighten and darken are requested).
    let wants_darken = contains_any(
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
    );
    let wants_brighten_explicit = contains_any(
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
        ],
    );
    let wants_brighten = wants_brighten_explicit || (!wants_darken && lower.contains("亮度"));

    if wants_darken && wants_brighten {
        exposure = None;
        brightness = None;
        unsupported_hints.push(if is_zh {
            "检测到冲突需求（同时要求提亮与压暗），已跳过曝光调整，请保留其中一个方向。".into()
        } else {
            "Conflicting intent detected (both brighten and darken requested); skipped exposure adjustment—please specify one direction.".into()
        });
    } else if wants_darken {
        matched.push("darken".into());
        exposure = Some((-0.45 * intensity).clamp(-4.0, 4.0));
        notes.push("pulled down exposure to recover highlights".into());
    } else if wants_brighten {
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
    if yellow_cast && blue_cast {
        temperature = None;
        unsupported_hints.push(if is_zh {
            "检测到冲突需求（同时要求去黄与去蓝），已跳过色温校正，请保留其一。".into()
        } else {
            "Conflicting intent detected (both yellow cast and blue cast fix requested); skipped temperature shift.".into()
        });
    } else if yellow_cast {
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
    if negate_auto_level {
        auto_level = None;
        matched.push("no_auto_level".into());
        notes.push("skipped auto-level as requested".into());
    } else if contains_any(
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

    // Contrast (respect negation and detect high vs low conflict).
    if negate_contrast {
        contrast = None;
        matched.push("no_contrast".into());
        notes.push("skipped contrast adjustment as requested".into());
    } else {
        let wants_reduce_contrast = contains_any(
            &lower,
            &[
                "low contrast",
                "softer contrast",
                "reduce contrast",
                "flat look",
                "降低对比度",
                "低对比",
                "柔和对比",
                "减对比",
            ],
        );
        let wants_increase_contrast_explicit = contains_any(
            &lower,
            &[
                "high contrast",
                "more contrast",
                "boost contrast",
                "punchy",
                "pop",
                "bold",
                "高对比",
                "提高对比度",
                "增加对比度",
                "加对比",
                "通透",
            ],
        );
        let wants_increase_contrast = wants_increase_contrast_explicit
            || (!wants_reduce_contrast && contains_any(&lower, &["contrast", "对比度"]));

        if wants_reduce_contrast && wants_increase_contrast {
            contrast = None;
            unsupported_hints.push(if is_zh {
                "检测到冲突需求（同时要求高对比与低对比），已跳过对比度调整，请保留其一。".into()
            } else {
                "Conflicting intent detected (both higher and lower contrast requested); skipped contrast adjustment.".into()
            });
        } else if wants_reduce_contrast {
            matched.push("reduce_contrast".into());
            contrast = Some((-0.18 * intensity).clamp(-1.0, 1.0));
            notes.push("softened contrast".into());
        } else if wants_increase_contrast {
            matched.push("contrast".into());
            contrast = Some((0.20 * intensity).clamp(-1.0, 1.0));
            notes.push("increased tonal contrast".into());
        }
    }

    // Grayscale / monochrome.
    if grayscale_intent == Some(false) {
        matched.push("no_grayscale".into());
        notes.push("kept color (skipped grayscale as requested)".into());
    } else if grayscale_intent == Some(true) {
        matched.push("grayscale".into());
        grayscale = true;
        if !negate_contrast {
            contrast.get_or_insert(0.14);
        }
        notes.push("converted to Rec. 709 monochrome".into());
    }

    // Warm / cool temperature (skip if already handled by yellow/blue white balance cast fix).
    if !yellow_cast && !blue_cast {
        let lower_no_neutralize_warm = lower.replace("neutralize warm", "");
        let wants_warm = contains_any(
            &lower_no_neutralize_warm,
            &[
                "warm", "warmer", "golden", "cozy", "amber", "sunset", "暖色", "暖调", "偏暖",
                "温暖", "日落",
            ],
        );
        let wants_cool = contains_any(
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
        );
        if wants_warm && wants_cool {
            temperature = None;
            unsupported_hints.push(if is_zh {
                "检测到冲突需求（同时要求暖调与冷调），已跳过色温调整，请保留其一。".into()
            } else {
                "Conflicting intent detected (both warm and cool temperature requested); skipped temperature shift.".into()
            });
        } else if wants_warm {
            matched.push("warm".into());
            temperature = Some((0.24 * intensity).clamp(-1.0, 1.0));
            notes.push("shifted color temperature warmer".into());
        } else if wants_cool {
            matched.push("cool".into());
            temperature = Some((-0.22 * intensity).clamp(-1.0, 1.0));
            notes.push("shifted color temperature cooler".into());
        }
    }

    // Saturation (respect negation and detect vibrant vs muted conflict).
    if negate_saturation {
        saturation = None;
        matched.push("no_saturation".into());
        notes.push("skipped saturation adjustment as requested".into());
    } else {
        let lower_no_desat = lower
            .replace("desaturate", "")
            .replace("less saturated", "");
        let wants_vibrant = contains_any(
            &lower_no_desat,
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
        );
        let wants_muted = contains_any(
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
        );
        if wants_vibrant && wants_muted {
            saturation = None;
            unsupported_hints.push(if is_zh {
                "检测到冲突需求（同时要求高饱和与低饱和），已跳过饱和度调整，请保留其一。".into()
            } else {
                "Conflicting intent detected (both high and low saturation requested); skipped saturation adjustment.".into()
            });
        } else if wants_vibrant {
            matched.push("vibrant".into());
            saturation = Some((0.28 * intensity).clamp(-1.0, 2.0));
            notes.push("boosted color saturation".into());
        } else if wants_muted {
            matched.push("muted".into());
            saturation = Some((-0.28 * intensity).clamp(-1.0, 2.0));
            notes.push("reduced color saturation".into());
        }
    }

    // Sharpen (respect explicit negation even when a high-level intent like clean_product_photo added it).
    if negate_sharpen {
        sharpen = None;
        matched.push("no_sharpen".into());
        notes.push("skipped sharpening as requested".into());
    } else if contains_any(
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
    let is_xhs = contains_any(&lower, &["小红书", "xiaohongshu", "rednote"]);
    let is_douyin = contains_any(&lower, &["抖音", "快手", "reels", "tiktok", "story"]);
    let is_vertical_frame = is_douyin || contains_any(&lower, &["竖屏"]);
    let mut platform_size = None;

    if negate_crop {
        center_crop = None;
        if resize.is_some_and(|(_, _, fit)| fit == ResizeFit::Cover) {
            resize = None;
        }
        matched.push("no_crop".into());
        notes.push("skipped cropping as requested".into());
    } else {
        let explicit_crop_request = contains_any(&lower, &["crop", "裁", "切"]);
        if let Some((aw, ah)) = parse_aspect_ratio_intent(&lower) {
            matched.push(format!("crop_{aw}_{ah}"));
            center_crop = Some((aw, ah));
            notes.push(format!("center-cropped to {aw}:{ah}"));
        } else if is_xhs {
            matched.push("crop_3_4".into());
            center_crop = Some((3, 4));
            notes.push("center-cropped to 3:4 portrait cover".into());
        } else if is_vertical_frame {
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
    }

    if is_xhs && center_crop == Some((3, 4)) {
        platform_size = Some(1440);
    } else if is_douyin && center_crop == Some((9, 16)) {
        platform_size = Some(1920);
    }

    // Explicit resize dimensions (e.g. "1200x800", "800*600", "宽800", "resize 1024", "800px", "thumbnail", "web").
    // Overrides any platform default dimensions (e.g. Xiaohongshu 1080x1440 or Douyin 1080x1920).
    if let Some((rw, rh, fit)) = parse_resize_intent(&lower) {
        if is_marketplace_square && rw == rh && rw.is_some_and(|s| (32..=16_384).contains(&s)) {
            let sz = rw.unwrap();
            pad_square = Some((sz, 8.0, [255, 255, 255, 255]));
            matched.push("resize".into());
            notes.push(format!("set white square canvas target to {sz}x{sz}"));
        } else {
            matched.push("resize".into());
            let fit = if negate_crop && fit == ResizeFit::Cover {
                ResizeFit::Contain
            } else {
                fit
            };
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
    } else if let Some(height) = platform_size {
        resize = Some((Some(1080), Some(height), ResizeFit::Cover));
        notes.push(format!("sized to standard 1080x{height} cover"));
    }

    // Target file size compression intent (e.g. "压到 500KB 以内", "under 500KB", "0.5MB", "1M 以内").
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

    // Metadata privacy (respect negation and detect keep vs strip conflict).
    if wants_keep_meta && wants_strip_meta {
        unsupported_hints.push(if is_zh {
            "检测到冲突需求（同时要求保留与去除元数据），默认保持剥离元数据以保护隐私。".into()
        } else {
            "Conflicting intent detected (both keep and strip metadata requested); kept privacy-safe default (strip metadata).".into()
        });
    }
    if wants_keep_meta && !wants_strip_meta {
        matched.push("keep_metadata".into());
        strip_metadata = false;
        notes.push("configured to keep metadata where pass-through is possible".into());
    } else if wants_strip_meta {
        matched.push("strip_metadata".into());
        strip_metadata = true;
        notes.push("configured to strip EXIF/GPS/container metadata".into());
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
        ops.push(Operation::Grayscale {});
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
        // Concise summary line; detailed capability/conflict explanation lives in `unsupported_hints`
        // so UI and CLI do not repeat the same paragraph twice.
        let summary = if is_zh {
            "当前需求包含暂不支持的能力或冲突指令，未生成像素修改。".to_string()
        } else {
            "Request contains unsupported capabilities or conflicting instructions; no pixel edits generated.".to_string()
        };
        (0.20, summary)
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
        let text = format!("Offline rule match: {}.", notes.join("; "));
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
    let chars: Vec<char> = lower.chars().collect();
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
    let has_size_context = contains_any(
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
            "体积",
            "大小",
        ],
    );
    let bytes = lower.as_bytes();
    let len = bytes.len();
    let mut i = 0;
    let mut shorthand = None;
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
            let Ok(val) = num_str.parse::<f64>() else {
                continue;
            };
            if !val.is_finite() || val <= 0.0 {
                continue;
            }
            let mut j = i;
            while j < len && bytes[j].is_ascii_whitespace() {
                j += 1;
            }
            let rest = &lower[j..];
            let next_after_1_is_alpha = rest
                .as_bytes()
                .get(1)
                .is_some_and(|b| b.is_ascii_alphabetic());
            let next_after_2_is_alpha = rest
                .as_bytes()
                .get(2)
                .is_some_and(|b| b.is_ascii_alphabetic());

            let unit_kb = if rest.starts_with("kb") && !next_after_2_is_alpha {
                Some(1.0_f64)
            } else if rest.starts_with("mb") && !next_after_2_is_alpha {
                Some(1024.0_f64)
            } else if rest.starts_with('k')
                && !next_after_1_is_alpha
                && (has_size_context || val >= 16.0)
            {
                // Avoid misparsing display resolutions like "2k"/"4k"/"8k" as KB unless size context is present.
                Some(1.0_f64)
            } else if rest.starts_with('m') && !next_after_1_is_alpha && has_size_context {
                Some(1024.0_f64)
            } else {
                None
            };

            if let Some(mult) = unit_kb {
                let kb = (val * mult).round() as u64;
                if (1..=50_000).contains(&kb) {
                    if rest.starts_with("kb") || rest.starts_with("mb") {
                        return Some(kb);
                    }
                    shorthand.get_or_insert(kb);
                }
            }
        } else {
            i += 1;
        }
    }
    shorthand
}

fn contains_any(haystack: &str, needles: &[&str]) -> bool {
    needles.iter().any(|n| haystack.contains(n))
}

// Resolve each operation against its own object before combining requests.
// An explicit removal always wins, including a request to remove GPS alone.
fn metadata_intent(lower: &str) -> (bool, bool) {
    let mut keep = false;
    let mut strip = contains_any(lower, &["隐私", "privacy"]);
    for object in [
        "元数据",
        "exif",
        "gps",
        "定位",
        "位置",
        "地理位置",
        "经纬度",
        "坐标",
    ] {
        let location = !matches!(object, "元数据" | "exif");
        for (at, _) in lower.match_indices(object) {
            if object.is_ascii()
                && lower[at + object.len()..].starts_with(|c: char| c.is_ascii_alphanumeric())
            {
                continue;
            }
            let prefix = lower[..at].trim_end_matches([' ', '\t', ':', '：']);
            let prefix = [
                "原图的",
                "照片的",
                "图片的",
                "原始",
                "所有",
                "全部",
                "照片中的",
                "图片中的",
                "原图中的",
                "图像中的",
                "照片里的",
                "图片里的",
                "原图里的",
                "图像里的",
                "照片中",
                "图片中",
                "照片里",
                "图片里",
                "内嵌的",
                "所有的",
                "全部的",
            ]
            .iter()
            .find_map(|word| prefix.strip_suffix(word))
            .unwrap_or(prefix)
            .trim_end();
            for action in [
                "保留", "保存", "保住", "去除", "去掉", "清除", "清理", "删除", "移除", "抹除",
                "抹掉", "删掉", "擦除", "删", "去",
            ] {
                let Some(before) = prefix.strip_suffix(action) else {
                    continue;
                };
                let preserve = matches!(action, "保留" | "保存" | "保住");
                let negated = chinese_negated(before, &["把", "将", "做", "进行"]);
                if preserve != negated {
                    keep |= !location;
                } else {
                    strip = true;
                }
                break;
            }
        }
    }

    let normalized = lower.replace(['’', '‘'], "'");
    for clause in normalized.split([',', '.', ';', '!', '?', '，', '。', '；', '！', '？', '\n'])
    {
        // Keep contractions intact, but treat punctuation such as GPS:
        // and hyphens in geo-tags as word boundaries.
        let words: Vec<_> = clause
            .split(|c: char| !c.is_ascii_alphanumeric() && c != '\'')
            .map(|word| word.trim_matches('\''))
            .filter(|word| !word.is_empty())
            .collect();
        for (i, object) in words.iter().enumerate() {
            if !matches!(
                *object,
                "metadata"
                    | "exif"
                    | "gps"
                    | "location"
                    | "geolocation"
                    | "geotag"
                    | "geotags"
                    | "geotagging"
                    | "coordinates"
                    | "geo"
            ) {
                continue;
            }
            if *object == "geo"
                && !matches!(words.get(i + 1).copied(), Some("tag" | "tags" | "location"))
            {
                continue;
            }
            let mut prefix = words[..i].iter().rev().copied().skip_while(|word| {
                matches!(
                    *word,
                    "the"
                        | "all"
                        | "any"
                        | "original"
                        | "image"
                        | "photo"
                        | "picture"
                        | "precise"
                        | "geographic"
                        | "geographical"
                        | "embedded"
                        | "my"
                        | "your"
                        | "its"
                )
            });
            let action = prefix.next();
            let preserve = matches!(action, Some("keep" | "preserve" | "retain" | "save"));
            let remove = matches!(
                action,
                Some(
                    "remove" | "strip" | "delete" | "erase" | "clear" | "discard" | "drop" | "wipe"
                )
            );
            let negated = matches!(
                prefix.next(),
                Some("don't" | "dont" | "not" | "never" | "no" | "without" | "avoid" | "skip")
            );
            if preserve || remove {
                if preserve != negated {
                    keep |= matches!(*object, "metadata" | "exif");
                } else {
                    strip = true;
                }
            } else if action == Some("no") {
                if *object == "exif" && words.get(i + 1) == Some(&"strip") {
                    keep = true;
                } else {
                    strip = true;
                }
            }
        }
    }
    (keep, strip)
}

// An explicit request to retain color takes precedence over a monochrome
// preset. Limit negation to the conversion itself, not an earlier edit.
fn grayscale_intent(lower: &str) -> Option<bool> {
    match (chinese_grayscale(lower), english_grayscale(lower)) {
        (Some(false), _) | (_, Some(false)) => Some(false),
        (Some(true), _) | (_, Some(true)) => Some(true),
        _ => None,
    }
}

// Only skip words belonging to this operation. Punctuation and other
// edits stop the search, so 不要锐化，转成黑白 still requests grayscale.
fn chinese_negated(mut prefix: &str, modifiers: &[&str]) -> bool {
    prefix = prefix.trim_end();
    while let Some(rest) = modifiers.iter().find_map(|word| prefix.strip_suffix(word)) {
        prefix = rest.trim_end();
    }
    [
        "不",
        "不要",
        "别",
        "不需要",
        "无需",
        "不用",
        "避免",
        "禁止",
        "切勿",
        "取消",
        "拒绝",
    ]
    .iter()
    .any(|word| prefix.ends_with(word))
}

fn chinese_grayscale(lower: &str) -> Option<bool> {
    #[rustfmt::skip]
    const CONVERSION: &[&str] = &[
        "转成", "转为", "转换成", "转换为", "转", "变成", "变为", "改成", "改为", "调成",
        "做成", "处理成", "使用", "用", "把", "将", "图片", "图像", "原图", "照片", "它", "这张图", "图",
    ];
    let mut requested = false;
    for term in ["黑白", "灰度", "灰阶", "去色", "单色"] {
        for (at, _) in lower.match_indices(term) {
            requested = true;
            if chinese_negated(&lower[..at], CONVERSION) {
                return Some(false);
            }
        }
    }
    for verb in [
        "保持", "保留", "维持", "保住", "去掉", "去除", "移除", "删除",
    ] {
        let removal = matches!(verb, "去掉" | "去除" | "移除" | "删除");
        for (at, _) in lower.match_indices(verb) {
            // A negated removal preserves color only when its object is
            // color, independently of requests to remove metadata.
            if chinese_negated(&lower[..at], &["把", "将"]) != removal {
                continue;
            }
            let rest = lower[at + verb.len()..].trim_start();
            let rest = [
                "原有的",
                "原来的",
                "原本的",
                "原图的",
                "照片的",
                "图片的",
                "图像的",
                "原始的",
                "原始",
                "原有",
                "原来",
                "原本",
                "原图",
            ]
            .iter()
            .find_map(|word| rest.strip_prefix(word))
            .unwrap_or(rest);
            if ["彩色", "颜色", "色彩", "原色"]
                .iter()
                .any(|word| rest.starts_with(word))
            {
                return Some(false);
            }
        }
    }

    requested.then_some(true)
}

fn english_grayscale(lower: &str) -> Option<bool> {
    #[rustfmt::skip]
    const CONVERSION: &[&str] = &[
        "make", "making", "turn", "turning", "convert", "converting", "change", "switch",
        "transform", "render", "apply", "use", "using", "go", "to", "into", "in", "as",
        "it", "this", "the", "a", "an", "image", "photo", "picture", "original", "natural",
        "its", "my", "please", "filter",
    ];
    let negated = |word: &str| {
        matches!(
            word,
            "no" | "not" | "don't" | "dont" | "never" | "avoid" | "without" | "skip"
        )
    };
    let mut requested = false;
    let normalized = lower
        .replace(['’', '‘'], "'")
        .replace("b/w", "bw")
        .replace('&', " and ");
    for clause in normalized.split([',', '.', ';', '!', '?', '，', '。', '；', '！', '？', '\n'])
    {
        let words: Vec<_> = clause
            .split(|c: char| !c.is_ascii_alphanumeric() && c != '\'')
            .map(|word| word.trim_matches('\''))
            .filter(|word| !word.is_empty())
            .collect();
        for (i, word) in words.iter().enumerate() {
            let mono = matches!(
                *word,
                "grayscale" | "greyscale" | "monochrome" | "mono" | "bw"
            ) || matches!(
                &words[i..],
                ["black", "and", "white", ..]
                    | ["b", "and", "w", ..]
                    | ["gray" | "grey", "scale", ..]
            );
            let color = matches!(*word, "color" | "colour" | "colors" | "colours");
            if !mono && !color {
                continue;
            }
            // Limit the lookback to the current conversion, stopping at
            // unrelated verbs such as "sharpen" and at punctuation.
            let verb = words[..i]
                .iter()
                .enumerate()
                .rev()
                .take(7)
                .find(|(_, word)| !CONVERSION.contains(word));
            if mono {
                if verb.is_some_and(|(_, word)| negated(word)) {
                    return Some(false);
                }
                requested = true;
            } else if verb.is_some_and(|(index, word)| {
                matches!(
                    *word,
                    "keep" | "preserve" | "retain" | "maintain" | "leave" | "stay"
                ) && (index == 0 || !negated(words[index - 1]))
            }) {
                return Some(false);
            }
        }
    }
    requested.then_some(true)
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
                ',' | ';' | '，' | '、' | '；' | '。' | '：' | ':' | '(' | ')' | '（' | '）'
            )
    };

    // Treat a ratio like 3:4 as a unit so its digits cannot hide an adjacent size.
    let tokens: Vec<&str> = lower.split(split_delim).filter(|t| !t.is_empty()).collect();

    // Pattern 1: WxH / W×H / W*H within a single token ("1200x800", "512×512", "800*600", "缩放1200x800px").
    for token in &tokens {
        let trimmed = token.trim_end_matches("px");
        let cleaned = trimmed.trim_start_matches(|c: char| !c.is_ascii_digit());
        if let Some((a, b)) = cleaned
            .split_once('x')
            .or_else(|| cleaned.split_once('×'))
            .or_else(|| cleaned.split_once('*'))
            && let (Ok(w), Ok(h)) = (a.parse::<u32>(), b.parse::<u32>())
            && (16..=16_384).contains(&w)
            && (16..=16_384).contains(&h)
        {
            return Some((Some(w), Some(h), fit));
        }
    }

    // Pattern 1b: spaced W x H / W × H / W * H across three adjacent tokens ("1080 x 1440").
    for win in tokens.windows(3) {
        if matches!(win[1], "x" | "×" | "*") {
            let left = win[0]
                .trim_end_matches("px")
                .trim_start_matches(|c: char| !c.is_ascii_digit());
            let right = win[2].trim_end_matches("px");
            if let (Ok(w), Ok(h)) = (left.parse::<u32>(), right.parse::<u32>())
                && (16..=16_384).contains(&w)
                && (16..=16_384).contains(&h)
            {
                return Some((Some(w), Some(h), fit));
            }
        }
    }

    // Pattern 2: attached prefixes ("宽800", "宽度800px", "高600", "w800", "h600"), "<N>px",
    // or keyword followed by number ("宽 800", "height 600", "resize 1024").
    // Collect width and height separately so prompts like "宽800 高600" set both.
    let mut found_w: Option<u32> = None;
    let mut found_h: Option<u32> = None;
    let mut found_box: Option<u32> = None;

    for (idx, tok) in tokens.iter().enumerate() {
        let stripped_px = tok.strip_suffix("px");
        let candidate = stripped_px.unwrap_or(tok);

        // Attached prefix like "宽800", "宽度800", "高600", "高度600", "w800", "h600", "导出1200px".
        let digits_start = candidate
            .rfind(|c: char| !c.is_ascii_digit())
            .map(|i| i + candidate[i..].chars().next().map_or(1, char::len_utf8))
            .unwrap_or(0);
        let prefix = &candidate[..digits_start];
        let num_str = &candidate[digits_start..];

        if !num_str.is_empty()
            && let Ok(dim) = num_str.parse::<u32>()
            && (16..=16_384).contains(&dim)
        {
            if matches!(prefix, "宽" | "宽度" | "w" | "width")
                || prefix.ends_with("宽")
                || prefix.ends_with("宽度")
            {
                found_w = Some(dim);
                continue;
            }
            if matches!(prefix, "高" | "高度" | "h" | "height")
                || prefix.ends_with("高")
                || prefix.ends_with("高度")
            {
                found_h = Some(dim);
                continue;
            }
            if stripped_px.is_some() {
                let prev = idx.checked_sub(1).and_then(|i| tokens.get(i)).copied();
                if matches!(prev, Some("height" | "h" | "高" | "高度")) {
                    found_h = Some(dim);
                } else if matches!(prev, Some("width" | "w" | "宽" | "宽度")) {
                    found_w = Some(dim);
                } else {
                    found_box = Some(dim);
                }
                continue;
            }
            if matches!(prefix, "缩放" | "尺寸" | "导出" | "长边" | "边长") {
                found_box = Some(dim);
                continue;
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
                | "长边"
        ) {
            for lookahead in 1..=3 {
                if let Some(cand) = tokens.get(idx + lookahead)
                    && let Ok(dim) = cand.trim_end_matches("px").parse::<u32>()
                    && (16..=16_384).contains(&dim)
                {
                    if matches!(*tok, "width" | "宽" | "宽度") {
                        found_w = Some(dim);
                    } else if matches!(*tok, "height" | "高" | "高度") {
                        found_h = Some(dim);
                    } else {
                        found_box = Some(dim);
                    }
                    break;
                }
            }
        }
    }

    if found_w.is_some() || found_h.is_some() {
        return Some((found_w, found_h, fit));
    }
    if let Some(dim) = found_box {
        return Some((Some(dim), Some(dim), fit));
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
        .timeout(AI_TIMEOUT)
        .build()
        .map_err(|e| PixelPatchError::AiRequest(e.to_string()))?;

    let mut req = client.post(&endpoint).json(&body);
    if let Some(key) = &cfg.api_key {
        req = req.bearer_auth(key);
    }

    let resp = req
        .send()
        .await
        .map_err(|e| PixelPatchError::AiRequest(describe_send_error(&e, &endpoint)))?;

    if !resp.status().is_success() {
        return Err(PixelPatchError::AiRequest(format!(
            "HTTP {}",
            resp.status()
        )));
    }

    let parsed: ChatResponse = resp.json().await.map_err(|e| {
        PixelPatchError::AiRequest(if e.is_timeout() {
            format!("{endpoint} timed out after {}s", AI_TIMEOUT.as_secs())
        } else {
            format!("{endpoint} returned a response that is not OpenAI-compatible JSON ({e})")
        })
    })?;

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

const AI_TIMEOUT: Duration = Duration::from_secs(12);

fn describe_send_error(err: &reqwest::Error, endpoint: &str) -> String {
    if err.is_timeout() {
        format!("{endpoint} timed out after {}s", AI_TIMEOUT.as_secs())
    } else if err.is_connect() {
        format!("could not connect to {endpoint}")
    } else {
        format!("request to {endpoint} failed ({err})")
    }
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
