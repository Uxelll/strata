//! Embedded symbolic icons and application assets for the GPUI presentation layer.
use gpui::{AssetSource, Result, SharedString};
use std::borrow::Cow;

pub struct StrataAssets;

impl AssetSource for StrataAssets {
    fn load(&self, path: &str) -> Result<Option<Cow<'static, [u8]>>> {
        let bytes: Option<&'static [u8]> = match path {
            "icons/activity.svg" => Some(include_bytes!("../../assets/icons/activity.svg").as_slice()),
            "icons/alert.svg" => Some(include_bytes!("../../assets/icons/alert.svg").as_slice()),
            "icons/apps.svg" => Some(include_bytes!("../../assets/icons/apps.svg").as_slice()),
            "icons/archive.svg" => Some(include_bytes!("../../assets/icons/archive.svg").as_slice()),
            "icons/arrow-right.svg" => Some(include_bytes!("../../assets/icons/arrow-right.svg").as_slice()),
            "icons/back.svg" => Some(include_bytes!("../../assets/icons/back.svg").as_slice()),
            "icons/check.svg" => Some(include_bytes!("../../assets/icons/check.svg").as_slice()),
            "icons/check-circle.svg" => Some(include_bytes!("../../assets/icons/check-circle.svg").as_slice()),
            "icons/chevron-down.svg" => Some(include_bytes!("../../assets/icons/chevron-down.svg").as_slice()),
            "icons/chevron-right.svg" => Some(include_bytes!("../../assets/icons/chevron-right.svg").as_slice()),
            "icons/chevron-up.svg" => Some(include_bytes!("../../assets/icons/chevron-up.svg").as_slice()),
            "icons/clock.svg" => Some(include_bytes!("../../assets/icons/clock.svg").as_slice()),
            "icons/cpu.svg" => Some(include_bytes!("../../assets/icons/cpu.svg").as_slice()),
            "icons/disk.svg" => Some(include_bytes!("../../assets/icons/disk.svg").as_slice()),
            "icons/download.svg" => Some(include_bytes!("../../assets/icons/download.svg").as_slice()),
            "icons/file.svg" => Some(include_bytes!("../../assets/icons/file.svg").as_slice()),
            "icons/folder.svg" => Some(include_bytes!("../../assets/icons/folder.svg").as_slice()),
            "icons/globe.svg" => Some(include_bytes!("../../assets/icons/globe.svg").as_slice()),
            "icons/health.svg" => Some(include_bytes!("../../assets/icons/health.svg").as_slice()),
            "icons/history.svg" => Some(include_bytes!("../../assets/icons/history.svg").as_slice()),
            "icons/home.svg" => Some(include_bytes!("../../assets/icons/home.svg").as_slice()),
            "icons/info.svg" => Some(include_bytes!("../../assets/icons/info.svg").as_slice()),
            "icons/key.svg" => Some(include_bytes!("../../assets/icons/key.svg").as_slice()),
            "icons/lock.svg" => Some(include_bytes!("../../assets/icons/lock.svg").as_slice()),
            "icons/media.svg" => Some(include_bytes!("../../assets/icons/media.svg").as_slice()),
            "icons/menu.svg" => Some(include_bytes!("../../assets/icons/menu.svg").as_slice()),
            "icons/monitor.svg" => Some(include_bytes!("../../assets/icons/monitor.svg").as_slice()),
            "icons/more.svg" => Some(include_bytes!("../../assets/icons/more.svg").as_slice()),
            "icons/package.svg" => Some(include_bytes!("../../assets/icons/package.svg").as_slice()),
            "icons/palette.svg" => Some(include_bytes!("../../assets/icons/palette.svg").as_slice()),
            "icons/plus.svg" => Some(include_bytes!("../../assets/icons/plus.svg").as_slice()),
            "icons/power.svg" => Some(include_bytes!("../../assets/icons/power.svg").as_slice()),
            "icons/refresh.svg" => Some(include_bytes!("../../assets/icons/refresh.svg").as_slice()),
            "icons/search.svg" => Some(include_bytes!("../../assets/icons/search.svg").as_slice()),
            "icons/settings.svg" => Some(include_bytes!("../../assets/icons/settings.svg").as_slice()),
            "icons/shield.svg" => Some(include_bytes!("../../assets/icons/shield.svg").as_slice()),
            "icons/sliders.svg" => Some(include_bytes!("../../assets/icons/sliders.svg").as_slice()),
            "icons/store.svg" => Some(include_bytes!("../../assets/icons/store.svg").as_slice()),
            "icons/terminal.svg" => Some(include_bytes!("../../assets/icons/terminal.svg").as_slice()),
            "icons/trash.svg" => Some(include_bytes!("../../assets/icons/trash.svg").as_slice()),
            "icons/updates.svg" => Some(include_bytes!("../../assets/icons/updates.svg").as_slice()),
            "icons/user.svg" => Some(include_bytes!("../../assets/icons/user.svg").as_slice()),
            "icons/x.svg" => Some(include_bytes!("../../assets/icons/x.svg").as_slice()),
            _ => None,
        };
        Ok(bytes.map(Cow::Borrowed))
    }

    fn list(&self, path: &str) -> Result<Vec<SharedString>> {
        if path == "icons" {
            Ok(vec![
                SharedString::from("activity.svg"),
                SharedString::from("alert.svg"),
                SharedString::from("apps.svg"),
                SharedString::from("archive.svg"),
                SharedString::from("arrow-right.svg"),
                SharedString::from("back.svg"),
                SharedString::from("check.svg"),
                SharedString::from("check-circle.svg"),
                SharedString::from("chevron-down.svg"),
                SharedString::from("chevron-right.svg"),
                SharedString::from("chevron-up.svg"),
                SharedString::from("clock.svg"),
                SharedString::from("cpu.svg"),
                SharedString::from("disk.svg"),
                SharedString::from("download.svg"),
                SharedString::from("file.svg"),
                SharedString::from("folder.svg"),
                SharedString::from("globe.svg"),
                SharedString::from("health.svg"),
                SharedString::from("history.svg"),
                SharedString::from("home.svg"),
                SharedString::from("info.svg"),
                SharedString::from("key.svg"),
                SharedString::from("lock.svg"),
                SharedString::from("media.svg"),
                SharedString::from("menu.svg"),
                SharedString::from("monitor.svg"),
                SharedString::from("more.svg"),
                SharedString::from("package.svg"),
                SharedString::from("palette.svg"),
                SharedString::from("plus.svg"),
                SharedString::from("power.svg"),
                SharedString::from("refresh.svg"),
                SharedString::from("search.svg"),
                SharedString::from("settings.svg"),
                SharedString::from("shield.svg"),
                SharedString::from("sliders.svg"),
                SharedString::from("store.svg"),
                SharedString::from("terminal.svg"),
                SharedString::from("trash.svg"),
                SharedString::from("updates.svg"),
                SharedString::from("user.svg"),
                SharedString::from("x.svg"),
            ])
        } else {
            Ok(Vec::new())
        }
    }
}
