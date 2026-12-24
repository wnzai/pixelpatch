use thiserror::Error;

pub type Result<T> = std::result::Result<T, PixelPatchError>;

#[derive(Debug, Error)]
pub enum PixelPatchError {
    #[error("I/O error: {0}")]
    Io(#[from] std::io::Error),

    #[error("image decode/encode error: {0}")]
    Image(#[from] image::ImageError),

    #[error("JSON error: {0}")]
    Json(#[from] serde_json::Error),

    #[error("invalid recipe: {0}")]
    InvalidRecipe(String),

    #[error("invalid parameter `{name}`: {reason}")]
    InvalidParameter { name: &'static str, reason: String },

    #[error(
        "invalid crop rectangle ({x}, {y}, {width}x{height}) for {img_width}x{img_height} image"
    )]
    InvalidCrop {
        x: u32,
        y: u32,
        width: u32,
        height: u32,
        img_width: u32,
        img_height: u32,
    },

    #[error("invalid resize target: {0}")]
    InvalidResize(String),

    #[error("unsupported image format `{0}` (supported encode formats: png, jpeg, webp)")]
    UnsupportedFormat(String),

    #[error("batch configuration error: {0}")]
    BatchConflict(String),

    #[error("AI endpoint error: {0}")]
    AiRequest(String),
}
