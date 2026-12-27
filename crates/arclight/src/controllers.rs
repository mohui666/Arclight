use crate::{Library, Result, fail};
use serde::Serialize;

#[derive(Debug, Serialize)]
pub struct Inputs {
    arch: u32,
    modern: Option<u8>,
    legacy: Option<u8>,
}

fn parse(report: &str, arch: u32) -> Option<Inputs> {
    let mut items = report
        .strip_prefix("Controllers: ")?
        .split_ascii_whitespace();
    if items.next()?.parse::<u32>().ok()? != arch {
        return None;
    }
    let mut read = || match items.next()?.parse::<i32>().ok()? {
        -1 => Some(None),
        n @ 0..=15 => Some(Some(n as u8)),
        _ => None,
    };
    let counts = Inputs {
        arch,
        modern: read()?,
        legacy: read()?,
    };
    items.next().is_none().then_some(counts)
}

impl Library {
    pub fn controllers(&self, id: &str) -> Result<[Inputs; 2]> {
        self.engine.bottle(id)?;
        if self.engine.busy_for_probe(id)? {
            return fail("请先退出这个环境里的游戏和客户端，再检测手柄。");
        }
        let settings = self.setting(id);
        self.engine.init(id, settings)?;
        let inspect = |arch| -> Result<Inputs> {
            let mut cmd = self.engine.command(id, settings, "wine64")?;
            cmd.arg(self.engine.resources.join(format!("ArcInput{arch}.exe")));
            let (done, text) = self.engine.capture(cmd)?;
            if done.success()
                && let Some(result) = parse(&text, arch)
            {
                return Ok(result);
            }
            fail(&format!("{arch} 位手柄检测未返回结果，请查看运行日志。"))
        };
        Ok([inspect(64)?, inspect(32)?])
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn distinguish_missing_dll_empty_and_connected() {
        assert_eq!(
            parse("Controllers: 64 -1 0\r\n", 64).map(|p| (p.modern, p.legacy)),
            Some((None, Some(0)))
        );
        assert_eq!(
            parse("Controllers: 32 4 9", 32).and_then(|p| p.legacy),
            Some(9)
        );
        for s in [
            "Controllers: 32 1 1",
            "Controllers: 64 -2 1",
            "Controllers: 64 16 0",
            "Controllers: 64 5 7 extra",
        ] {
            assert!(parse(s, 64).is_none());
        }
    }
}
