use byteorder::{BigEndian, ReadBytesExt, WriteBytesExt};
use flate2::read::{GzDecoder, ZlibDecoder};
use flate2::write::{GzEncoder, ZlibEncoder};
use flate2::Compression;
use std::collections::BTreeMap;
use std::io::{Cursor, Read, Write};

/// Complete Minecraft Named Binary Tag (NBT) representation.
#[derive(Debug, Clone, PartialEq)]
pub enum NbtTag {
    Byte(i8),
    Short(i16),
    Int(i32),
    Long(i64),
    Float(f32),
    Double(f64),
    ByteArray(Vec<i8>),
    String(String),
    List(Vec<NbtTag>),
    Compound(BTreeMap<String, NbtTag>),
    IntArray(Vec<i32>),
    LongArray(Vec<i64>),
}

impl NbtTag {
    pub fn type_id(&self) -> u8 {
        match self {
            Self::Byte(_) => 1,
            Self::Short(_) => 2,
            Self::Int(_) => 3,
            Self::Long(_) => 4,
            Self::Float(_) => 5,
            Self::Double(_) => 6,
            Self::ByteArray(_) => 7,
            Self::String(_) => 8,
            Self::List(_) => 9,
            Self::Compound(_) => 10,
            Self::IntArray(_) => 11,
            Self::LongArray(_) => 12,
        }
    }

    pub fn as_compound(&self) -> Option<&BTreeMap<String, NbtTag>> {
        if let Self::Compound(m) = self {
            Some(m)
        } else {
            None
        }
    }

    pub fn as_int(&self) -> Option<i32> {
        match self {
            Self::Int(v) => Some(*v),
            Self::Short(v) => Some(*v as i32),
            Self::Byte(v) => Some(*v as i32),
            _ => None,
        }
    }

    pub fn as_short(&self) -> Option<i16> {
        match self {
            Self::Short(v) => Some(*v),
            Self::Int(v) => Some(*v as i16),
            _ => None,
        }
    }

    pub fn as_str(&self) -> Option<&str> {
        if let Self::String(s) = self {
            Some(s.as_str())
        } else {
            None
        }
    }

    pub fn as_byte_array(&self) -> Option<&[i8]> {
        if let Self::ByteArray(b) = self {
            Some(b.as_slice())
        } else {
            None
        }
    }

    pub fn as_int_array(&self) -> Option<&[i32]> {
        if let Self::IntArray(a) = self {
            Some(a.as_slice())
        } else {
            None
        }
    }

    pub fn as_long_array(&self) -> Option<&[i64]> {
        if let Self::LongArray(a) = self {
            Some(a.as_slice())
        } else {
            None
        }
    }

    pub fn as_list(&self) -> Option<&[NbtTag]> {
        if let Self::List(l) = self {
            Some(l.as_slice())
        } else {
            None
        }
    }
}

/// Helper builder for NBT Compound tags.
#[derive(Default)]
pub struct CompoundBuilder(pub BTreeMap<String, NbtTag>);

impl CompoundBuilder {
    pub fn new() -> Self {
        Self(BTreeMap::new())
    }

    pub fn insert(mut self, key: impl Into<String>, val: NbtTag) -> Self {
        self.0.insert(key.into(), val);
        self
    }

    pub fn build(self) -> NbtTag {
        NbtTag::Compound(self.0)
    }
}

/// Write a root NBT compound to uncompressed bytes.
pub fn write_nbt_root(root_name: &str, compound: &NbtTag) -> Result<Vec<u8>, String> {
    let mut out = Vec::with_capacity(4096);
    out.write_u8(10).map_err(|e| e.to_string())?;
    write_nbt_string(&mut out, root_name)?;
    write_payload(&mut out, compound)?;
    Ok(out)
}

/// Write a root NBT compound with Zlib compression (used in `.mca` chunks).
pub fn write_nbt_zlib(root_name: &str, compound: &NbtTag) -> Result<Vec<u8>, String> {
    let raw = write_nbt_root(root_name, compound)?;
    let mut enc = ZlibEncoder::new(Vec::new(), Compression::fast());
    enc.write_all(&raw).map_err(|e| e.to_string())?;
    enc.finish().map_err(|e| e.to_string())
}

/// Write a root NBT compound with GZip compression (used in `level.dat` and `.schem`).
pub fn write_nbt_gzip(root_name: &str, compound: &NbtTag) -> Result<Vec<u8>, String> {
    let raw = write_nbt_root(root_name, compound)?;
    let mut enc = GzEncoder::new(Vec::new(), Compression::default());
    enc.write_all(&raw).map_err(|e| e.to_string())?;
    enc.finish().map_err(|e| e.to_string())
}

/// Auto-detect GZip, Zlib, or raw uncompressed NBT and decode root compound.
pub fn read_nbt_auto(bytes: &[u8]) -> Result<(String, NbtTag), String> {
    if bytes.len() < 3 {
        return Err("NBT data too short".into());
    }
    let decoded = if bytes[0] == 0x1F && bytes[1] == 0x8B {
        let mut dec = GzDecoder::new(bytes);
        let mut buf = Vec::new();
        dec.read_to_end(&mut buf)
            .map_err(|e| format!("GZip decode error: {e}"))?;
        buf
    } else if bytes[0] == 0x78 && matches!(bytes[1], 0x01 | 0x5E | 0x9C | 0xDA) {
        let mut dec = ZlibDecoder::new(bytes);
        let mut buf = Vec::new();
        dec.read_to_end(&mut buf)
            .map_err(|e| format!("Zlib decode error: {e}"))?;
        buf
    } else {
        bytes.to_vec()
    };

    let mut cur = Cursor::new(decoded.as_slice());
    let tag_type = cur.read_u8().map_err(|e| e.to_string())?;
    if tag_type != 10 {
        return Err(format!("Expected root compound tag (10), got {tag_type}"));
    }
    let root_name = read_nbt_string(&mut cur)?;
    let root_val = read_payload(&mut cur, 10)?;
    Ok((root_name, root_val))
}

fn write_nbt_string<W: Write>(w: &mut W, s: &str) -> Result<(), String> {
    let bytes = s.as_bytes();
    let len = u16::try_from(bytes.len()).map_err(|_| "NBT string exceeds 65535 bytes".to_string())?;
    w.write_u16::<BigEndian>(len).map_err(|e| e.to_string())?;
    w.write_all(bytes).map_err(|e| e.to_string())
}

fn read_nbt_string<R: Read>(r: &mut R) -> Result<String, String> {
    let len = r.read_u16::<BigEndian>().map_err(|e| e.to_string())? as usize;
    let mut buf = vec![0u8; len];
    r.read_exact(&mut buf).map_err(|e| e.to_string())?;
    Ok(String::from_utf8_lossy(&buf).into_owned())
}

fn write_payload<W: Write>(w: &mut W, tag: &NbtTag) -> Result<(), String> {
    match tag {
        NbtTag::Byte(v) => w.write_i8(*v).map_err(|e| e.to_string()),
        NbtTag::Short(v) => w.write_i16::<BigEndian>(*v).map_err(|e| e.to_string()),
        NbtTag::Int(v) => w.write_i32::<BigEndian>(*v).map_err(|e| e.to_string()),
        NbtTag::Long(v) => w.write_i64::<BigEndian>(*v).map_err(|e| e.to_string()),
        NbtTag::Float(v) => w.write_f32::<BigEndian>(*v).map_err(|e| e.to_string()),
        NbtTag::Double(v) => w.write_f64::<BigEndian>(*v).map_err(|e| e.to_string()),
        NbtTag::ByteArray(arr) => {
            w.write_i32::<BigEndian>(arr.len() as i32)
                .map_err(|e| e.to_string())?;
            for &b in arr {
                w.write_i8(b).map_err(|e| e.to_string())?;
            }
            Ok(())
        }
        NbtTag::String(s) => write_nbt_string(w, s),
        NbtTag::List(items) => {
            let elem_type = items.first().map(|t| t.type_id()).unwrap_or(0);
            w.write_u8(elem_type).map_err(|e| e.to_string())?;
            w.write_i32::<BigEndian>(items.len() as i32)
                .map_err(|e| e.to_string())?;
            for item in items {
                write_payload(w, item)?;
            }
            Ok(())
        }
        NbtTag::Compound(map) => {
            for (k, v) in map {
                w.write_u8(v.type_id()).map_err(|e| e.to_string())?;
                write_nbt_string(w, k)?;
                write_payload(w, v)?;
            }
            w.write_u8(0).map_err(|e| e.to_string())
        }
        NbtTag::IntArray(arr) => {
            w.write_i32::<BigEndian>(arr.len() as i32)
                .map_err(|e| e.to_string())?;
            for &v in arr {
                w.write_i32::<BigEndian>(v).map_err(|e| e.to_string())?;
            }
            Ok(())
        }
        NbtTag::LongArray(arr) => {
            w.write_i32::<BigEndian>(arr.len() as i32)
                .map_err(|e| e.to_string())?;
            for &v in arr {
                w.write_i64::<BigEndian>(v).map_err(|e| e.to_string())?;
            }
            Ok(())
        }
    }
}

fn read_payload<R: Read>(r: &mut R, tag_type: u8) -> Result<NbtTag, String> {
    match tag_type {
        1 => Ok(NbtTag::Byte(r.read_i8().map_err(|e| e.to_string())?)),
        2 => Ok(NbtTag::Short(
            r.read_i16::<BigEndian>().map_err(|e| e.to_string())?,
        )),
        3 => Ok(NbtTag::Int(
            r.read_i32::<BigEndian>().map_err(|e| e.to_string())?,
        )),
        4 => Ok(NbtTag::Long(
            r.read_i64::<BigEndian>().map_err(|e| e.to_string())?,
        )),
        5 => Ok(NbtTag::Float(
            r.read_f32::<BigEndian>().map_err(|e| e.to_string())?,
        )),
        6 => Ok(NbtTag::Double(
            r.read_f64::<BigEndian>().map_err(|e| e.to_string())?,
        )),
        7 => {
            let len = r.read_i32::<BigEndian>().map_err(|e| e.to_string())?.max(0) as usize;
            let mut raw = vec![0u8; len];
            r.read_exact(&mut raw).map_err(|e| e.to_string())?;
            Ok(NbtTag::ByteArray(raw.into_iter().map(|b| b as i8).collect()))
        }
        8 => Ok(NbtTag::String(read_nbt_string(r)?)),
        9 => {
            let elem_type = r.read_u8().map_err(|e| e.to_string())?;
            let len = r.read_i32::<BigEndian>().map_err(|e| e.to_string())?.max(0) as usize;
            let mut list = Vec::with_capacity(len);
            for _ in 0..len {
                list.push(read_payload(r, elem_type)?);
            }
            Ok(NbtTag::List(list))
        }
        10 => {
            let mut map = BTreeMap::new();
            loop {
                let t = r.read_u8().map_err(|e| e.to_string())?;
                if t == 0 {
                    break;
                }
                let name = read_nbt_string(r)?;
                let val = read_payload(r, t)?;
                map.insert(name, val);
            }
            Ok(NbtTag::Compound(map))
        }
        11 => {
            let len = r.read_i32::<BigEndian>().map_err(|e| e.to_string())?.max(0) as usize;
            let mut arr = Vec::with_capacity(len);
            for _ in 0..len {
                arr.push(r.read_i32::<BigEndian>().map_err(|e| e.to_string())?);
            }
            Ok(NbtTag::IntArray(arr))
        }
        12 => {
            let len = r.read_i32::<BigEndian>().map_err(|e| e.to_string())?.max(0) as usize;
            let mut arr = Vec::with_capacity(len);
            for _ in 0..len {
                arr.push(r.read_i64::<BigEndian>().map_err(|e| e.to_string())?);
            }
            Ok(NbtTag::LongArray(arr))
        }
        other => Err(format!("Unknown NBT tag type {other}")),
    }
}

/// Pack indices into 64-bit longs using Minecraft 1.16+ non-spanning bit-packing.
pub fn pack_non_spanning_longs(values: &[u32], bits_per_entry: usize) -> Vec<i64> {
    let bits = bits_per_entry.max(1);
    let values_per_long = 64 / bits;
    let num_longs = (values.len() + values_per_long - 1) / values_per_long;
    let mask = (1u64 << bits) - 1;
    let mut longs = vec![0u64; num_longs];

    for (i, &val) in values.iter().enumerate() {
        let long_idx = i / values_per_long;
        let bit_offset = (i % values_per_long) * bits;
        longs[long_idx] |= ((val as u64) & mask) << bit_offset;
    }

    longs.into_iter().map(|v| v as i64).collect()
}
