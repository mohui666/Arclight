//! Optional engine download for Macs without a matching local installation.
//! The compressed archive is version and digest pinned before extraction.
use crate::{Result, fail, runtime::Runtime, stamp};
use sha2::{Digest, Sha256};
use std::{
    fs::{self, File},
    io::{ErrorKind, Read},
    path::Path,
    process::{Command, Stdio},
    thread,
    time::Duration,
};

const URL: &str = "https://github.com/frankea/Whisky/releases/download/v4.8.6/Libraries.tar.gz";
const SHA256: &str = "60c0c393aa40cb697877676e6289efd4b55e032ad0778c2cd313865f6b5fad56";
const SIZE: u64 = 479_521_903;

pub(crate) fn verify(mut input: impl Read, expected: &str) -> Result<bool> {
    let mut digest = Sha256::new();
    std::io::copy(&mut input, &mut digest)?;
    Ok(format!("{:x}", digest.finalize()) == expected)
}

fn fetch(
    path: &Path,
    url: &str,
    size: u64,
    digest: &str,
    progress: &mut impl FnMut(String),
) -> Result<()> {
    let len = || fs::symlink_metadata(path).map_or(0, |m| m.len());
    if let Ok(meta) = fs::symlink_metadata(path)
        && !meta.is_file()
    {
        return fail("下载路径不是普通文件。");
    }
    if len() < size {
        let mut child = Command::new("/usr/bin/curl")
            .args([
                "-q",
                "--fail",
                "--silent",
                "--show-error",
                "--location",
                "--proto",
                "=https",
                "--proto-redir",
                "=https",
                "--retry",
                "2",
                "--connect-timeout",
                "20",
                "--max-time",
                "1200",
                "--max-filesize",
                &size.to_string(),
                "--continue-at",
                "-",
                "--output",
            ])
            .arg(path)
            .arg(url)
            .stdin(Stdio::null())
            .spawn()?;
        let mut last = None;
        loop {
            if let Some(status) = child.try_wait()? {
                if status.code() == Some(33) || status.code() == Some(63) {
                    fs::remove_file(path)?;
                    return fail("服务器未接受续传，已清理未完成的下载。请重新下载。");
                }
                if !status.success() {
                    return fail("运行库下载中断。再次下载会尝试续传。");
                }
                break;
            }
            let pct = len().saturating_mul(100) / size;
            if last != Some(pct) {
                progress(format!("正在下载运行库 · {pct}%"));
                last = Some(pct);
            }
            thread::sleep(Duration::from_millis(350));
        }
    }
    progress("正在校验运行库…".into());
    if len() != size || !verify(File::open(path)?, digest)? {
        fs::remove_file(path)?;
        return fail("下载内容与固定版本不一致，未解压或安装。请重新下载。");
    }
    Ok(())
}

impl Runtime {
    pub fn download(&self, mut progress: impl FnMut(String)) -> Result<()> {
        if self.ready() {
            return self.provision();
        }
        if self.rt.exists() {
            return fail("已有运行库目录，请先检查运行库。");
        }
        let lock = File::options()
            .create(true)
            .write(true)
            .truncate(false)
            .open(self.root.join("download.lock"))?;
        lock.try_lock().map_err(|_| "已有运行库下载任务。")?;
        if self.is_arm() {
            if crate::arm::os_major() < 27 || !cfg!(target_arch = "aarch64") {
                return fail("ARM64 与 FEX 运行库需要 Apple Silicon 和 macOS 27 或更高版本。");
            }
            let archive = self.root.join("MetalSharp-Wine-17.0-arm64.zip.part");
            fetch(
                &archive,
                crate::arm::URL,
                crate::arm::SIZE,
                crate::arm::SHA256,
                &mut progress,
            )?;
            progress("正在检查 ARM64 运行库签名与 FEX 模块…".into());
            self.extract_arm(&archive)?;
            if let Err(e) = fs::remove_file(archive) {
                eprintln!("下载缓存未移除 · {e}");
            }
            return Ok(());
        }
        let archive = self.root.join("WineCX-4.8.6.tar.gz.part");
        fetch(&archive, URL, SIZE, SHA256, &mut progress)?;
        progress("正在解压并配置弧光服务端…".into());
        let temp = self.root.join(format!(".extract-{}", stamp()));
        fs::create_dir(&temp)?;
        let install = (|| -> Result<()> {
            let extracted = Command::new("/usr/bin/tar")
                .args(["-xzf"])
                .arg(&archive)
                .arg("-C")
                .arg(&temp)
                .env("COPYFILE_DISABLE", "1")
                .status()?;
            if !extracted.success() {
                return fail("解压运行库失败，请检查剩余空间。");
            }
            self.provision_from(&temp.join("Libraries"))
        })();
        if let Err(e) = fs::remove_dir_all(temp) {
            eprintln!("运行库暂存目录未移除 · {e}");
        }
        if install.is_ok()
            && let Err(e) = fs::remove_file(archive)
            && e.kind() != ErrorKind::NotFound
        {
            eprintln!("安装缓存未移除 · {e}");
        }
        install
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn rejects_incomplete_or_changed_downloads() -> Result<()> {
        let known = "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad";
        assert!(verify(&b"abc"[..], known)?);
        assert!(!verify(&b"ab"[..], known)?);
        assert!(!verify(&b"abd"[..], known)?);
        Ok(())
    }
}
