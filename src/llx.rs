use anyhow::{anyhow, bail, Context, Result};
use std::collections::HashMap;
use std::io::Read;
use std::path::Path;

#[derive(Debug, Clone, Default, PartialEq)]
pub struct ImportedLog {
    pub message: String,
    pub source_type_id: Option<i32>,
    pub source_type: String,
}

#[derive(Debug, Clone)]
enum V {
    Null,
    Int(i64),
    Str(usize),
    Ref(i32),
    #[allow(dead_code)]
    Obj(usize),
    Nulls(usize),
    Other,
    End,
}

#[derive(Debug, Clone)]
enum M {
    Prim(u8),
    Obj,
}

#[derive(Debug, Clone)]
struct Class {
    name: String,
    fields: Vec<(String, M)>,
}

struct Reader<'a> {
    data: &'a [u8],
    pos: usize,
    classes: HashMap<i32, Class>,
    strings: Vec<String>,
    objects: Vec<(String, Vec<(String, V)>)>,
    ids: HashMap<i32, V>,
    depth: usize,
}

impl<'a> Reader<'a> {
    fn take(&mut self, n: usize) -> Result<&'a [u8]> {
        let end = self.pos.checked_add(n).ok_or_else(|| anyhow!("Invalid LLX length"))?;
        if end > self.data.len() {
            bail!("The LLX file ends unexpectedly at byte {}", self.pos);
        }
        let b = &self.data[self.pos..end];
        self.pos = end;
        Ok(b)
    }
    fn u8(&mut self) -> Result<u8> { Ok(self.take(1)?[0]) }
    fn i32(&mut self) -> Result<i32> {
        let b = self.take(4)?;
        Ok(i32::from_le_bytes([b[0], b[1], b[2], b[3]]))
    }
    fn count(&mut self) -> Result<usize> {
        let n = self.i32()?;
        if n < 0 || n as usize > self.data.len().saturating_add(1_000_000) {
            bail!("Invalid LLX count: {n}");
        }
        Ok(n as usize)
    }
    fn string(&mut self) -> Result<String> {
        let mut n = 0usize;
        let mut shift = 0;
        loop {
            let b = self.u8()?;
            if shift > 28 { bail!("Invalid LLX string length"); }
            n |= ((b & 0x7f) as usize) << shift;
            if b & 0x80 == 0 { break; }
            shift += 7;
        }
        Ok(String::from_utf8(self.take(n)?.to_vec()).context("Invalid UTF-8 in LLX file")?)
    }
    fn prim(&mut self, t: u8) -> Result<V> {
        Ok(match t {
            1 => V::Int(self.u8()? as i64),
            2 => V::Int(self.u8()? as i64),
            3 => {
                let b = self.u8()?;
                let extra = if b < 128 { 0 } else if b < 224 { 1 } else if b < 240 { 2 } else { 3 };
                self.take(extra)?;
                V::Other
            }
            5 | 18 => {
                let s = self.string()?;
                self.strings.push(s);
                V::Str(self.strings.len() - 1)
            }
            6 | 11 => {
                self.take(if t == 6 { 8 } else { 4 })?;
                V::Other
            }
            7 => {
                let b = self.take(2)?;
                V::Int(i16::from_le_bytes([b[0], b[1]]) as i64)
            }
            8 => V::Int(self.i32()? as i64),
            9 | 12 | 13 | 16 => {
                let b = self.take(8)?;
                let mut a = [0u8; 8];
                a.copy_from_slice(b);
                V::Int(i64::from_le_bytes(a))
            }
            10 => V::Int(self.u8()? as i8 as i64),
            14 => {
                let b = self.take(2)?;
                V::Int(u16::from_le_bytes([b[0], b[1]]) as i64)
            }
            15 => {
                let b = self.take(4)?;
                V::Int(u32::from_le_bytes([b[0], b[1], b[2], b[3]]) as i64)
            }
            17 => V::Null,
            _ => bail!("Unsupported LLX primitive type {t}"),
        })
    }
    fn meta(&mut self, t: u8) -> Result<M> {
        Ok(match t {
            0 => M::Prim(self.u8()?),
            1 | 2 | 5 | 6 => M::Obj,
            3 => { self.string()?; M::Obj }
            4 => { self.string()?; self.i32()?; M::Obj }
            7 => { self.u8()?; M::Obj }
            _ => bail!("Unsupported LLX field type {t}"),
        })
    }
    fn value(&mut self, m: &M) -> Result<V> {
        match m {
            M::Prim(t) => self.prim(*t),
            M::Obj => self.record(),
        }
    }
    fn record(&mut self) -> Result<V> {
        if self.depth > 128 { bail!("LLX file is nested too deeply"); }
        self.depth += 1;
        let r = self.record_inner();
        self.depth -= 1;
        r
    }
    fn record_inner(&mut self) -> Result<V> {
        let start = self.pos;
        let t = self.u8()?;
        match t {
            0 => { self.take(16)?; Ok(V::Other) }
            1..=5 => {
                let id = self.i32()?;
                let class = if t == 1 {
                    let mid = self.i32()?;
                    self.classes.get(&mid).cloned().ok_or_else(|| anyhow!("Unknown LLX class reference {mid}"))?
                } else {
                    let name = self.string()?;
                    let n = self.count()?;
                    if n > 10_000 { bail!("Invalid LLX field count"); }
                    let mut names = Vec::with_capacity(n);
                    for _ in 0..n { names.push(self.string()?); }
                    let mut types = Vec::with_capacity(n);
                    for _ in 0..n { types.push(self.u8()?); }
                    let mut fields = Vec::with_capacity(n);
                    for (name, ty) in names.into_iter().zip(types) {
                        fields.push((name, self.meta(ty)?));
                    }
                    if t == 3 || t == 5 { self.i32()?; }
                    let c = Class { name, fields };
                    self.classes.insert(id, c.clone());
                    c
                };
                let keep = class.name == "SC.Message.Export.LogMessage"
                    || class.name == "SC.Message.Export.LogMessageCollection";
                let idx = if keep {
                    self.objects.push((class.name.clone(), Vec::new()));
                    Some(self.objects.len() - 1)
                } else { None };
                if let Some(i) = idx { self.ids.insert(id, V::Obj(i)); }
                let mut vals = Vec::new();
                for (name, m) in &class.fields {
                    let v = self.value(m)?;
                    if keep { vals.push((name.clone(), v)); }
                }
                if let Some(i) = idx {
                    self.objects[i].1 = vals;
                    Ok(V::Obj(i))
                } else { Ok(V::Other) }
            }
            6 => {
                let id = self.i32()?;
                let s = self.string()?;
                self.strings.push(s);
                let v = V::Str(self.strings.len() - 1);
                self.ids.insert(id, v.clone());
                Ok(v)
            }
            7 | 15 | 16 | 17 => {
                self.i32()?;
                let (n, m) = match t {
                    15 | 16 => (self.count()?, M::Obj),
                    17 => {
                        let n = self.count()?;
                        (n, M::Prim(self.u8()?))
                    }
                    _ => {
                        let array_type = self.u8()?;
                        let rank = self.count()?;
                        if rank > 32 { bail!("Invalid LLX array rank"); }
                        let mut n = 1usize;
                        for _ in 0..rank {
                            n = n.checked_mul(self.count()?).ok_or_else(|| anyhow!("Invalid LLX array size"))?;
                        }
                        if (3..=7).contains(&array_type) {
                            for _ in 0..rank { self.i32()?; }
                        }
                        let ty = self.u8()?;
                        (n, self.meta(ty)?)
                    }
                };
                if let M::Prim(2) = m {
                    self.take(n)?;
                    return Ok(V::Other);
                }
                let mut count = 0;
                while count < n {
                    match self.value(&m)? {
                        V::Nulls(k) => {
                            if k == 0 { bail!("Invalid LLX null array"); }
                            count += k;
                        }
                        V::End => bail!("Unexpected end of LLX array"),
                        _ => count += 1,
                    }
                }
                Ok(V::Other)
            }
            8 => {
                let p = self.u8()?;
                self.prim(p)
            }
            9 => Ok(V::Ref(self.i32()?)),
            10 => Ok(V::Null),
            11 => Ok(V::End),
            12 => {
                self.i32()?;
                self.string()?;
                self.record()
            }
            13 => Ok(V::Nulls(self.u8()? as usize)),
            14 => Ok(V::Nulls(self.count()?)),
            21 => bail!("Unsupported LLX method record"),
            _ => bail!("Unsupported LLX record {t} at byte {start}"),
        }
    }
    fn resolve(&self, v: &V) -> V {
        match v {
            V::Ref(id) => self.ids.get(id).cloned().unwrap_or(V::Null),
            _ => v.clone(),
        }
    }
}

pub fn load(path: &Path) -> Result<Vec<ImportedLog>> {
    let bytes = std::fs::read(path).with_context(|| format!("Could not read {}", path.display()))?;
    parse(&bytes)
}

pub fn parse(bytes: &[u8]) -> Result<Vec<ImportedLog>> {
    let mut decoded = Vec::new();
    let data = if bytes.starts_with(&[0x1f, 0x8b]) {
        const LIMIT: u64 = 512 * 1024 * 1024;
        flate2::read::MultiGzDecoder::new(bytes)
            .take(LIMIT + 1)
            .read_to_end(&mut decoded)
            .context("Could not decompress the LLX file")?;
        if decoded.len() as u64 > LIMIT { bail!("The decompressed LLX file is too large"); }
        decoded.as_slice()
    } else {
        bytes
    };
    if !data.starts_with(&[0, 1, 0, 0, 0, 255, 255, 255, 255]) {
        bail!("This file is not a supported LogRhythm LLX file");
    }
    let mut r = Reader {
        data,
        pos: 0,
        classes: HashMap::new(),
        strings: Vec::new(),
        objects: Vec::new(),
        ids: HashMap::new(),
        depth: 0,
    };
    let mut ended = false;
    while r.pos < r.data.len() {
        if let V::End = r.record()? {
            ended = true;
            break;
        }
    }
    if !ended { bail!("The LLX file is incomplete"); }
    if !r.objects.iter().any(|(n, _)| n == "SC.Message.Export.LogMessageCollection") {
        bail!("The LLX file does not contain a LogRhythm log collection");
    }
    let mut logs = Vec::new();
    for (name, fields) in &r.objects {
        if name != "SC.Message.Export.LogMessage" { continue; }
        let get = |key: &str| fields.iter().find(|(k, _)| k == key).map(|(_, v)| r.resolve(v)).unwrap_or(V::Null);
        let message = match get("Message") {
            V::Str(i) => r.strings[i].clone(),
            V::Null => continue,
            _ => bail!("The LLX file contains an invalid log message"),
        };
        let source_type_id = match get("MsgSourceTypeID") {
            V::Int(i) => i32::try_from(i).ok(),
            _ => None,
        };
        logs.push(ImportedLog { message, source_type_id, source_type: String::new() });
    }
    Ok(logs)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn rejects_invalid_file() {
        assert!(parse(b"not an llx file").is_err());
    }

    #[test]
    fn parses_generated_fixture() {
        let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/sample.llx");
        let logs = load(&path).expect("fixture");
        assert_eq!(logs.len(), 1);
        assert_eq!(logs[0].source_type_id, Some(81));
        assert!(logs[0].message.contains("Login succeeded"));
    }
}
