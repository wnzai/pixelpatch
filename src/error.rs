use thiserror::Error;

pub type Result<T> = std::result::Result<T, PixelPatchError>;

#[derive(Debug, Error)]
pub enum PixelPatchError {
    // These wrappers include the inner message in their Display text, so they
    // must not also expose it as `source()`; otherwise `{err:#}` in the CLI
    // prints it twice ("JSON error: X: X").
    #[error("I/O error: {0}")]
    Io(std::io::Error),

    #[error("failed to {action} `{path}`: {cause}")]
    PathIo {
        action: &'static str,
        path: String,
        cause: std::io::Error,
    },

    #[error("image decode/encode error: {0}")]
    Image(image::ImageError),

    #[error("JSON error: {0}")]
    Json(serde_json::Error),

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

    #[error("audit error: {0}")]
    Audit(String),

    #[error("AI endpoint error: {0}")]
    AiRequest(String),
}

impl From<std::io::Error> for PixelPatchError {
    fn from(err: std::io::Error) -> Self {
        Self::Io(err)
    }
}

impl From<image::ImageError> for PixelPatchError {
    fn from(err: image::ImageError) -> Self {
        Self::Image(err)
    }
}

impl From<serde_json::Error> for PixelPatchError {
    fn from(err: serde_json::Error) -> Self {
        Self::Json(err)
    }
}

impl PixelPatchError {
    pub fn path_io(action: &'static str, path: &std::path::Path, cause: std::io::Error) -> Self {
        Self::PathIo {
            action,
            path: path.display().to_string(),
            cause,
        }
    }
}
