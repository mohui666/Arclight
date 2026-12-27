//! Bounded VERSIONINFO reader used by ntdll when choosing a game-supplied
//! DLL. All offsets are checked against the containing block, including keys,
//! the type-dependent value length, alignment padding and sibling traversal.
use super::loadorder::Order;

fn word(bytes: &[u8], pos: usize) -> Option<usize> {
    Some(u16::from_le_bytes(bytes.get(pos..pos + 2)?.try_into().ok()?) as usize)
}
fn aligned(n: usize) -> usize {
    (n + 3) & !3
}

struct Block<'a> {
    key: &'a [u8],
    value: &'a [u8],
    text: bool,
    children: &'a [u8],
    next: &'a [u8],
}
fn starts_ascii(bytes: &[u8], prefix: &[u8]) -> bool {
    bytes.len() >= 2 * prefix.len()
        && bytes
            .as_chunks::<2>()
            .0
            .iter()
            .zip(prefix)
            .all(|(pair, ch)| pair[1] == 0 && pair[0].eq_ignore_ascii_case(ch))
}
impl<'a> Block<'a> {
    fn read(source: &'a [u8]) -> Option<Self> {
        let length = word(source, 0)?;
        let block = source.get(..length)?;
        let value_words = word(block, 2)?;
        let text = word(block, 4)? != 0;
        let start = 6;
        let name = block.get(start..)?;
        let units = name
            .as_chunks::<2>()
            .0
            .iter()
            .position(|ch| *ch == [0, 0])?;
        let key = &name[..2 * units];
        let offset = aligned(start + key.len() + 2);
        let bytes = if text { value_words * 2 } else { value_words };
        let value = block.get(offset..offset + bytes)?;
        Some(Self {
            key,
            value,
            text,
            children: block.get(offset + aligned(bytes)..).unwrap_or_default(),
            next: source.get(aligned(length)..).unwrap_or_default(),
        })
    }
    fn child(&self, name: &[u8]) -> Option<Self> {
        let mut bytes = self.children;
        while !bytes.is_empty() {
            let node = Self::read(bytes)?;
            if node.key.len() == 2 * name.len() && starts_ascii(node.key, name) {
                return Some(node);
            }
            bytes = node.next;
        }
        None
    }
}
pub(super) fn vendor(resource: &[u8]) -> Option<Order> {
    if resource.is_empty() {
        return Some(Order::NativeBuiltin);
    }
    let root = Block::read(resource)?;
    if root.text || root.value.len() < 52 || !root.value.starts_with(&0xfeef04bdu32.to_le_bytes()) {
        return None;
    }
    let strings = root.child(b"StringFileInfo")?;
    let language = Block::read(strings.children)?;
    let company = language.child(b"CompanyName")?;
    if !company.text || company.value.is_empty() {
        return None;
    }
    Some(if starts_ascii(company.value, b"Microsoft") {
        Order::Default
    } else if starts_ascii(company.value, b"Twain Working Group") {
        Order::Builtin
    } else {
        Order::NativeBuiltin
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    fn wide(s: &str) -> Vec<u8> {
        s.encode_utf16()
            .chain([0])
            .flat_map(u16::to_le_bytes)
            .collect()
    }
    fn block(key: &str, text: bool, value: &[u8], children: &[u8]) -> Vec<u8> {
        let mut result = vec![0, 0];
        let len = if text { value.len() / 2 } else { value.len() };
        result.extend((len as u16).to_le_bytes());
        result.extend(u16::from(text).to_le_bytes());
        result.extend(wide(key));
        result.resize(aligned(result.len()), 0);
        result.extend(value);
        result.resize(aligned(result.len()), 0);
        result.extend(children);
        let len = result.len() as u16;
        result[..2].copy_from_slice(&len.to_le_bytes());
        result
    }
    fn sample(name: &str) -> Vec<u8> {
        let record = block("coMPanyname", true, &wide(name), &[]);
        let dummy = block("ProductName", true, &wide("弧光"), &[]);
        let translation = block("040904e4", true, &[], &[dummy, record].concat());
        let strings = block("StringFileInfo", true, &[], &translation);
        let mut info = vec![0; 52];
        info[..4].copy_from_slice(&0xfeef04bdu32.to_le_bytes());
        block("VS_VERSION_INFO", false, &info, &strings)
    }
    #[test]
    fn vendor_heuristics_and_siblings() {
        for (name, order) in [
            ("mIcrosoft Corporation", Order::Default),
            ("TWAIN WORKING GROUP", Order::Builtin),
            ("Studio", Order::NativeBuiltin),
            ("M", Order::NativeBuiltin),
            ("弧光", Order::NativeBuiltin),
        ] {
            let raw = sample(name);
            assert_eq!(vendor(&raw), Some(order));
            for i in 1..raw.len() {
                assert_eq!(vendor(&raw[..i]), None);
            }
        }
        assert_eq!(vendor(&[]), Some(Order::NativeBuiltin));
    }
    #[test]
    fn malformed_keys_and_lengths_stop_at_the_parent_boundary() {
        for invalid in [
            &[0, 0, 0, 0, 0, 0, 0, 0][..],
            &[8, 0, 0, 0, 0, 0, 1, 1],
            &[8, 0, 255, 255, 1, 0, 0, 0],
        ] {
            assert!(Block::read(invalid).is_none());
        }
        let mut bytes = sample("Microsoft");
        for pos in 0..bytes.len() {
            let old = bytes[pos];
            for value in [0, 1, 0x7f, 0xff] {
                bytes[pos] = value;
                let _result = vendor(&bytes);
            }
            bytes[pos] = old;
        }
    }
}
