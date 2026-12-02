//! Values as the legacy app's Qt `QVariant` holds them, and a reader for the binary form
//! that `QSettings` writes as `@Variant(...)` and `@DateTime(...)`.
//!
//! The binary form is Qt's `QDataStream` (big-endian). `@Variant` always uses stream version
//! `Qt_4_0`, whatever Qt version wrote the file, so the type numbers below are the Qt 4 ones.

use std::collections::BTreeMap;

/// A value read from a legacy settings file.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum QtValue {
    /// `QVariant()`; also how QSettings stores an empty string list.
    Invalid,
    Bool(bool),
    Int(i64),
    UInt(u64),
    Double(f64),
    Text(String),
    Bytes(Vec<u8>),
    StringList(Vec<String>),
    List(Vec<QtValue>),
    Map(BTreeMap<String, QtValue>),
    Point {
        x: f64,
        y: f64,
    },
    Size {
        width: f64,
        height: f64,
    },
    Rect {
        x: f64,
        y: f64,
        width: f64,
        height: f64,
    },
    /// `QVector2D`, `QVector3D`, `QVector4D`.
    Vector(Vec<f64>),
    /// Row-major: `QTransform` and `QMatrix` (3×3), `QMatrix4x4` (4×4).
    Matrix(Vec<Vec<f64>>),
    /// `QPolygonF`, `QPolygon`, `QLineF`, `QLine`.
    Polygon(Vec<(f64, f64)>),
    /// A Qt type with no meaning outside Qt (fonts, colours, pixmaps…): its type name.
    Unsupported(String),
}

/// Why reading stopped.
enum Stop {
    /// The data ends in the middle of a value.
    Truncated,
    /// A type this reader cannot decode (and therefore cannot skip either).
    Unsupported(String),
}

type Read<T> = std::result::Result<T, Stop>;

/// Lists inside lists inside maps… deeper than this is not a settings value.
const MAX_DEPTH: usize = 32;
const DAMAGED: &str = "damaged Qt data";

/// Decode the body of `@Variant(...)` (stream version `Qt_4_0`).
pub(crate) fn decode_variant(bytes: &[u8]) -> QtValue {
    let mut reader = Reader {
        data: bytes,
        pos: 0,
    };
    finish(reader.variant(0))
}

/// Decode the body of `@DateTime(...)` (stream version `Qt_5_6`) into ISO 8601 text.
pub(crate) fn decode_date_time(bytes: &[u8]) -> QtValue {
    let mut reader = Reader {
        data: bytes,
        pos: 0,
    };
    finish(reader.date_time_5_6())
}

fn finish(result: Read<QtValue>) -> QtValue {
    match result {
        Ok(value) => value,
        Err(Stop::Unsupported(name)) => QtValue::Unsupported(name),
        Err(Stop::Truncated) => QtValue::Unsupported(DAMAGED.to_string()),
    }
}

fn unsupported<T>(name: &str) -> Read<T> {
    Err(Stop::Unsupported(name.to_string()))
}

struct Reader<'a> {
    data: &'a [u8],
    pos: usize,
}

impl<'a> Reader<'a> {
    fn remaining(&self) -> usize {
        self.data.len() - self.pos
    }

    fn take(&mut self, n: usize) -> Read<&'a [u8]> {
        if n > self.remaining() {
            return Err(Stop::Truncated);
        }
        let slice = &self.data[self.pos..self.pos + n];
        self.pos += n;
        Ok(slice)
    }

    fn array<const N: usize>(&mut self) -> Read<[u8; N]> {
        let mut out = [0u8; N];
        out.copy_from_slice(self.take(N)?);
        Ok(out)
    }

    fn u8(&mut self) -> Read<u8> {
        Ok(self.array::<1>()?[0])
    }

    fn i8(&mut self) -> Read<i8> {
        Ok(i8::from_be_bytes(self.array()?))
    }

    fn u16(&mut self) -> Read<u16> {
        Ok(u16::from_be_bytes(self.array()?))
    }

    fn i16(&mut self) -> Read<i16> {
        Ok(i16::from_be_bytes(self.array()?))
    }

    fn u32(&mut self) -> Read<u32> {
        Ok(u32::from_be_bytes(self.array()?))
    }

    fn i32(&mut self) -> Read<i32> {
        Ok(i32::from_be_bytes(self.array()?))
    }

    fn u64(&mut self) -> Read<u64> {
        Ok(u64::from_be_bytes(self.array()?))
    }

    fn i64(&mut self) -> Read<i64> {
        Ok(i64::from_be_bytes(self.array()?))
    }

    fn f32(&mut self) -> Read<f32> {
        Ok(f32::from_be_bytes(self.array()?))
    }

    fn f64(&mut self) -> Read<f64> {
        Ok(f64::from_be_bytes(self.array()?))
    }

    /// Number of elements that follow. Every element takes at least one byte, so a count
    /// larger than the rest of the data is damage, not a reason to allocate gigabytes.
    fn count(&mut self) -> Read<usize> {
        let n = self.u32()? as usize;
        if n > self.remaining() {
            return Err(Stop::Truncated);
        }
        Ok(n)
    }

    /// `QString`: byte length, then UTF-16 big-endian. A null string reads as empty.
    fn string(&mut self) -> Read<String> {
        let len = self.u32()?;
        if len == u32::MAX {
            return Ok(String::new());
        }
        let bytes = self.take(len as usize)?;
        if bytes.len() % 2 != 0 {
            return Err(Stop::Truncated);
        }
        let units: Vec<u16> = bytes
            .as_chunks::<2>()
            .0
            .iter()
            .map(|pair| u16::from_be_bytes(*pair))
            .collect();
        Ok(String::from_utf16_lossy(&units))
    }

    /// `QByteArray`: length, then the bytes. A null array reads as empty.
    fn byte_array(&mut self) -> Read<Vec<u8>> {
        let len = self.u32()?;
        if len == u32::MAX {
            return Ok(Vec::new());
        }
        Ok(self.take(len as usize)?.to_vec())
    }

    /// Name of a custom type: a C string with its length (terminator included).
    fn type_name(&mut self) -> Read<String> {
        let len = self.u32()? as usize;
        let bytes = self.take(len)?;
        let end = bytes.iter().position(|b| *b == 0).unwrap_or(bytes.len());
        Ok(String::from_utf8_lossy(&bytes[..end]).into_owned())
    }

    /// `n` numbers of a Qt GUI math type. Qt 5 and 6 write them as 32-bit floats at this
    /// stream version, Qt 4 wrote 64-bit doubles; the amount of data left tells which.
    fn floats(&mut self, n: usize) -> Read<Vec<f64>> {
        let double = self.remaining() == n * 8;
        (0..n)
            .map(|_| {
                if double {
                    self.f64()
                } else {
                    Ok(f64::from(self.f32()?))
                }
            })
            .collect()
    }

    fn points_f64(&mut self, n: usize) -> Read<Vec<(f64, f64)>> {
        (0..n).map(|_| Ok((self.f64()?, self.f64()?))).collect()
    }

    fn points_i32(&mut self, n: usize) -> Read<Vec<(f64, f64)>> {
        (0..n)
            .map(|_| Ok((f64::from(self.i32()?), f64::from(self.i32()?))))
            .collect()
    }

    fn variant(&mut self, depth: usize) -> Read<QtValue> {
        if depth > MAX_DEPTH {
            return Err(Stop::Truncated);
        }
        let type_id = self.u32()?;
        Ok(match type_id {
            // An invalid variant is followed by a null string at this stream version.
            0 => {
                if self.remaining() >= 4 {
                    self.string()?;
                }
                QtValue::Invalid
            }
            1 => QtValue::Bool(self.u8()? != 0),
            2 => QtValue::Int(i64::from(self.i32()?)),
            3 => QtValue::UInt(u64::from(self.u32()?)),
            4 => QtValue::Int(self.i64()?),
            5 => QtValue::UInt(self.u64()?),
            6 => QtValue::Double(self.f64()?),
            7 => QtValue::Text(String::from_utf16_lossy(&[self.u16()?])),
            // QVariantMap, QVariantHash
            8 | 28 => {
                let n = self.count()?;
                let mut map = BTreeMap::new();
                for _ in 0..n {
                    let key = self.string()?;
                    let value = self.variant(depth + 1)?;
                    // QMap streams duplicates newest first; the first one read wins.
                    map.entry(key).or_insert(value);
                }
                QtValue::Map(map)
            }
            9 => {
                let n = self.count()?;
                let mut items = Vec::with_capacity(n.min(1024));
                for _ in 0..n {
                    items.push(self.variant(depth + 1)?);
                }
                QtValue::List(items)
            }
            10 => QtValue::Text(self.string()?),
            11 => {
                let n = self.count()?;
                let mut items = Vec::with_capacity(n.min(1024));
                for _ in 0..n {
                    items.push(self.string()?);
                }
                QtValue::StringList(items)
            }
            12 => QtValue::Bytes(self.byte_array()?),
            13 => return unsupported("QBitArray"),
            14 => {
                let day = i64::from(self.u32()?);
                date_text(day).map_or(QtValue::Invalid, QtValue::Text)
            }
            15 => {
                let ms = self.u32()?;
                time_text(ms).map_or(QtValue::Invalid, QtValue::Text)
            }
            16 => {
                let day = i64::from(self.u32()?);
                let ms = self.u32()?;
                // Qt 4 numbering: 2 = UTC.
                let utc = self.i8()? == 2;
                date_time_text(day, ms, if utc { "Z" } else { "" })
            }
            // QUrl is stored in its encoded form.
            17 => QtValue::Text(String::from_utf8_lossy(&self.byte_array()?).into_owned()),
            // QLocale is stored as its name.
            18 => QtValue::Text(self.string()?),
            19 => {
                let (left, top) = (self.i32()?, self.i32()?);
                let (right, bottom) = (self.i32()?, self.i32()?);
                QtValue::Rect {
                    x: f64::from(left),
                    y: f64::from(top),
                    width: f64::from(right) - f64::from(left) + 1.0,
                    height: f64::from(bottom) - f64::from(top) + 1.0,
                }
            }
            20 => QtValue::Rect {
                x: self.f64()?,
                y: self.f64()?,
                width: self.f64()?,
                height: self.f64()?,
            },
            21 => QtValue::Size {
                width: f64::from(self.i32()?),
                height: f64::from(self.i32()?),
            },
            22 => QtValue::Size {
                width: self.f64()?,
                height: self.f64()?,
            },
            23 => QtValue::Polygon(self.points_i32(2)?),
            24 => QtValue::Polygon(self.points_f64(2)?),
            25 => QtValue::Point {
                x: f64::from(self.i32()?),
                y: f64::from(self.i32()?),
            },
            26 => QtValue::Point {
                x: self.f64()?,
                y: self.f64()?,
            },
            27 => return unsupported("QRegExp"),
            29 => return unsupported("QEasingCurve"),
            64 => return unsupported("QFont"),
            65 => return unsupported("QPixmap"),
            66 => return unsupported("QBrush"),
            67 => return unsupported("QColor"),
            68 => return unsupported("QPalette"),
            69 => return unsupported("QIcon"),
            70 => return unsupported("QImage"),
            71 => {
                let n = self.count()?;
                QtValue::Polygon(self.points_i32(n)?)
            }
            72 => return unsupported("QRegion"),
            73 => return unsupported("QBitmap"),
            74 => return unsupported("QCursor"),
            75 => return unsupported("QSizePolicy"),
            76 => return unsupported("QKeySequence"),
            77 => return unsupported("QPen"),
            78 => return unsupported("QTextLength"),
            79 => return unsupported("QTextFormat"),
            // QMatrix: m11 m12 m21 m22 dx dy
            80 => {
                let m: Vec<f64> = (0..6).map(|_| self.f64()).collect::<Read<_>>()?;
                QtValue::Matrix(affine_matrix(&m))
            }
            // QTransform: nine numbers, row by row
            81 => {
                let m: Vec<f64> = (0..9).map(|_| self.f64()).collect::<Read<_>>()?;
                QtValue::Matrix(m.chunks(3).map(<[f64]>::to_vec).collect())
            }
            82 => {
                let m = self.floats(16)?;
                QtValue::Matrix(m.chunks(4).map(<[f64]>::to_vec).collect())
            }
            83 => QtValue::Vector(self.floats(2)?),
            84 => QtValue::Vector(self.floats(3)?),
            85 => QtValue::Vector(self.floats(4)?),
            86 => return unsupported("QQuaternion"),
            // A custom type: its name, then its own data.
            127 => {
                let name = self.type_name()?;
                match name.as_str() {
                    "QPolygonF" => {
                        let n = self.count()?;
                        QtValue::Polygon(self.points_f64(n)?)
                    }
                    _ => return Err(Stop::Unsupported(name)),
                }
            }
            // long, short, char, unsigned long, unsigned short, unsigned char, float
            129 => QtValue::Int(self.i64()?),
            130 => QtValue::Int(i64::from(self.i16()?)),
            131 => QtValue::Int(i64::from(self.i8()?)),
            132 => QtValue::UInt(self.u64()?),
            133 => QtValue::UInt(u64::from(self.u16()?)),
            134 => QtValue::UInt(u64::from(self.u8()?)),
            135 => QtValue::Double(f64::from(self.f32()?)),
            other => return Err(Stop::Unsupported(format!("Qt type {other}"))),
        })
    }

    /// A `QVariant` holding a `QDateTime`, as stream version `Qt_5_6` writes it.
    fn date_time_5_6(&mut self) -> Read<QtValue> {
        let type_id = self.u32()?;
        let is_null = self.i8()? != 0;
        if type_id != 16 {
            return unsupported("QDateTime");
        }
        if is_null && self.remaining() < 13 {
            return Ok(QtValue::Invalid);
        }
        let day = self.i64()?;
        let ms = self.u32()?;
        let zone = match self.i8()? {
            1 => "Z".to_string(),
            2 => offset_text(self.i32()?),
            // Local time, or a named time zone: the wall-clock time is what was meant.
            _ => String::new(),
        };
        Ok(date_time_text(day, ms, &zone))
    }
}

/// `m11 m12 m21 m22 dx dy` as the 3×3 matrix Qt uses for 2D transforms.
pub(crate) fn affine_matrix(m: &[f64]) -> Vec<Vec<f64>> {
    vec![
        vec![m[0], m[1], 0.0],
        vec![m[2], m[3], 0.0],
        vec![m[4], m[5], 1.0],
    ]
}

/// `YYYY-MM-DD` of a Julian day number.
fn date_text(julian_day: i64) -> Option<String> {
    // Qt's valid range; also keeps the arithmetic far from overflow.
    if !(-784_350_574_879..=784_354_017_364).contains(&julian_day) || julian_day == 0 {
        return None;
    }
    let a = julian_day + 32_044;
    let b = (4 * a + 3).div_euclid(146_097);
    let c = a - (146_097 * b).div_euclid(4);
    let d = (4 * c + 3).div_euclid(1_461);
    let e = c - (1_461 * d).div_euclid(4);
    let m = (5 * e + 2).div_euclid(153);
    let day = e - (153 * m + 2).div_euclid(5) + 1;
    let month = m + 3 - 12 * m.div_euclid(10);
    let year = 100 * b + d - 4_800 + m.div_euclid(10);
    Some(format!("{year:04}-{month:02}-{day:02}"))
}

/// `HH:MM:SS` (with `.mmm` when there are milliseconds) of a time since midnight.
fn time_text(ms: u32) -> Option<String> {
    if ms >= 86_400_000 {
        return None;
    }
    let (hours, minutes, seconds, millis) = (
        ms / 3_600_000,
        ms / 60_000 % 60,
        ms / 1_000 % 60,
        ms % 1_000,
    );
    Some(if millis == 0 {
        format!("{hours:02}:{minutes:02}:{seconds:02}")
    } else {
        format!("{hours:02}:{minutes:02}:{seconds:02}.{millis:03}")
    })
}

fn date_time_text(julian_day: i64, ms: u32, zone: &str) -> QtValue {
    match date_text(julian_day) {
        Some(date) => {
            let time = time_text(ms).unwrap_or_else(|| "00:00:00".to_string());
            QtValue::Text(format!("{date}T{time}{zone}"))
        }
        None => QtValue::Invalid,
    }
}

/// `+07:00` for an offset from UTC in seconds.
fn offset_text(seconds: i32) -> String {
    let sign = if seconds < 0 { '-' } else { '+' };
    let minutes = seconds.unsigned_abs() / 60;
    format!("{sign}{:02}:{:02}", minutes / 60, minutes % 60)
}

#[cfg(test)]
pub(crate) mod testdata {
    //! Writers for synthetic Qt binary data (tests only).

    #[derive(Default)]
    pub(crate) struct Stream(pub(crate) Vec<u8>);

    impl Stream {
        pub(crate) fn u8(mut self, v: u8) -> Self {
            self.0.push(v);
            self
        }

        pub(crate) fn u16(mut self, v: u16) -> Self {
            self.0.extend_from_slice(&v.to_be_bytes());
            self
        }

        pub(crate) fn u32(mut self, v: u32) -> Self {
            self.0.extend_from_slice(&v.to_be_bytes());
            self
        }

        pub(crate) fn i32(mut self, v: i32) -> Self {
            self.0.extend_from_slice(&v.to_be_bytes());
            self
        }

        pub(crate) fn i64(mut self, v: i64) -> Self {
            self.0.extend_from_slice(&v.to_be_bytes());
            self
        }

        pub(crate) fn f32(mut self, v: f32) -> Self {
            self.0.extend_from_slice(&v.to_be_bytes());
            self
        }

        pub(crate) fn f64(mut self, v: f64) -> Self {
            self.0.extend_from_slice(&v.to_be_bytes());
            self
        }

        pub(crate) fn string(mut self, text: &str) -> Self {
            let units: Vec<u16> = text.encode_utf16().collect();
            self.0
                .extend_from_slice(&((units.len() * 2) as u32).to_be_bytes());
            for unit in units {
                self.0.extend_from_slice(&unit.to_be_bytes());
            }
            self
        }

        pub(crate) fn bytes(mut self, bytes: &[u8]) -> Self {
            self.0
                .extend_from_slice(&(bytes.len() as u32).to_be_bytes());
            self.0.extend_from_slice(bytes);
            self
        }

        /// Name of a custom type, terminator included.
        pub(crate) fn type_name(mut self, name: &str) -> Self {
            self.0
                .extend_from_slice(&((name.len() + 1) as u32).to_be_bytes());
            self.0.extend_from_slice(name.as_bytes());
            self.0.push(0);
            self
        }

        pub(crate) fn raw(mut self, other: Stream) -> Self {
            self.0.extend_from_slice(&other.0);
            self
        }
    }

    pub(crate) fn stream() -> Stream {
        Stream::default()
    }
}

#[cfg(test)]
mod tests {
    use super::testdata::stream;
    use super::*;

    fn text(s: &str) -> QtValue {
        QtValue::Text(s.to_string())
    }

    #[test]
    fn decodes_every_supported_type() {
        let cases: Vec<(&str, Vec<u8>, QtValue)> = vec![
            ("invalid", stream().u32(0).u32(u32::MAX).0, QtValue::Invalid),
            ("bool true", stream().u32(1).u8(1).0, QtValue::Bool(true)),
            ("bool false", stream().u32(1).u8(0).0, QtValue::Bool(false)),
            ("int", stream().u32(2).i32(-42).0, QtValue::Int(-42)),
            (
                "uint",
                stream().u32(3).u32(4_000_000_000).0,
                QtValue::UInt(4_000_000_000),
            ),
            (
                "longlong",
                stream().u32(4).i64(-5_000_000_000).0,
                QtValue::Int(-5_000_000_000),
            ),
            ("ulonglong", stream().u32(5).i64(7).0, QtValue::UInt(7)),
            ("double", stream().u32(6).f64(12.5).0, QtValue::Double(12.5)),
            ("char", stream().u32(7).u16(0x00E9).0, text("é")),
            (
                "string",
                stream().u32(10).string("Xin chào").0,
                text("Xin chào"),
            ),
            ("null string", stream().u32(10).u32(u32::MAX).0, text("")),
            (
                "string list",
                stream().u32(11).u32(2).string("a").string("b c").0,
                QtValue::StringList(vec!["a".into(), "b c".into()]),
            ),
            (
                "byte array",
                stream().u32(12).bytes(&[0, 1, 255]).0,
                QtValue::Bytes(vec![0, 1, 255]),
            ),
            // 2026-12-02 is Julian day 2461377.
            (
                "date",
                stream().u32(14).u32(2_461_377).0,
                text("2026-12-02"),
            ),
            (
                "time",
                stream().u32(15).u32(3_723_004).0,
                text("01:02:03.004"),
            ),
            (
                "date time (Qt 4 layout, UTC)",
                stream().u32(16).u32(2_440_588).u32(60_000).u8(2).0,
                text("1970-01-01T00:01:00Z"),
            ),
            (
                "url",
                stream().u32(17).bytes(b"http://example.test/a").0,
                text("http://example.test/a"),
            ),
            (
                "rect (stored as corners)",
                stream().u32(19).i32(10).i32(20).i32(109).i32(69).0,
                QtValue::Rect {
                    x: 10.0,
                    y: 20.0,
                    width: 100.0,
                    height: 50.0,
                },
            ),
            (
                "rectf",
                stream().u32(20).f64(1.5).f64(2.5).f64(30.0).f64(40.0).0,
                QtValue::Rect {
                    x: 1.5,
                    y: 2.5,
                    width: 30.0,
                    height: 40.0,
                },
            ),
            (
                "size",
                stream().u32(21).i32(640).i32(480).0,
                QtValue::Size {
                    width: 640.0,
                    height: 480.0,
                },
            ),
            (
                "sizef",
                stream().u32(22).f64(0.5).f64(0.25).0,
                QtValue::Size {
                    width: 0.5,
                    height: 0.25,
                },
            ),
            (
                "linef",
                stream().u32(24).f64(0.0).f64(1.0).f64(2.0).f64(3.0).0,
                QtValue::Polygon(vec![(0.0, 1.0), (2.0, 3.0)]),
            ),
            (
                "point",
                stream().u32(25).i32(-3).i32(4).0,
                QtValue::Point { x: -3.0, y: 4.0 },
            ),
            (
                "pointf",
                stream().u32(26).f64(12.5).f64(-0.25).0,
                QtValue::Point { x: 12.5, y: -0.25 },
            ),
            (
                "polygon",
                stream().u32(71).u32(2).i32(1).i32(2).i32(3).i32(4).0,
                QtValue::Polygon(vec![(1.0, 2.0), (3.0, 4.0)]),
            ),
            (
                "matrix",
                stream()
                    .u32(80)
                    .f64(1.0)
                    .f64(2.0)
                    .f64(3.0)
                    .f64(4.0)
                    .f64(5.0)
                    .f64(6.0)
                    .0,
                QtValue::Matrix(vec![
                    vec![1.0, 2.0, 0.0],
                    vec![3.0, 4.0, 0.0],
                    vec![5.0, 6.0, 1.0],
                ]),
            ),
            (
                "transform",
                (1..=9).fold(stream().u32(81), |s, n| s.f64(f64::from(n))).0,
                QtValue::Matrix(vec![
                    vec![1.0, 2.0, 3.0],
                    vec![4.0, 5.0, 6.0],
                    vec![7.0, 8.0, 9.0],
                ]),
            ),
            (
                "vector2d (Qt 5/6: floats)",
                stream().u32(83).f32(1.5).f32(-2.0).0,
                QtValue::Vector(vec![1.5, -2.0]),
            ),
            (
                "vector3d (Qt 5/6: floats)",
                stream().u32(84).f32(1.0).f32(2.0).f32(3.5).0,
                QtValue::Vector(vec![1.0, 2.0, 3.5]),
            ),
            (
                "vector3d (Qt 4: doubles)",
                stream().u32(84).f64(1.0).f64(2.0).f64(3.5).0,
                QtValue::Vector(vec![1.0, 2.0, 3.5]),
            ),
            (
                "vector4d",
                stream().u32(85).f32(1.0).f32(2.0).f32(3.0).f32(4.0).0,
                QtValue::Vector(vec![1.0, 2.0, 3.0, 4.0]),
            ),
            (
                "polygonf (custom type)",
                stream()
                    .u32(127)
                    .type_name("QPolygonF")
                    .u32(2)
                    .f64(0.0)
                    .f64(0.5)
                    .f64(10.0)
                    .f64(20.0)
                    .0,
                QtValue::Polygon(vec![(0.0, 0.5), (10.0, 20.0)]),
            ),
            ("float", stream().u32(135).f32(0.5).0, QtValue::Double(0.5)),
            ("short", stream().u32(130).u16(0xFFFE).0, QtValue::Int(-2)),
        ];
        for (name, bytes, expected) in cases {
            assert_eq!(decode_variant(&bytes), expected, "{name}");
        }
    }

    #[test]
    fn decodes_nested_lists_and_maps() {
        let inner_list = stream()
            .u32(9)
            .u32(2)
            .raw(stream().u32(2).i32(1))
            .raw(stream().u32(10).string("two"));
        let bytes = stream()
            .u32(8)
            .u32(2)
            .string("list")
            .raw(inner_list)
            .string("ok")
            .raw(stream().u32(1).u8(1))
            .0;
        let QtValue::Map(map) = decode_variant(&bytes) else {
            panic!("not a map");
        };
        assert_eq!(map["ok"], QtValue::Bool(true));
        assert_eq!(
            map["list"],
            QtValue::List(vec![QtValue::Int(1), text("two")])
        );
        // The hash type has the same layout.
        let hash = stream()
            .u32(28)
            .u32(1)
            .string("k")
            .raw(stream().u32(6).f64(2.0))
            .0;
        assert_eq!(
            decode_variant(&hash),
            QtValue::Map(BTreeMap::from([("k".to_string(), QtValue::Double(2.0))]))
        );
    }

    #[test]
    fn qt_only_types_are_named_not_guessed() {
        let cases: Vec<(Vec<u8>, &str)> = vec![
            (stream().u32(64).string("Menlo").f64(12.0).0, "QFont"),
            (
                stream()
                    .u32(67)
                    .u8(1)
                    .u16(0xFFFF)
                    .u16(0)
                    .u16(0)
                    .u16(0)
                    .u16(0)
                    .0,
                "QColor",
            ),
            (
                stream().u32(127).type_name("MyPluginType").u32(5).0,
                "MyPluginType",
            ),
            (stream().u32(999).0, "Qt type 999"),
            // A list is lost as a whole when one element cannot be read.
            (
                stream()
                    .u32(9)
                    .u32(2)
                    .raw(stream().u32(2).i32(1))
                    .raw(stream().u32(67))
                    .0,
                "QColor",
            ),
        ];
        for (bytes, name) in cases {
            assert_eq!(
                decode_variant(&bytes),
                QtValue::Unsupported(name.to_string())
            );
        }
    }

    #[test]
    fn damaged_data_never_panics() {
        let damaged = QtValue::Unsupported(DAMAGED.to_string());
        assert_eq!(decode_variant(&[]), damaged);
        assert_eq!(decode_variant(&[0, 0, 0]), damaged);
        // A string that claims more bytes than there are.
        assert_eq!(
            decode_variant(&stream().u32(10).u32(4000).u16(65).0),
            damaged
        );
        // An odd number of bytes cannot be UTF-16.
        assert_eq!(
            decode_variant(&stream().u32(10).u32(3).u8(0).u8(65).u8(0).0),
            damaged
        );
        // A list that claims four billion elements.
        assert_eq!(decode_variant(&stream().u32(9).u32(u32::MAX).0), damaged);
        // Every prefix of a valid value is either that value or reported as damaged.
        let valid = stream()
            .u32(8)
            .u32(1)
            .string("p")
            .raw(stream().u32(26).f64(1.0).f64(2.0))
            .0;
        for cut in 0..valid.len() {
            assert_eq!(decode_variant(&valid[..cut]), damaged, "cut at {cut}");
        }
        // Lists nested deeper than any real settings value.
        let mut deep = Vec::new();
        for _ in 0..(MAX_DEPTH + 5) {
            deep.extend_from_slice(&stream().u32(9).u32(1).0);
        }
        deep.extend_from_slice(&stream().u32(1).u8(1).0);
        assert_eq!(decode_variant(&deep), damaged);
    }

    #[test]
    fn decodes_date_time_settings() {
        let local = stream()
            .u32(16)
            .u8(0)
            .i64(2_461_377)
            .u32(45_296_000)
            .u8(0)
            .0;
        assert_eq!(decode_date_time(&local), text("2026-12-02T12:34:56"));
        let utc = stream()
            .u32(16)
            .u8(0)
            .i64(2_461_377)
            .u32(45_296_789)
            .u8(1)
            .0;
        assert_eq!(decode_date_time(&utc), text("2026-12-02T12:34:56.789Z"));
        let offset = stream()
            .u32(16)
            .u8(0)
            .i64(2_461_377)
            .u32(0)
            .u8(2)
            .i32(7 * 3600)
            .0;
        assert_eq!(decode_date_time(&offset), text("2026-12-02T00:00:00+07:00"));
        let negative = stream()
            .u32(16)
            .u8(0)
            .i64(2_461_377)
            .u32(0)
            .u8(2)
            .i32(-(5 * 3600 + 1800))
            .0;
        assert_eq!(
            decode_date_time(&negative),
            text("2026-12-02T00:00:00-05:30")
        );
        // Not a date-time, or cut short.
        assert_eq!(
            decode_date_time(&stream().u32(10).u8(0).string("x").0),
            QtValue::Unsupported("QDateTime".to_string())
        );
        assert_eq!(
            decode_date_time(&stream().u32(16).u8(0).i64(1).0),
            QtValue::Unsupported(DAMAGED.to_string())
        );
    }

    #[test]
    fn julian_days_convert_to_calendar_dates() {
        let cases = [
            (2_440_588, "1970-01-01"),
            (2_451_545, "2000-01-01"),
            (2_451_604, "2000-02-29"),
            (2_451_605, "2000-03-01"),
            (2_460_311, "2024-01-01"),
            (2_460_676, "2024-12-31"),
            (2_461_377, "2026-12-02"),
        ];
        for (day, expected) in cases {
            assert_eq!(date_text(day).as_deref(), Some(expected), "{day}");
        }
        assert_eq!(date_text(0), None);
        assert_eq!(time_text(0).as_deref(), Some("00:00:00"));
        assert_eq!(time_text(86_399_999).as_deref(), Some("23:59:59.999"));
        assert_eq!(time_text(u32::MAX), None);
    }
}
