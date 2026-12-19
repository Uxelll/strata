//! The pinned catalog supplies presentation data only. Nix supplies the install target.
use gpui::{Image, ImageFormat};
use serde::Deserialize;
use std::io::Cursor;
use std::path::Path;
use std::process::Command;
use std::sync::Arc;

#[derive(Default, Deserialize)]
pub(super) struct Component {
    pub name: String,
    pub summary: String,
    pub description: String,
    pub screenshots: Vec<String>,
    #[serde(skip)]
    pub icon: Option<Arc<Image>>,
}

pub(super) fn lookup(attr: &str) -> Option<Component> {
    if !crate::schema::is_valid_pkg_attr(attr) {
        return None;
    }
    let dir = Path::new(env!("STRATA_APPSTREAM"));
    let bytes = std::fs::read(dir.join(format!("{attr}.json"))).ok()?;
    let mut component: Component = serde_json::from_slice(&bytes).ok()?;
    component.icon = std::fs::read(dir.join(format!("{attr}.png")))
        .ok()
        .map(|bytes| Arc::new(Image::from_bytes(ImageFormat::Png, bytes)));
    Some(component)
}

// Decode on a worker with size limits before passing remote bytes to the renderer.
fn screenshot(bytes: Vec<u8>) -> Option<Arc<Image>> {
    let mut reader = image::ImageReader::new(Cursor::new(bytes))
        .with_guessed_format()
        .ok()?;
    if !matches!(
        reader.format()?,
        image::ImageFormat::Png | image::ImageFormat::Jpeg | image::ImageFormat::WebP
    ) {
        return None;
    }
    let mut limits = image::Limits::default();
    limits.max_image_width = Some(5120);
    limits.max_image_height = Some(5120);
    limits.max_alloc = Some(96 * 1024 * 1024);
    reader.limits(limits);
    let frame = reader.decode().ok()?.thumbnail(1000, 700);
    let mut encoded = Cursor::new(Vec::new());
    frame.write_to(&mut encoded, image::ImageFormat::Png).ok()?;
    Some(Arc::new(Image::from_bytes(
        ImageFormat::Png,
        encoded.into_inner(),
    )))
}

pub(super) fn download(url: &str) -> Option<Arc<Image>> {
    // Only URLs from the fixed-output catalog, no redirects or user curl config.
    if !url.starts_with("https://") {
        return None;
    }
    let output = Command::new(env!("STRATA_CURL"))
        .args([
            "-q",
            "--fail",
            "--silent",
            "--globoff",
            "--proto",
            "=https",
            "--max-time",
            "8",
            "--max-filesize",
            "8388608",
            "--",
            url,
        ])
        .output()
        .ok()?;
    if !output.status.success() {
        return None;
    }
    screenshot(output.stdout)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn exact_nix_names_and_scopes_only() {
        let gimp = lookup("gimp").unwrap();
        assert!(gimp.name.contains("Image Manipulation"));
        assert!(!gimp.description.is_empty());
        assert!(gimp.icon.is_some());
        assert!(gimp
            .screenshots
            .iter()
            .any(|url| url.starts_with("https://")));
        assert_eq!(lookup("kdePackages.kate").unwrap().name, "Kate");
        assert!(lookup("python3Packages.gimp").is_none());
        assert!(lookup("../gimp").is_none());
    }

    #[test]
    fn screenshot_formats_and_rejection() {
        assert!(screenshot(include_bytes!("../../assets/software/krita0.png").to_vec()).is_some());
        assert!(screenshot(b"<html>not an image</html>".to_vec()).is_none());
        assert!(download("file:///etc/hosts").is_none());
    }
}
