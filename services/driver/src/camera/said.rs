//! Reads what a program says about its camera. Every mistake is a sentence that
//! says what is needed instead.

use alloc::{format, string::String, vec::Vec};
use core::ops::RangeInclusive;
use evolos_camera::{
    described::{Head, Layout, Mark, Sign},
    descriptor::Way,
};
use evolos_protocol::{CameraMode, MAX_MODES, MAX_TRANSFER, PictureFormat};
use evolos_script::Value;

/// Most bytes in front of the content of a packet.
const LONGEST_HEAD: i64 = 1024;
const LONGEST_SIGN: usize = 16;

/// What `begin` returns.
pub struct Said {
    interface: Option<u8>,
    setting: Option<u8>,
    endpoint: Option<u8>,
    /// Most bytes in one go, only for the kind bulk. 0 if a short packet ends it.
    pub payload: u32,
    pub layout: Layout,
}

/// An object of the program.
struct Fields<'a> {
    of: &'a str,
    all: Vec<(String, Value)>,
}

impl<'a> Fields<'a> {
    fn read(of: &'a str, value: &Value, known: &[&str]) -> Result<Fields<'a>, String> {
        let names = known.join(", ");
        let Some(object) = value.as_object() else {
            return Err(format!("{of} has to be an object with {names}."));
        };
        let all = object.entries();
        if let Some((name, _)) = all.iter().find(|(name, _)| !known.contains(&&**name)) {
            return Err(format!("{of} has no {name}, only {names}."));
        }
        Ok(Fields { of, all })
    }

    fn get(&self, name: &str) -> Option<&Value> {
        let mut all = self.all.iter().filter(|(_, value)| !value.is_nothing());
        Some(&all.find(|(other, _)| other == name)?.1)
    }

    fn wrong<T>(&self, name: &str, needed: &str) -> Result<T, String> {
        let value = self.get(name).unwrap_or(&Value::Undefined).text();
        let value: String = value.chars().take(40).collect();
        let of = self.of;
        Err(format!("{of} needs {needed} for {name}, not {value}."))
    }

    fn whole(&self, name: &str, range: RangeInclusive<i64>) -> Result<Option<i64>, String> {
        let Some(value) = self.get(name) else {
            return Ok(None);
        };
        let fits = |number: &f64| (*number as i64) as f64 == *number;
        let number = value.as_number().filter(fits).map(|number| number as i64);
        if let Some(number) = number.filter(|number| range.contains(number)) {
            return Ok(Some(number));
        }
        let (first, last) = range.into_inner();
        self.wrong(name, &format!("a whole number from {first} to {last}"))
    }

    fn byte(&self, name: &str) -> Result<Option<u8>, String> {
        Ok(self.whole(name, 0..=0xFF)?.map(|number| number as u8))
    }

    fn bytes(&self, name: &str, most: usize) -> Result<Option<Vec<u8>>, String> {
        let Some(value) = self.get(name) else {
            return Ok(None);
        };
        let byte = |value: Value| {
            let number = value.as_number()?;
            (f64::from(number as u8) == number).then_some(number as u8)
        };
        let list = value.as_list().filter(|list| list.len() <= most);
        match list.and_then(|list| list.items().into_iter().map(byte).collect()) {
            Some(bytes) => Ok(Some(bytes)),
            None => self.wrong(name, &format!("a list of up to {most} bytes")),
        }
    }

    fn head(&self) -> Result<Option<Head>, String> {
        let Some(value) = self.get("head") else {
            return Ok(None);
        };
        if value.as_object().is_none() {
            let bytes = self.whole("head", 0..=LONGEST_HEAD)?;
            return Ok(bytes.map(|bytes| Head::Bytes(bytes as usize)));
        }
        let head = Fields::read("head", value, &["byte"])?;
        head.place().map(|place| Some(Head::SaidAt(place)))
    }

    /// The place of a byte in the packet.
    fn place(&self) -> Result<usize, String> {
        match self.whole("byte", 0..=LONGEST_HEAD)? {
            Some(place) => Ok(place as usize),
            None => self.wrong("byte", "the place in the packet"),
        }
    }

    fn bits(&self) -> Result<u8, String> {
        match self.byte("mask")? {
            Some(bits) if bits != 0 => Ok(bits),
            _ => self.wrong("mask", "bits from 1 to 255"),
        }
    }

    fn mark(&self, name: &str) -> Result<Option<Mark>, String> {
        let Some(value) = self.get(name) else {
            return Ok(None);
        };
        let mark = Fields::read(name, value, &["byte", "mask", "bytes", "head"])?;
        let sign = match mark.bytes("bytes", LONGEST_SIGN)? {
            Some(bytes) if !bytes.is_empty() => Sign::Bytes(bytes),
            _ => Sign::Bits(mark.bits()?),
        };
        Ok(Some(Mark {
            place: mark.place()?,
            sign,
            head: mark.head()?,
        }))
    }
}

impl Said {
    pub fn read(value: &Value) -> Result<Said, String> {
        let known = [
            "interface",
            "setting",
            "endpoint",
            "payload",
            "head",
            "first",
            "last",
            "turn",
            "error",
            "before",
        ];
        let said = Fields::read("What begin returns", value, &known)?;
        let turn = match said.get("turn") {
            Some(value) => {
                let turn = Fields::read("turn", value, &["byte", "mask"])?;
                Some((turn.place()?, turn.bits()?))
            }
            None => None,
        };
        Ok(Said {
            interface: said.byte("interface")?,
            setting: said.byte("setting")?,
            endpoint: said.byte("endpoint")?,
            payload: said.whole("payload", 0..=u32::MAX.into())?.unwrap_or(0) as u32,
            layout: Layout {
                head: said.head()?.unwrap_or(Head::Bytes(0)),
                first: said.mark("first")?,
                last: said.mark("last")?,
                turn,
                error: said.mark("error")?,
                before: said.bytes("before", MAX_TRANSFER)?.unwrap_or_default(),
            },
        })
    }

    /// The widest way that fits to what the program says.
    pub fn choose(&self, ways: &[Way]) -> Result<Way, String> {
        let fits = |way: &&Way| {
            self.interface.is_none_or(|it| it == way.interface)
                && self.setting.is_none_or(|it| it == way.setting)
                && self.endpoint.is_none_or(|it| it == way.endpoint)
        };
        let way = ways.iter().filter(fits).max_by_key(|way| way.bytes);
        way.copied()
            .ok_or_else(|| format!("begin returns no way of this device. {}", list(ways)))
    }
}

/// Where a device can send pictures.
pub fn list(ways: &[Way]) -> String {
    let one = |way: &Way| {
        let kind = match way.is_isochronous {
            true => "isochronous",
            false => "bulk",
        };
        format!(
            "interface {} setting {} endpoint 0x{:02X} ({kind}, {} bytes)",
            way.interface, way.setting, way.endpoint, way.bytes
        )
    };
    match ways {
        [] => "This device has no endpoint for pictures.".into(),
        ways => {
            let ways: Vec<String> = ways.iter().map(one).collect();
            format!("Pictures can come from: {}.", ways.join(", "))
        }
    }
}

pub fn modes(value: &Value) -> Result<Vec<CameraMode>, String> {
    let list = value
        .as_list()
        .filter(|it| (1..=MAX_MODES).contains(&it.len()));
    let Some(list) = list else {
        return Err(format!(
            "camera.modes needs a list of 1 to {MAX_MODES} modes, such as \
             [{{ width: 640, height: 480, format: \"yuy2\", rate: 30 }}]."
        ));
    };
    list.items().iter().map(mode).collect()
}

fn mode(value: &Value) -> Result<CameraMode, String> {
    let mode = Fields::read("A mode", value, &["width", "height", "format", "rate"])?;
    let side = |name| match mode.whole(name, 1..=u16::MAX.into())? {
        Some(side) => Ok(side as u16),
        None => mode.wrong(name, "the number of points"),
    };
    let format = match mode.get("format").and_then(Value::as_text) {
        Some("yuy2") => PictureFormat::Yuy2,
        Some("nv12") => PictureFormat::Nv12,
        Some("jpeg") => PictureFormat::Jpeg,
        _ => return mode.wrong("format", "\"yuy2\", \"nv12\" or \"jpeg\""),
    };
    let mode = CameraMode {
        width: side("width")?,
        height: side("height")?,
        format,
        rate: mode.byte("rate")?.unwrap_or(0),
    };
    if mode.is_usable() {
        return Ok(mode);
    }
    let CameraMode { width, height, .. } = mode;
    Err(format!(
        "A picture with {width} x {height} points is too large, or its sides are not even."
    ))
}
