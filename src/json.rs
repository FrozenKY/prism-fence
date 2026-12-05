// src/json.rs — 零外部依赖严格 RFC 8259 JSON 解析与美化序列化模块（含深度、体积与语法边界保护）
use std::collections::BTreeMap;

pub const MAX_JSON_BYTES: usize = 8 * 1024 * 1024;
pub const MAX_JSON_DEPTH: usize = 64;
pub const MAX_JSON_NODES: usize = 200_000;

#[derive(Clone, Debug, PartialEq)]
pub enum JsonVal {
    Null,
    Bool(bool),
    Num(f64),
    Str(String),
    Arr(Vec<JsonVal>),
    Obj(BTreeMap<String, JsonVal>),
}

impl JsonVal {
    pub fn as_bool(&self) -> Option<bool> {
        match self {
            JsonVal::Bool(b) => Some(*b),
            _ => None,
        }
    }

    pub fn as_f64(&self) -> Option<f64> {
        match self {
            JsonVal::Num(n) if n.is_finite() => Some(*n),
            _ => None,
        }
    }

    /// 严格整数提取（拒绝小数、NaN、Inf 与范围溢出）
    pub fn as_i32_exact(&self) -> Option<i32> {
        let n = self.as_f64()?;
        if n.fract() != 0.0 || n < (i32::MIN as f64) || n > (i32::MAX as f64) {
            return None;
        }
        Some(n as i32)
    }

    pub fn as_u32_exact(&self) -> Option<u32> {
        let n = self.as_f64()?;
        if n.fract() != 0.0 || n < 0.0 || n > (u32::MAX as f64) {
            return None;
        }
        Some(n as u32)
    }

    pub fn as_str(&self) -> Option<&str> {
        match self {
            JsonVal::Str(s) => Some(s.as_str()),
            _ => None,
        }
    }

    pub fn as_arr(&self) -> Option<&[JsonVal]> {
        match self {
            JsonVal::Arr(a) => Some(a.as_slice()),
            _ => None,
        }
    }

    pub fn as_obj(&self) -> Option<&BTreeMap<String, JsonVal>> {
        match self {
            JsonVal::Obj(o) => Some(o),
            _ => None,
        }
    }

    #[cfg(test)]
    pub fn get(&self, key: &str) -> Option<&JsonVal> {
        self.as_obj()?.get(key)
    }

    pub fn to_string_pretty(&self) -> String {
        let mut out = String::with_capacity(2048);
        self.write_pretty(&mut out, 0, 0);
        out.push('\n');
        out
    }

    fn write_pretty(&self, out: &mut String, indent: usize, depth: usize) {
        if depth > MAX_JSON_DEPTH {
            out.push_str("null");
            return;
        }
        match self {
            JsonVal::Null => out.push_str("null"),
            JsonVal::Bool(true) => out.push_str("true"),
            JsonVal::Bool(false) => out.push_str("false"),
            JsonVal::Num(n) => {
                if n.is_finite() {
                    if n.fract() == 0.0 && n.abs() <= 9_007_199_254_740_991.0 {
                        out.push_str(&format!("{}", *n as i64));
                    } else {
                        out.push_str(&format!("{:?}", n));
                    }
                } else {
                    out.push_str("null");
                }
            }
            JsonVal::Str(s) => write_escaped_str(out, s),
            JsonVal::Arr(items) => {
                if items.is_empty() {
                    out.push_str("[]");
                    return;
                }
                out.push_str("[\n");
                for (i, item) in items.iter().enumerate() {
                    push_indent(out, indent + 2);
                    item.write_pretty(out, indent + 2, depth + 1);
                    if i + 1 < items.len() {
                        out.push(',');
                    }
                    out.push('\n');
                }
                push_indent(out, indent);
                out.push(']');
            }
            JsonVal::Obj(map) => {
                if map.is_empty() {
                    out.push_str("{}");
                    return;
                }
                out.push_str("{\n");
                let len = map.len();
                for (i, (k, v)) in map.iter().enumerate() {
                    push_indent(out, indent + 2);
                    write_escaped_str(out, k);
                    out.push_str(": ");
                    v.write_pretty(out, indent + 2, depth + 1);
                    if i + 1 < len {
                        out.push(',');
                    }
                    out.push('\n');
                }
                push_indent(out, indent);
                out.push('}');
            }
        }
    }
}

fn push_indent(out: &mut String, spaces: usize) {
    for _ in 0..spaces {
        out.push(' ');
    }
}

fn write_escaped_str(out: &mut String, s: &str) {
    out.push('"');
    for ch in s.chars() {
        match ch {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\x08' => out.push_str("\\b"),
            '\x0C' => out.push_str("\\f"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if (c as u32) < 0x20 => {
                out.push_str(&format!("\\u{:04x}", c as u32));
            }
            c => out.push(c),
        }
    }
    out.push('"');
}

pub fn parse_json(src: &str) -> Result<JsonVal, String> {
    if src.len() > MAX_JSON_BYTES {
        return Err("JSON 文本超过安全体积上限".to_string());
    }
    let bytes = src.trim_start_matches('\u{feff}').as_bytes();
    let mut p = Parser {
        src: bytes,
        pos: 0,
        nodes: 0,
    };
    p.skip_ws();
    let val = p.parse_value(0)?;
    p.skip_ws();
    if p.pos != p.src.len() {
        return Err(format!("JSON 尾部存在多余字符，偏移 {}", p.pos));
    }
    Ok(val)
}

struct Parser<'a> {
    src: &'a [u8],
    pos: usize,
    nodes: usize,
}

impl<'a> Parser<'a> {
    fn skip_ws(&mut self) {
        while self.pos < self.src.len() {
            match self.src[self.pos] {
                b' ' | b'\t' | b'\r' | b'\n' => self.pos += 1,
                _ => break,
            }
        }
    }

    fn peek(&self) -> Option<u8> {
        self.src.get(self.pos).copied()
    }

    fn bump_node(&mut self) -> Result<(), String> {
        self.nodes += 1;
        if self.nodes > MAX_JSON_NODES {
            Err("JSON 节点总数超出安全上限".to_string())
        } else {
            Ok(())
        }
    }

    fn parse_value(&mut self, depth: usize) -> Result<JsonVal, String> {
        if depth > MAX_JSON_DEPTH {
            return Err("JSON 嵌套层级超出安全上限".to_string());
        }
        self.bump_node()?;
        self.skip_ws();
        let b = self.peek().ok_or_else(|| "JSON 意外结束".to_string())?;
        match b {
            b'n' => self.expect_kw(b"null", JsonVal::Null),
            b't' => self.expect_kw(b"true", JsonVal::Bool(true)),
            b'f' => self.expect_kw(b"false", JsonVal::Bool(false)),
            b'"' => self.parse_string().map(JsonVal::Str),
            b'[' => self.parse_array(depth + 1),
            b'{' => self.parse_object(depth + 1),
            b'-' | b'0'..=b'9' => self.parse_number(),
            _ => Err(format!("非法 JSON 起始字节 @ {}", self.pos)),
        }
    }

    fn expect_kw(&mut self, kw: &[u8], val: JsonVal) -> Result<JsonVal, String> {
        if self.src.get(self.pos..self.pos + kw.len()) == Some(kw) {
            self.pos += kw.len();
            Ok(val)
        } else {
            Err(format!("无效关键字 @ {}", self.pos))
        }
    }

    /// 严格按 RFC 8259 数字文法扫描，拒绝前导零、孤立小数点或非有限溢出数
    fn parse_number(&mut self) -> Result<JsonVal, String> {
        let start = self.pos;
        if self.peek() == Some(b'-') {
            self.pos += 1;
        }
        match self.peek() {
            Some(b'0') => {
                self.pos += 1;
                if matches!(self.peek(), Some(b'0'..=b'9')) {
                    return Err(format!("JSON 数字不允许前导零 @ {}", start));
                }
            }
            Some(b'1'..=b'9') => {
                self.pos += 1;
                while matches!(self.peek(), Some(b'0'..=b'9')) {
                    self.pos += 1;
                }
            }
            _ => return Err(format!("非法的负号后字符 @ {}", start)),
        }

        if self.peek() == Some(b'.') {
            self.pos += 1;
            if !matches!(self.peek(), Some(b'0'..=b'9')) {
                return Err(format!("小数点后必须紧跟数字 @ {}", self.pos));
            }
            while matches!(self.peek(), Some(b'0'..=b'9')) {
                self.pos += 1;
            }
        }

        if matches!(self.peek(), Some(b'e' | b'E')) {
            self.pos += 1;
            if matches!(self.peek(), Some(b'+' | b'-')) {
                self.pos += 1;
            }
            if !matches!(self.peek(), Some(b'0'..=b'9')) {
                return Err(format!("指数部分缺少数字 @ {}", self.pos));
            }
            while matches!(self.peek(), Some(b'0'..=b'9')) {
                self.pos += 1;
            }
        }

        let s = std::str::from_utf8(&self.src[start..self.pos])
            .map_err(|_| "数字 UTF-8 错误".to_string())?;
        let n: f64 = s
            .parse()
            .map_err(|_| format!("无法解析数字 '{}' @ {}", s, start))?;
        if !n.is_finite() {
            return Err(format!("JSON 数字超出有限浮点范围 '{}' @ {}", s, start));
        }
        Ok(JsonVal::Num(n))
    }

    fn parse_string(&mut self) -> Result<String, String> {
        if self.peek() != Some(b'"') {
            return Err(format!("期望引号 @ {}", self.pos));
        }
        self.pos += 1;
        let mut out = String::new();
        while self.pos < self.src.len() {
            let b = self.src[self.pos];
            if b == b'"' {
                self.pos += 1;
                return Ok(out);
            }
            if b < 0x20 {
                return Err(format!("字符串内包含未转义控制字符 0x{:02X} @ {}", b, self.pos));
            }
            if b == b'\\' {
                self.pos += 1;
                let esc = *self
                    .src
                    .get(self.pos)
                    .ok_or_else(|| "转义序列未闭合".to_string())?;
                self.pos += 1;
                match esc {
                    b'"' => out.push('"'),
                    b'\\' => out.push('\\'),
                    b'/' => out.push('/'),
                    b'b' => out.push('\x08'),
                    b'f' => out.push('\x0C'),
                    b'n' => out.push('\n'),
                    b'r' => out.push('\r'),
                    b't' => out.push('\t'),
                    b'u' => {
                        let u1 = self.read_hex4()?;
                        if (0xD800..=0xDBFF).contains(&u1) {
                            if self.src.get(self.pos..self.pos + 2) != Some(b"\\u") {
                                return Err("UTF-16 高代理缺少低代理对".to_string());
                            }
                            self.pos += 2;
                            let u2 = self.read_hex4()?;
                            if !(0xDC00..=0xDFFF).contains(&u2) {
                                return Err("无效的 UTF-16 低代理码元".to_string());
                            }
                            let cp = 0x10000 + (((u1 as u32 - 0xD800) << 10) | (u2 as u32 - 0xDC00));
                            let ch = char::from_u32(cp).ok_or_else(|| "非法码点".to_string())?;
                            out.push(ch);
                        } else if (0xDC00..=0xDFFF).contains(&u1) {
                            return Err("孤立的 UTF-16 低代理码元".to_string());
                        } else {
                            let ch =
                                char::from_u32(u1 as u32).ok_or_else(|| "非法码点".to_string())?;
                            out.push(ch);
                        }
                    }
                    _ => return Err(format!("未知转义字符 '\\{}'", esc as char)),
                }
            } else {
                let start = self.pos;
                while self.pos < self.src.len()
                    && self.src[self.pos] >= 0x20
                    && self.src[self.pos] != b'"'
                    && self.src[self.pos] != b'\\'
                {
                    self.pos += 1;
                }
                let chunk = std::str::from_utf8(&self.src[start..self.pos])
                    .map_err(|_| format!("字符串包含非法 UTF-8 @ {}", start))?;
                out.push_str(chunk);
            }
        }
        Err("字符串缺少闭合引号".to_string())
    }

    fn read_hex4(&mut self) -> Result<u16, String> {
        let slice = self
            .src
            .get(self.pos..self.pos + 4)
            .ok_or_else(|| "\\uXXXX 长度不足".to_string())?;
        if !slice.iter().all(|b| b.is_ascii_hexdigit()) {
            return Err(format!("\\uXXXX 包含非十六进制字符 @ {}", self.pos));
        }
        let s = std::str::from_utf8(slice).map_err(|_| "\\uXXXX 非 ASCII".to_string())?;
        let v = u16::from_str_radix(s, 16).map_err(|_| format!("非法十六进制: {}", s))?;
        self.pos += 4;
        Ok(v)
    }

    fn parse_array(&mut self, depth: usize) -> Result<JsonVal, String> {
        self.pos += 1;
        self.skip_ws();
        let mut items = Vec::new();
        if self.peek() == Some(b']') {
            self.pos += 1;
            return Ok(JsonVal::Arr(items));
        }
        loop {
            items.push(self.parse_value(depth)?);
            self.skip_ws();
            match self.peek() {
                Some(b',') => {
                    self.pos += 1;
                    self.skip_ws();
                }
                Some(b']') => {
                    self.pos += 1;
                    break;
                }
                _ => return Err(format!("数组缺少 ',' 或 ']' @ {}", self.pos)),
            }
        }
        Ok(JsonVal::Arr(items))
    }

    fn parse_object(&mut self, depth: usize) -> Result<JsonVal, String> {
        self.pos += 1;
        self.skip_ws();
        let mut map = BTreeMap::new();
        if self.peek() == Some(b'}') {
            self.pos += 1;
            return Ok(JsonVal::Obj(map));
        }
        loop {
            self.skip_ws();
            let key = self.parse_string()?;
            self.skip_ws();
            if self.peek() != Some(b':') {
                return Err(format!("对象键 '{}' 后缺少 ':' @ {}", key, self.pos));
            }
            self.pos += 1;
            let val = self.parse_value(depth)?;
            if map.insert(key.clone(), val).is_some() {
                return Err(format!("JSON 对象中存在重复键 '{}'", key));
            }
            self.skip_ws();
            match self.peek() {
                Some(b',') => {
                    self.pos += 1;
                }
                Some(b'}') => {
                    self.pos += 1;
                    break;
                }
                _ => return Err(format!("对象缺少 ',' 或 '}}' @ {}", self.pos)),
            }
        }
        Ok(JsonVal::Obj(map))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_json_roundtrip_chinese_and_paths() {
        let mut obj = BTreeMap::new();
        obj.insert("title".to_string(), JsonVal::Str("AI智能体与大模型".to_string()));
        obj.insert(
            "path".to_string(),
            JsonVal::Str(r"C:\Users\demo\Desktop\测试文件.lnk".to_string()),
        );
        obj.insert("opacity".to_string(), JsonVal::Num(82.0));
        obj.insert("tiny".to_string(), JsonVal::Num(1e-10));
        obj.insert("locked".to_string(), JsonVal::Bool(false));
        obj.insert(
            "items".to_string(),
            JsonVal::Arr(vec![
                JsonVal::Str("a\nb\t\"quote\"".to_string()),
                JsonVal::Null,
            ]),
        );
        let root = JsonVal::Obj(obj);
        let text = root.to_string_pretty();
        let parsed = parse_json(&text).expect("parse should succeed");
        assert_eq!(root, parsed);
    }

    #[test]
    fn test_json_utf16_surrogate_pair_and_rejections() {
        let raw = r#"{"icon": "\uD83D\uDE80 Prism"}"#;
        let parsed = parse_json(raw).expect("surrogate parse");
        assert_eq!(parsed.get("icon").and_then(|v| v.as_str()), Some("🚀 Prism"));

        assert!(parse_json(r#"{"bad_num": 01}"#).is_err());
        assert!(parse_json(r#"{"dup": 1, "dup": 2}"#).is_err());
        assert!(parse_json("{\"ctrl\": \"\x01\"}").is_err());
    }
}
