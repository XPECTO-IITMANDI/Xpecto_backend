use std::path::Path;

use tracing::{error, info};

use crate::config::Config;
use crate::errors::{AppError, AppResult};

const MAX_BYTES: u64 = 5 * 1024 * 1024;

/// The extension for a supported image, judged by its contents. The name and type sent by the
/// browser are not trusted: the extension decides how the file is served back, so an HTML page
/// uploaded as "proof.html" would otherwise run on our own domain.
fn image_extension(bytes: &[u8]) -> Option<&'static str> {
    if bytes.starts_with(b"\x89PNG\r\n\x1a\n") {
        Some("png")
    } else if bytes.starts_with(&[0xFF, 0xD8, 0xFF]) {
        Some("jpg")
    } else if bytes.starts_with(b"RIFF") && bytes.get(8..12) == Some(b"WEBP".as_slice()) {
        Some("webp")
    } else {
        None
    }
}

pub struct UploadService {
    pub upload_dir: String,
    pub base_url: String,
}

impl UploadService {
    pub fn new(config: &Config) -> Self {
        Self {
            upload_dir: config.upload_dir.clone(),
            base_url: config.cors_origin.clone(),
        }
    }

    pub async fn save_uploaded_file(
        &self,
        bytes: &[u8],
    ) -> AppResult<String> {
        let ext = image_extension(bytes)
            .ok_or_else(|| AppError::Validation("Only PNG, JPG or WEBP images are allowed.".into()))?;
        if bytes.len() as u64 > MAX_BYTES {
            return Err(AppError::TooLarge(
                "Screenshot is too large. Use an image under 5 MB.".into(),
            ));
        }

        std::fs::create_dir_all(&self.upload_dir).map_err(|e| {
            error!("failed to create upload dir: {}", e);
            AppError::Internal("upload directory unavailable".into())
        })?;

        let filename = format!("{}.{}", uuid::Uuid::new_v4(), ext);
        let path = Path::new(&self.upload_dir).join(&filename);
        std::fs::write(&path, bytes).map_err(|e| {
            error!("failed to write upload: {}", e);
            AppError::Internal("failed to save upload".into())
        })?;

        info!("saved upload: {}", path.display());
        Ok(format!("/uploads/{}", filename))
    }
}

#[cfg(test)]
mod tests {
    use super::image_extension;

    #[test]
    fn images_are_recognised_by_content() {
        assert_eq!(image_extension(b"\x89PNG\r\n\x1a\n...."), Some("png"));
        assert_eq!(image_extension(&[0xFF, 0xD8, 0xFF, 0xE0]), Some("jpg"));
        assert_eq!(image_extension(b"RIFF\x10\0\0\0WEBPVP8 "), Some("webp"));
        assert_eq!(image_extension(b"RIFF\x10\0\0\0WAVEfmt "), None);
        assert_eq!(image_extension(b"<html><script>alert(1)</script>"), None);
        assert_eq!(image_extension(b""), None);
    }
}
