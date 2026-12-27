//! A reversible font choice for the managed client's legacy dialogs.
//! Never touch the external library, credentials, web UI or executables.
use crate::{Library, Result, fail, runtime::atomic_file, steam};
use sha2::{Digest, Sha256};
use std::{fs, os::unix::fs::OpenOptionsExt, path::PathBuf};

const STYLE: &str = "resource/styles/steam.styles";
const SYSTEM_FONT: &str = "/System/Library/Fonts/Supplemental/Arial Unicode.ttf";
const ORIGINAL: &str = "2414ec8b97c2bb0c336d13411dcc63fb4fb2a661eef74594878c24d50173e549";
const UNICODE: &str = "fb69ad2d2b50ecaf914a7967239349d0b1ebb467d0796bb52eeb21ccb366c181";
const BASE: &str = r#"basefont="Arial""#;
const CJK: &str = r#"basefont="Arial Unicode MS""#;

fn identify(text: &str) -> Option<bool> {
    match format!("{:x}", Sha256::digest(text.as_bytes())).as_str() {
        ORIGINAL => Some(false),
        UNICODE => Some(true),
        _ => None,
    }
}

#[derive(Clone, Copy, Eq, PartialEq)]
pub(crate) enum DialogFont {
    Original,
    Chinese,
}
fn change(text: &str, font: DialogFont) -> Option<String> {
    let (from, to) = match font {
        DialogFont::Chinese => (BASE, CJK),
        DialogFont::Original => (CJK, BASE),
    };
    if text.matches(from).count() != 1 || text.contains(to) {
        return None;
    }
    Some(text.replacen(from, to, 1))
}

impl Library {
    fn legacy_style(&self) -> Result<(PathBuf, String)> {
        let root = self.engine.root.canonicalize()?;
        let path = root.join("Bottles/steam").join(steam::STEAM).join(STYLE);
        if path.canonicalize()? != path {
            return fail("样式路径包含链接，未修改。");
        }
        let meta = path.symlink_metadata()?;
        if !meta.is_file() || meta.len() > 1024 * 1024 {
            return fail("未识别客户端样式。");
        }
        let text = fs::read_to_string(&path)?;
        Ok((path, text))
    }

    pub(crate) fn steam_font(&self) -> Option<bool> {
        let (_, style) = self.legacy_style().ok()?;
        let enabled = identify(&style)?;
        (enabled || std::path::Path::new(SYSTEM_FONT).is_file()).then_some(enabled)
    }

    pub(crate) fn set_steam_font(&self, font: DialogFont) -> Result<()> {
        let enabled = font == DialogFont::Chinese;
        let lock = fs::File::options()
            .create(true)
            .truncate(false)
            .write(true)
            .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK)
            .open(self.engine.root.join("steam.init.lock"))?;
        lock.try_lock().map_err(|_| "Steam 环境正在使用中。")?;
        if self.engine.active("steam")? {
            return fail("请先退出此环境里的 Windows 程序。");
        }
        if enabled && !std::path::Path::new(SYSTEM_FONT).is_file() {
            return fail("本机未找到 Arial Unicode MS，已保留原字体。");
        }
        let (path, text) = self.legacy_style()?;
        let current = identify(&text).ok_or("客户端样式已更新或自定义，已保留原文件。")?;
        if current == enabled {
            return Ok(());
        }
        let updated = change(&text, font)
            .filter(|v| identify(v) == Some(enabled))
            .ok_or("样式校验失败，已保留原文件。")?;
        if self.engine.active("steam")? || self.legacy_style()?.1 != text {
            return fail("客户端状态已变化，请退出后重试。");
        }
        atomic_file(&path, updated.as_bytes())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_one_declaration_changes_and_is_byte_reversible() -> Result<()> {
        let original = format!("styles\r\n    {BASE}\r\n    other=unchanged\r\n");
        let cjk = change(&original, DialogFont::Chinese).ok_or("conversion")?;
        assert_eq!(
            cjk,
            format!("styles\r\n    {CJK}\r\n    other=unchanged\r\n")
        );
        assert_eq!(change(&cjk, DialogFont::Original).as_ref(), Some(&original));
        assert_eq!(identify(&original), None); // unknown version cannot be published
        assert!(change(&original.repeat(2), DialogFont::Chinese).is_none());
        assert!(change(&format!("{BASE}\n{CJK}"), DialogFont::Chinese).is_none());
        assert!(change("", DialogFont::Original).is_none());
        Ok(())
    }
}
