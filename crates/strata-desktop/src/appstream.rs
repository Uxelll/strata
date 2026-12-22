use serde::Deserialize;
use std::io::Cursor;
use std::path::Path;
use std::process::Command;

#[derive(Default, Deserialize)]
pub struct Component {
    pub name: String,
    pub summary: String,
    pub description: String,
    pub screenshots: Vec<String>,
    #[serde(skip)]
    pub icon_png: Option<Vec<u8>>,
}

pub fn lookup(attr: &str) -> Option<Component> {
    if !crate::schema::is_valid_pkg_attr(attr) {
        return None;
    }
    let dir = Path::new(env!("STRATA_APPSTREAM"));
    let bytes = std::fs::read(dir.join(format!("{attr}.json"))).ok()?;
    let mut component: Component = serde_json::from_slice(&bytes).ok()?;
    component.icon_png = std::fs::read(dir.join(format!("{attr}.png"))).ok();
    Some(component)
}

fn decode_screenshot_png(bytes: Vec<u8>) -> Option<Vec<u8>> {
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
    Some(encoded.into_inner())
}

pub fn download_png(url: &str) -> Option<Vec<u8>> {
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
    decode_screenshot_png(output.stdout)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn exact_nix_names_and_scopes_only() {
        let gimp = lookup("gimp").unwrap();
        assert!(gimp.name.contains("Image Manipulation"));
        assert!(!gimp.description.is_empty());
        assert!(gimp.icon_png.is_some());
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
        assert!(
            decode_screenshot_png(include_bytes!("../assets/software/krita0.png").to_vec())
                .is_some()
        );
        assert!(decode_screenshot_png(b"<html>not an image</html>".to_vec()).is_none());
        assert!(download_png("file:///etc/hosts").is_none());
    }
}
