use std::collections::BTreeMap;

use crate::error::{Error, Result};

/// Minimal XML plist value representation supporting `hdiutil` and `diskutil` output.
#[derive(Clone, Debug, PartialEq)]
pub enum PlistValue {
    Dict(BTreeMap<String, PlistValue>),
    Array(Vec<PlistValue>),
    String(String),
    Integer(i64),
    Real(f64),
    Bool(bool),
    Data(String),
    Date(String),
}

impl PlistValue {
    pub fn as_dict(&self) -> Option<&BTreeMap<String, PlistValue>> {
        match self {
            PlistValue::Dict(d) => Some(d),
            _ => None,
        }
    }

    pub fn as_array(&self) -> Option<&[PlistValue]> {
        match self {
            PlistValue::Array(a) => Some(a),
            _ => None,
        }
    }

    pub fn as_str(&self) -> Option<&str> {
        match self {
            PlistValue::String(s) => Some(s.as_str()),
            _ => None,
        }
    }

    pub fn as_bool(&self) -> Option<bool> {
        match self {
            PlistValue::Bool(b) => Some(*b),
            _ => None,
        }
    }

    pub fn as_u64(&self) -> Option<u64> {
        match self {
            PlistValue::Integer(n) if *n >= 0 => Some(*n as u64),
            _ => None,
        }
    }

    pub fn get(&self, key: &str) -> Option<&PlistValue> {
        self.as_dict().and_then(|d| d.get(key))
    }
}

pub fn parse_plist(xml: &str) -> Result<PlistValue> {
    let mut parser = Parser {
        input: xml,
        pos: 0,
    };
    parser.skip_prolog();
    let root_tag = parser.read_open_tag()?;
    if root_tag != "plist" {
        return Err(Error::Plist(format!("expected <plist>, got <{root_tag}>")));
    }
    parser.skip_ws_and_comments();
    let value = parser.parse_value()?;
    parser.skip_ws_and_comments();
    Ok(value)
}

struct Parser<'a> {
    input: &'a str,
    pos: usize,
}

impl<'a> Parser<'a> {
    fn rest(&self) -> &'a str {
        &self.input[self.pos..]
    }

    fn skip_ws(&mut self) {
        let bytes = self.input.as_bytes();
        while self.pos < bytes.len() && bytes[self.pos].is_ascii_whitespace() {
            self.pos += 1;
        }
    }

    fn skip_ws_and_comments(&mut self) {
        loop {
            self.skip_ws();
            if self.rest().starts_with("<!--") {
                if let Some(end) = self.rest().find("-->") {
                    self.pos += end + 3;
                    continue;
                }
            }
            break;
        }
    }

    fn skip_prolog(&mut self) {
        if self.rest().starts_with('\u{feff}') {
            self.pos += '\u{feff}'.len_utf8();
        }
        loop {
            self.skip_ws_and_comments();
            if self.rest().starts_with("<?") {
                if let Some(end) = self.rest().find("?>") {
                    self.pos += end + 2;
                    continue;
                }
            } else if self.rest().starts_with("<!DOCTYPE") {
                if let Some(end) = self.rest().find('>') {
                    self.pos += end + 1;
                    continue;
                }
            }
            break;
        }
    }

    fn read_tag_raw(&mut self) -> Result<(String, bool, bool)> {
        self.skip_ws_and_comments();
        if !self.rest().starts_with('<') {
            return Err(Error::Plist("expected '<'".to_string()));
        }
        self.pos += 1;
        let is_close = if self.rest().starts_with('/') {
            self.pos += 1;
            true
        } else {
            false
        };
        let end = self
            .rest()
            .find('>')
            .ok_or_else(|| Error::Plist("unterminated tag".to_string()))?;
        let raw = &self.rest()[..end];
        self.pos += end + 1;
        let (content, self_closing) = if let Some(stripped) = raw.strip_suffix('/') {
            (stripped.trim(), true)
        } else {
            (raw.trim(), false)
        };
        let name = content
            .split_ascii_whitespace()
            .next()
            .unwrap_or("")
            .to_string();
        Ok((name, is_close, self_closing))
    }

    fn read_open_tag(&mut self) -> Result<String> {
        let (name, is_close, _) = self.read_tag_raw()?;
        if is_close {
            return Err(Error::Plist(format!("unexpected closing tag </{name}>")));
        }
        Ok(name)
    }

    fn read_text_until_close(&mut self, tag: &str) -> Result<String> {
        let close = format!("</{tag}>");
        let idx = self
            .rest()
            .find(&close)
            .ok_or_else(|| Error::Plist(format!("missing {close}")))?;
        let text = self.rest()[..idx].to_string();
        self.pos += idx + close.len();
        Ok(unescape_xml(&text))
    }

    fn parse_value(&mut self) -> Result<PlistValue> {
        let (name, is_close, self_closing) = self.read_tag_raw()?;
        if is_close {
            return Err(Error::Plist(format!("unexpected closing tag </{name}>")));
        }
        match name.as_str() {
            "true" => Ok(PlistValue::Bool(true)),
            "false" => Ok(PlistValue::Bool(false)),
            "string" => {
                if self_closing {
                    Ok(PlistValue::String(String::new()))
                } else {
                    Ok(PlistValue::String(self.read_text_until_close("string")?))
                }
            }
            "integer" => {
                let text = self.read_text_until_close("integer")?;
                let num = text
                    .trim()
                    .parse::<i64>()
                    .map_err(|_| Error::Plist(format!("invalid integer '{text}'")))?;
                Ok(PlistValue::Integer(num))
            }
            "real" => {
                let text = self.read_text_until_close("real")?;
                let num = text
                    .trim()
                    .parse::<f64>()
                    .map_err(|_| Error::Plist(format!("invalid real '{text}'")))?;
                Ok(PlistValue::Real(num))
            }
            "data" => {
                if self_closing {
                    Ok(PlistValue::Data(String::new()))
                } else {
                    Ok(PlistValue::Data(self.read_text_until_close("data")?))
                }
            }
            "date" => Ok(PlistValue::Date(self.read_text_until_close("date")?)),
            "array" => {
                let mut items = Vec::new();
                if self_closing {
                    return Ok(PlistValue::Array(items));
                }
                loop {
                    self.skip_ws_and_comments();
                    if self.rest().starts_with("</array>") {
                        self.pos += "</array>".len();
                        break;
                    }
                    items.push(self.parse_value()?);
                }
                Ok(PlistValue::Array(items))
            }
            "dict" => {
                let mut map = BTreeMap::new();
                if self_closing {
                    return Ok(PlistValue::Dict(map));
                }
                loop {
                    self.skip_ws_and_comments();
                    if self.rest().starts_with("</dict>") {
                        self.pos += "</dict>".len();
                        break;
                    }
                    let key_tag = self.read_open_tag()?;
                    if key_tag != "key" {
                        return Err(Error::Plist(format!("expected <key>, got <{key_tag}>")));
                    }
                    let key = self.read_text_until_close("key")?;
                    let value = self.parse_value()?;
                    map.insert(key, value);
                }
                Ok(PlistValue::Dict(map))
            }
            other => Err(Error::Plist(format!("unsupported tag <{other}>"))),
        }
    }
}

fn unescape_xml(input: &str) -> String {
    if !input.contains('&') {
        return input.to_string();
    }
    let mut out = String::with_capacity(input.len());
    let mut rest = input;
    while let Some(amp) = rest.find('&') {
        out.push_str(&rest[..amp]);
        let after = &rest[amp + 1..];
        if let Some(semi) = after.find(';') {
            let entity = &after[..semi];
            match entity {
                "lt" => out.push('<'),
                "gt" => out.push('>'),
                "amp" => out.push('&'),
                "quot" => out.push('"'),
                "apos" => out.push('\''),
                _ if entity.starts_with("#x") || entity.starts_with("#X") => {
                    if let Ok(code) = u32::from_str_radix(&entity[2..], 16) {
                        if let Some(ch) = char::from_u32(code) {
                            out.push(ch);
                        }
                    }
                }
                _ if entity.starts_with('#') => {
                    if let Ok(code) = entity[1..].parse::<u32>() {
                        if let Some(ch) = char::from_u32(code) {
                            out.push(ch);
                        }
                    }
                }
                _ => {
                    out.push('&');
                    out.push_str(entity);
                    out.push(';');
                }
            }
            rest = &after[semi + 1..];
        } else {
            out.push('&');
            rest = after;
        }
    }
    out.push_str(rest);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_hdiutil_attach_plist() {
        let xml = r#"<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
    <key>system-entities</key>
    <array>
        <dict>
            <key>dev-entry</key>
            <string>/dev/disk5</string>
            <key>mount-point</key>
            <string>/Volumes/CCCOMA_X64FRE_EN-US_DV9</string>
            <key>volume-kind</key>
            <string>udf</string>
        </dict>
    </array>
</dict>
</plist>"#;
        let parsed = parse_plist(xml).unwrap();
        let entities = parsed.get("system-entities").unwrap().as_array().unwrap();
        assert_eq!(entities.len(), 1);
        assert_eq!(
            entities[0].get("mount-point").unwrap().as_str(),
            Some("/Volumes/CCCOMA_X64FRE_EN-US_DV9")
        );
    }

    #[test]
    fn parses_diskutil_info_fields() {
        let xml = r#"<plist version="1.0"><dict>
            <key>DeviceIdentifier</key><string>disk4</string>
            <key>TotalSize</key><integer>31457280000</integer>
            <key>Internal</key><false/>
            <key>Writable</key><true/>
            <key>MediaName</key><string>USB &amp; Flash</string>
            <key>Empty</key><string/>
        </dict></plist>"#;
        let parsed = parse_plist(xml).unwrap();
        assert_eq!(parsed.get("DeviceIdentifier").unwrap().as_str(), Some("disk4"));
        assert_eq!(parsed.get("TotalSize").unwrap().as_u64(), Some(31_457_280_000));
        assert_eq!(parsed.get("Internal").unwrap().as_bool(), Some(false));
        assert_eq!(parsed.get("Writable").unwrap().as_bool(), Some(true));
        assert_eq!(parsed.get("MediaName").unwrap().as_str(), Some("USB & Flash"));
        assert_eq!(parsed.get("Empty").unwrap().as_str(), Some(""));
    }
}
