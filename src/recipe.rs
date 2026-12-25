use serde::{Deserialize, Serialize};

use crate::error::{PixelPatchError, Result};

fn default_version() -> u32 {
    1
}

fn default_true() -> bool {
    true
}

fn default_sharpen_radius() -> f32 {
    1.2
}

fn default_clip_percent() -> f32 {
    1.0
}

fn default_pad_percent() -> f32 {
    8.0
}

fn default_white_rgba() -> [u8; 4] {
    [255, 255, 255, 255]
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum ResizeFit {
    #[default]
    Contain,
    Cover,
    Exact,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "op", rename_all = "snake_case", deny_unknown_fields)]
pub enum Operation {
    /// Exposure adjustment in photographic stops (-4.0 to +4.0).
    Exposure { stops: f32 },
    /// Additive brightness shift (-1.0 to +1.0).
    Brightness { delta: f32 },
    /// Contrast adjustment around neutral midpoint (-1.0 to +1.0).
    Contrast { amount: f32 },
    /// Saturation multiplier offset (-1.0 = grayscale, 0.0 = unchanged, +2.0 = 3x).
    Saturation { amount: f32 },
    /// Color temperature shift (-1.0 = cool, +1.0 = warm).
    Temperature { shift: f32 },
    /// Unsharp mask sharpening (amount 0.0..=3.0, radius 0.5..=5.0).
    Sharpen {
        amount: f32,
        #[serde(default = "default_sharpen_radius")]
        radius: f32,
    },
    /// Convert RGB to Rec. 709 grayscale while preserving alpha.
    Grayscale {},
    /// Histogram percentile stretch (clip_percent 0.0..=10.0).
    AutoLevel {
        #[serde(default = "default_clip_percent")]
        clip_percent: f32,
    },
    /// Resize to width and/or height using the chosen fit strategy.
    Resize {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        width: Option<u32>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        height: Option<u32>,
        #[serde(default)]
        fit: ResizeFit,
    },
    /// Exact pixel crop rectangle.
    Crop {
        x: u32,
        y: u32,
        width: u32,
        height: u32,
    },
    /// Aspect-ratio centered crop (e.g. 1:1, 16:9, 4:5).
    CenterCrop { aspect_w: u32, aspect_h: u32 },
    /// Fit image inside a centered square canvas with padding (e.g. marketplace white square).
    PadSquare {
        size: u32,
        #[serde(default = "default_pad_percent")]
        padding_percent: f32,
        #[serde(default = "default_white_rgba")]
        background: [u8; 4],
    },
}

impl Operation {
    pub fn kind(&self) -> &'static str {
        match self {
            Self::Exposure { .. } => "exposure",
            Self::Brightness { .. } => "brightness",
            Self::Contrast { .. } => "contrast",
            Self::Saturation { .. } => "saturation",
            Self::Temperature { .. } => "temperature",
            Self::Sharpen { .. } => "sharpen",
            Self::Grayscale {} => "grayscale",
            Self::AutoLevel { .. } => "auto_level",
            Self::Resize { .. } => "resize",
            Self::Crop { .. } => "crop",
            Self::CenterCrop { .. } => "center_crop",
            Self::PadSquare { .. } => "pad_square",
        }
    }

    pub fn validate(&self) -> Result<()> {
        match *self {
            Self::Exposure { stops } => check_range("exposure.stops", stops, -4.0, 4.0),
            Self::Brightness { delta } => check_range("brightness.delta", delta, -1.0, 1.0),
            Self::Contrast { amount } => check_range("contrast.amount", amount, -1.0, 1.0),
            Self::Saturation { amount } => check_range("saturation.amount", amount, -1.0, 2.0),
            Self::Temperature { shift } => check_range("temperature.shift", shift, -1.0, 1.0),
            Self::Sharpen { amount, radius } => {
                check_range("sharpen.amount", amount, 0.0, 3.0)?;
                check_range("sharpen.radius", radius, 0.5, 5.0)
            }
            Self::Grayscale {} => Ok(()),
            Self::AutoLevel { clip_percent } => {
                check_range("auto_level.clip_percent", clip_percent, 0.0, 10.0)
            }
            Self::Resize { width, height, .. } => {
                if width.is_none() && height.is_none() {
                    return Err(PixelPatchError::InvalidResize(
                        "resize requires at least width or height".into(),
                    ));
                }
                if matches!(width, Some(0)) || matches!(height, Some(0)) {
                    return Err(PixelPatchError::InvalidResize(
                        "resize dimensions must be greater than zero".into(),
                    ));
                }
                if width.is_some_and(|w| w > 16_384) || height.is_some_and(|h| h > 16_384) {
                    return Err(PixelPatchError::InvalidResize(
                        "resize dimensions cannot exceed 16384px".into(),
                    ));
                }
                Ok(())
            }
            Self::Crop { width, height, .. } => {
                if width == 0 || height == 0 {
                    return Err(PixelPatchError::InvalidParameter {
                        name: "crop",
                        reason: "width and height must be greater than zero".into(),
                    });
                }
                Ok(())
            }
            Self::CenterCrop { aspect_w, aspect_h } => {
                if aspect_w == 0 || aspect_h == 0 {
                    return Err(PixelPatchError::InvalidParameter {
                        name: "center_crop",
                        reason: "aspect_w and aspect_h must be greater than zero".into(),
                    });
                }
                Ok(())
            }
            Self::PadSquare {
                size,
                padding_percent,
                ..
            } => {
                if !(32..=16_384).contains(&size) {
                    return Err(PixelPatchError::InvalidParameter {
                        name: "pad_square.size",
                        reason: format!("expected size in [32, 16384], got {size}"),
                    });
                }
                check_range("pad_square.padding_percent", padding_percent, 0.0, 35.0)
            }
        }
    }
}

fn check_range(name: &'static str, value: f32, min: f32, max: f32) -> Result<()> {
    if !value.is_finite() || value < min || value > max {
        return Err(PixelPatchError::InvalidParameter {
            name,
            reason: format!("expected finite value in [{min}, {max}], got {value}"),
        });
    }
    Ok(())
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Recipe {
    #[serde(default = "default_version")]
    pub version: u32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    #[serde(default = "default_true")]
    pub strip_metadata: bool,
    #[serde(default)]
    pub operations: Vec<Operation>,
}

impl Default for Recipe {
    fn default() -> Self {
        Self {
            version: 1,
            name: None,
            description: None,
            strip_metadata: true,
            operations: Vec::new(),
        }
    }
}

impl Recipe {
    pub fn new(name: impl Into<String>, operations: Vec<Operation>) -> Self {
        Self {
            version: 1,
            name: Some(name.into()),
            description: None,
            strip_metadata: true,
            operations,
        }
    }

    pub fn from_json_str(raw: &str) -> Result<Self> {
        // serde accepts a JSON array as a positional struct, which would turn
        // `[]` into an empty recipe; a recipe file must be an object.
        if !raw.trim_start().starts_with('{') {
            return Err(PixelPatchError::InvalidRecipe(
                "recipe must be a JSON object such as {\"version\": 1, \"operations\": [...]}"
                    .into(),
            ));
        }
        let recipe: Self = serde_json::from_str(raw)?;
        recipe.validate()?;
        Ok(recipe)
    }

    pub fn to_json_pretty(&self) -> Result<String> {
        Ok(serde_json::to_string_pretty(self)?)
    }

    pub fn validate(&self) -> Result<()> {
        if self.version != 1 {
            return Err(PixelPatchError::InvalidRecipe(format!(
                "unsupported recipe version {}; expected 1",
                self.version
            )));
        }
        if self.operations.len() > 64 {
            return Err(PixelPatchError::InvalidRecipe(
                "recipe cannot contain more than 64 operations".into(),
            ));
        }
        for op in &self.operations {
            op.validate()?;
        }
        Ok(())
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Preset {
    pub id: String,
    pub label: String,
    pub summary: String,
    pub category: String,
    pub recipe: Recipe,
}

pub fn builtin_presets() -> Vec<Preset> {
    vec![
        Preset {
            id: "clean-product".into(),
            label: "Clean Product Photo".into(),
            summary: "Balanced auto-levels, subtle lift, crisp micro-contrast, and metadata strip."
                .into(),
            category: "Studio".into(),
            recipe: Recipe {
                version: 1,
                name: Some("Clean Product Photo".into()),
                description: Some(
                    "Studio-ready tonal normalization with gentle exposure lift and edge crispness."
                        .into(),
                ),
                strip_metadata: true,
                operations: vec![
                    Operation::AutoLevel { clip_percent: 1.0 },
                    Operation::Exposure { stops: 0.16 },
                    Operation::Contrast { amount: 0.10 },
                    Operation::Saturation { amount: 0.05 },
                    Operation::Sharpen {
                        amount: 0.45,
                        radius: 1.1,
                    },
                ],
            },
        },
        Preset {
            id: "social-avatar".into(),
            label: "Social Avatar 1:1".into(),
            summary: "Square 512x512 center crop with clean contrast and subtle clarity.".into(),
            category: "Delivery".into(),
            recipe: Recipe {
                version: 1,
                name: Some("Social Avatar 1:1".into()),
                description: Some(
                    "Deterministic 512px square avatar with tonal polish and stripped metadata."
                        .into(),
                ),
                strip_metadata: true,
                operations: vec![
                    Operation::CenterCrop {
                        aspect_w: 1,
                        aspect_h: 1,
                    },
                    Operation::Resize {
                        width: Some(512),
                        height: Some(512),
                        fit: ResizeFit::Cover,
                    },
                    Operation::AutoLevel { clip_percent: 0.8 },
                    Operation::Contrast { amount: 0.08 },
                    Operation::Sharpen {
                        amount: 0.35,
                        radius: 1.0,
                    },
                ],
            },
        },
        Preset {
            id: "marketplace-square".into(),
            label: "Marketplace Square 1:1".into(),
            summary: "1080x1080 crisp white padded catalog frame without cropping product edges."
                .into(),
            category: "Studio".into(),
            recipe: Recipe {
                version: 1,
                name: Some("Marketplace Square 1:1".into()),
                description: Some(
                    "E-commerce catalog square: auto-level, subtle lift, crisp detail, and 8% white padding."
                        .into(),
                ),
                strip_metadata: true,
                operations: vec![
                    Operation::AutoLevel { clip_percent: 1.0 },
                    Operation::Exposure { stops: 0.14 },
                    Operation::Contrast { amount: 0.10 },
                    Operation::Sharpen {
                        amount: 0.45,
                        radius: 1.0,
                    },
                    Operation::PadSquare {
                        size: 1080,
                        padding_percent: 8.0,
                        background: [255, 255, 255, 255],
                    },
                ],
            },
        },
        Preset {
            id: "document-scan".into(),
            label: "Document Scan Clean".into(),
            summary: "High-legibility monochrome scan cleanup: whiten paper, deepen ink, sharpen text."
                .into(),
            category: "Utility".into(),
            recipe: Recipe {
                version: 1,
                name: Some("Document Scan Clean".into()),
                description: Some(
                    "Turns phone photos of receipts, contracts, or whiteboard notes into crisp monochrome scans."
                        .into(),
                ),
                strip_metadata: true,
                operations: vec![
                    Operation::AutoLevel { clip_percent: 2.5 },
                    Operation::Grayscale {},
                    Operation::Exposure { stops: 0.18 },
                    Operation::Contrast { amount: 0.36 },
                    Operation::Sharpen {
                        amount: 0.55,
                        radius: 1.0,
                    },
                ],
            },
        },
        Preset {
            id: "brighten-lift".into(),
            label: "Brighten & Recover".into(),
            summary: "Recovers underexposed captures without washing out midtones.".into(),
            category: "Repair".into(),
            recipe: Recipe {
                version: 1,
                name: Some("Brighten & Recover".into()),
                description: Some("Lifts dark photos while keeping color natural.".into()),
                strip_metadata: true,
                operations: vec![
                    Operation::Exposure { stops: 0.55 },
                    Operation::Brightness { delta: 0.03 },
                    Operation::Contrast { amount: 0.08 },
                    Operation::Saturation { amount: 0.06 },
                ],
            },
        },
        Preset {
            id: "editorial-mono".into(),
            label: "Editorial Monochrome".into(),
            summary: "Rec. 709 black-and-white with decisive contrast and fine detail.".into(),
            category: "Tone".into(),
            recipe: Recipe {
                version: 1,
                name: Some("Editorial Monochrome".into()),
                description: Some("High-clarity monochrome pass.".into()),
                strip_metadata: true,
                operations: vec![
                    Operation::AutoLevel { clip_percent: 1.2 },
                    Operation::Grayscale {},
                    Operation::Contrast { amount: 0.22 },
                    Operation::Sharpen {
                        amount: 0.40,
                        radius: 1.1,
                    },
                ],
            },
        },
        Preset {
            id: "warm-editorial".into(),
            label: "Warm Editorial".into(),
            summary: "Gentle amber warmth, soft contrast, and subtle saturation.".into(),
            category: "Tone".into(),
            recipe: Recipe {
                version: 1,
                name: Some("Warm Editorial".into()),
                description: Some("Subtle warm color grade for portraits and interiors.".into()),
                strip_metadata: true,
                operations: vec![
                    Operation::Temperature { shift: 0.22 },
                    Operation::Contrast { amount: 0.10 },
                    Operation::Saturation { amount: 0.08 },
                    Operation::Sharpen {
                        amount: 0.25,
                        radius: 1.0,
                    },
                ],
            },
        },
        Preset {
            id: "cool-studio".into(),
            label: "Cool Crisp Studio".into(),
            summary: "Neutral-cool hardware aesthetic with auto-levels and sharp edges.".into(),
            category: "Studio".into(),
            recipe: Recipe {
                version: 1,
                name: Some("Cool Crisp Studio".into()),
                description: Some("Clean cool-neutral look for tech hardware and UI captures.".into()),
                strip_metadata: true,
                operations: vec![
                    Operation::AutoLevel { clip_percent: 0.8 },
                    Operation::Temperature { shift: -0.18 },
                    Operation::Contrast { amount: 0.14 },
                    Operation::Sharpen {
                        amount: 0.50,
                        radius: 1.0,
                    },
                ],
            },
        },
        Preset {
            id: "web-optimize".into(),
            label: "Web 1600px Fit".into(),
            summary:
                "Scales longest edge to 1600px (aspect-preserving) with light post-resize sharpening."
                    .into(),
            category: "Delivery".into(),
            recipe: Recipe {
                version: 1,
                name: Some("Web 1600px Fit".into()),
                description: Some(
                    "Scales the longest edge to 1600px (including smaller sources) with light sharpening for web publishing."
                        .into(),
                ),
                strip_metadata: true,
                operations: vec![
                    Operation::Resize {
                        width: Some(1600),
                        height: Some(1600),
                        fit: ResizeFit::Contain,
                    },
                    Operation::Sharpen {
                        amount: 0.22,
                        radius: 0.9,
                    },
                ],
            },
        },
        Preset {
            id: "privacy-strip".into(),
            label: "Privacy Strip Only".into(),
            summary: "Re-encodes pixels with EXIF, GPS, and text metadata removed.".into(),
            category: "Privacy".into(),
            recipe: Recipe {
                version: 1,
                name: Some("Privacy Strip Only".into()),
                description: Some("No pixel adjustments; clean container re-encode.".into()),
                strip_metadata: true,
                operations: vec![],
            },
        },
    ]
}

pub fn find_preset(id_or_name: &str) -> Option<Preset> {
    let needle = id_or_name.trim().to_ascii_lowercase();
    builtin_presets()
        .into_iter()
        .find(|p| p.id.eq_ignore_ascii_case(&needle) || p.label.to_ascii_lowercase() == needle)
}
