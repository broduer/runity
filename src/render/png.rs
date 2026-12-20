//! Minimal PNG codec: stored-block encoder and a non-interlaced 8-bit decoder
//! supporting stored, fixed-Huffman and dynamic-Huffman DEFLATE streams.

const SIGNATURE: [u8; 8] = [137, 80, 78, 71, 13, 10, 26, 10];

fn crc32(bytes: &[u8]) -> u32 {
    let mut crc = 0xFFFF_FFFFu32;
    for &b in bytes {
        crc ^= b as u32;
        for _ in 0..8 {
            let mask = (crc & 1).wrapping_neg();
            crc = (crc >> 1) ^ (0xEDB8_8320 & mask);
        }
    }
    !crc
}

fn adler32(bytes: &[u8]) -> u32 {
    let mut a = 1u32;
    let mut b = 0u32;
    for &byte in bytes {
        a = (a + byte as u32) % 65521;
        b = (b + a) % 65521;
    }
    (b << 16) | a
}

fn write_chunk(out: &mut Vec<u8>, kind: &[u8; 4], data: &[u8]) {
    out.extend_from_slice(&(data.len() as u32).to_be_bytes());
    let mut crc_input = Vec::with_capacity(4 + data.len());
    crc_input.extend_from_slice(kind);
    crc_input.extend_from_slice(data);
    out.extend_from_slice(&crc_input);
    out.extend_from_slice(&crc32(&crc_input).to_be_bytes());
}

/// Encodes RGBA8 pixels (row-major, top row first) as a PNG file.
pub fn encode_rgba(width: usize, height: usize, pixels: &[[u8; 4]]) -> Result<Vec<u8>, String> {
    if width == 0 || height == 0 {
        return Err("PNG dimensions must be positive".to_string());
    }
    if pixels.len() != width * height {
        return Err(format!(
            "PNG pixel count {} does not match {}x{}",
            pixels.len(),
            width,
            height
        ));
    }
    if width > 1_000_000 || height > 1_000_000 {
        return Err("PNG dimensions are too large".to_string());
    }
    // Raw scanlines: one filter byte (0 = None) followed by RGBA bytes.
    let mut raw = Vec::with_capacity(height * (1 + width * 4));
    for y in 0..height {
        raw.push(0);
        for x in 0..width {
            raw.extend_from_slice(&pixels[y * width + x]);
        }
    }
    // zlib stream with stored DEFLATE blocks.
    let mut zlib = Vec::with_capacity(raw.len() + raw.len() / 65535 * 5 + 16);
    zlib.push(0x78);
    zlib.push(0x01);
    let mut chunks = raw.chunks(65535).peekable();
    if raw.is_empty() {
        zlib.extend_from_slice(&[1, 0, 0, 0xFF, 0xFF]);
    }
    while let Some(chunk) = chunks.next() {
        let last = chunks.peek().is_none();
        zlib.push(if last { 1 } else { 0 });
        let len = chunk.len() as u16;
        zlib.extend_from_slice(&len.to_le_bytes());
        zlib.extend_from_slice(&(!len).to_le_bytes());
        zlib.extend_from_slice(chunk);
    }
    zlib.extend_from_slice(&adler32(&raw).to_be_bytes());

    let mut out = Vec::with_capacity(zlib.len() + 64);
    out.extend_from_slice(&SIGNATURE);
    let mut ihdr = Vec::with_capacity(13);
    ihdr.extend_from_slice(&(width as u32).to_be_bytes());
    ihdr.extend_from_slice(&(height as u32).to_be_bytes());
    ihdr.extend_from_slice(&[8, 6, 0, 0, 0]); // 8-bit RGBA, no interlace
    write_chunk(&mut out, b"IHDR", &ihdr);
    write_chunk(&mut out, b"IDAT", &zlib);
    write_chunk(&mut out, b"IEND", &[]);
    Ok(out)
}

struct BitReader<'a> {
    data: &'a [u8],
    byte: usize,
    bit: u8,
}

impl<'a> BitReader<'a> {
    fn new(data: &'a [u8]) -> Self {
        Self {
            data,
            byte: 0,
            bit: 0,
        }
    }

    fn read_bit(&mut self) -> Result<u32, String> {
        if self.byte >= self.data.len() {
            return Err("unexpected end of DEFLATE stream".to_string());
        }
        let b = (self.data[self.byte] >> self.bit) & 1;
        self.bit += 1;
        if self.bit == 8 {
            self.bit = 0;
            self.byte += 1;
        }
        Ok(b as u32)
    }

    fn read_bits(&mut self, n: u32) -> Result<u32, String> {
        if n > 24 {
            return Err("invalid bit count".to_string());
        }
        let mut v = 0u32;
        for i in 0..n {
            v |= self.read_bit()? << i;
        }
        Ok(v)
    }

    fn align_byte(&mut self) {
        if self.bit != 0 {
            self.bit = 0;
            self.byte += 1;
        }
    }

    fn read_u16_le(&mut self) -> Result<u16, String> {
        let lo = self.read_bits(8)? as u16;
        let hi = self.read_bits(8)? as u16;
        Ok(lo | (hi << 8))
    }
}

struct Huffman {
    /// Key = (length << 16) | canonical_code (MSB-first).
    map: std::collections::HashMap<u32, u16>,
    max_len: u8,
}

impl Huffman {
    fn from_lengths(lengths: &[u8]) -> Result<Huffman, String> {
        let mut counts = [0u16; 16];
        for &l in lengths {
            if l > 15 {
                return Err("Huffman code length exceeds 15".to_string());
            }
            if l > 0 {
                counts[l as usize] += 1;
            }
        }
        // Check for oversubscribed code.
        let mut left: i32 = 1;
        for bits in 1..=15 {
            left = (left << 1) - counts[bits] as i32;
            if left < 0 {
                return Err("oversubscribed Huffman tree".to_string());
            }
        }
        let mut next_code = [0u32; 16];
        let mut code = 0u32;
        for bits in 1..=15 {
            code = (code + counts[bits - 1] as u32) << 1;
            next_code[bits] = code;
        }
        let mut map = std::collections::HashMap::new();
        let mut max_len = 0u8;
        for (symbol, &len) in lengths.iter().enumerate() {
            if len > 0 {
                let c = next_code[len as usize];
                next_code[len as usize] += 1;
                map.insert(((len as u32) << 16) | c, symbol as u16);
                max_len = max_len.max(len);
            }
        }
        if map.is_empty() {
            return Err("empty Huffman tree".to_string());
        }
        Ok(Huffman { map, max_len })
    }

    fn decode(&self, reader: &mut BitReader) -> Result<u16, String> {
        let mut code = 0u32;
        for len in 1..=self.max_len {
            code = (code << 1) | reader.read_bit()?;
            if let Some(&sym) = self.map.get(&(((len as u32) << 16) | code)) {
                return Ok(sym);
            }
        }
        Err("invalid Huffman code".to_string())
    }
}

fn fixed_tables() -> Result<(Huffman, Huffman), String> {
    let mut lit = [0u8; 288];
    for (i, l) in lit.iter_mut().enumerate() {
        *l = match i {
            0..=143 => 8,
            144..=255 => 9,
            256..=279 => 7,
            _ => 8,
        };
    }
    let dist = [5u8; 32];
    Ok((Huffman::from_lengths(&lit)?, Huffman::from_lengths(&dist)?))
}

fn dynamic_tables(reader: &mut BitReader) -> Result<(Huffman, Huffman), String> {
    let hlit = reader.read_bits(5)? as usize + 257;
    let hdist = reader.read_bits(5)? as usize + 1;
    let hclen = reader.read_bits(4)? as usize + 4;
    if hlit > 286 || hdist > 30 {
        return Err("invalid dynamic Huffman header".to_string());
    }
    const ORDER: [usize; 19] = [
        16, 17, 18, 0, 8, 7, 9, 6, 10, 5, 11, 4, 12, 3, 13, 2, 14, 1, 15,
    ];
    let mut cl_lengths = [0u8; 19];
    for &idx in ORDER.iter().take(hclen) {
        cl_lengths[idx] = reader.read_bits(3)? as u8;
    }
    let cl_tree = Huffman::from_lengths(&cl_lengths)?;
    let total = hlit + hdist;
    let mut lengths: Vec<u8> = Vec::with_capacity(total);
    while lengths.len() < total {
        let sym = cl_tree.decode(reader)?;
        match sym {
            0..=15 => lengths.push(sym as u8),
            16 => {
                let prev = *lengths
                    .last()
                    .ok_or_else(|| "repeat with no previous length".to_string())?;
                let repeat = reader.read_bits(2)? as usize + 3;
                if lengths.len() + repeat > total {
                    return Err("code length repeat overflows table".to_string());
                }
                for _ in 0..repeat {
                    lengths.push(prev);
                }
            }
            17 => {
                let repeat = reader.read_bits(3)? as usize + 3;
                if lengths.len() + repeat > total {
                    return Err("code length repeat overflows table".to_string());
                }
                lengths.extend(std::iter::repeat(0u8).take(repeat));
            }
            18 => {
                let repeat = reader.read_bits(7)? as usize + 11;
                if lengths.len() + repeat > total {
                    return Err("code length repeat overflows table".to_string());
                }
                lengths.extend(std::iter::repeat(0u8).take(repeat));
            }
            _ => return Err("invalid code length symbol".to_string()),
        }
    }
    // The end-of-block symbol must exist.
    if lengths.get(256).copied().unwrap_or(0) == 0 {
        return Err("dynamic Huffman table has no end-of-block code".to_string());
    }
    let lit = Huffman::from_lengths(&lengths[..hlit])?;
    let dist = Huffman::from_lengths(&lengths[hlit..])?;
    Ok((lit, dist))
}

fn inflate_zlib(data: &[u8], max_output: usize) -> Result<Vec<u8>, String> {
    if data.len() < 6 {
        return Err("zlib stream is too short".to_string());
    }
    let cmf = data[0];
    let flg = data[1];
    if cmf & 0x0F != 8 {
        return Err("unsupported zlib compression method".to_string());
    }
    if cmf >> 4 > 7 {
        return Err("invalid zlib window size".to_string());
    }
    if ((cmf as u16) * 256 + flg as u16) % 31 != 0 {
        return Err("invalid zlib header checksum".to_string());
    }
    let mut start = 2;
    if flg & 0x20 != 0 {
        start += 4; // preset dictionary id
        if data.len() < start + 4 {
            return Err("truncated zlib dictionary id".to_string());
        }
    }
    let end = data.len().saturating_sub(4);
    if start > end {
        return Err("zlib stream is too short".to_string());
    }
    let mut reader = BitReader::new(&data[start..end]);
    let mut out: Vec<u8> = Vec::new();
    loop {
        let final_block = reader.read_bit()? == 1;
        let btype = reader.read_bits(2)?;
        match btype {
            0 => {
                reader.align_byte();
                let len = reader.read_u16_le()? as usize;
                let nlen = reader.read_u16_le()? as usize;
                if len != (!nlen & 0xFFFF) {
                    return Err("corrupt stored block length".to_string());
                }
                if out.len() + len > max_output {
                    return Err("inflated data exceeds size limit".to_string());
                }
                for _ in 0..len {
                    out.push(reader.read_bits(8)? as u8);
                }
            }
            1 | 2 => {
                let (lit_tree, dist_tree) = if btype == 1 {
                    fixed_tables()?
                } else {
                    dynamic_tables(&mut reader)?
                };
                const LEN_BASE: [u16; 29] = [
                    3, 4, 5, 6, 7, 8, 9, 10, 11, 13, 15, 17, 19, 23, 27, 31, 35, 43, 51, 59, 67,
                    83, 99, 115, 131, 163, 195, 227, 258,
                ];
                const LEN_EXTRA: [u32; 29] = [
                    0, 0, 0, 0, 0, 0, 0, 0, 1, 1, 1, 1, 2, 2, 2, 2, 3, 3, 3, 3, 4, 4, 4, 4, 5, 5,
                    5, 5, 0,
                ];
                const DIST_BASE: [u16; 30] = [
                    1, 2, 3, 4, 5, 7, 9, 13, 17, 25, 33, 49, 65, 97, 129, 193, 257, 385, 513, 769,
                    1025, 1537, 2049, 3073, 4097, 6145, 8193, 12289, 16385, 24577,
                ];
                const DIST_EXTRA: [u32; 30] = [
                    0, 0, 0, 0, 1, 1, 2, 2, 3, 3, 4, 4, 5, 5, 6, 6, 7, 7, 8, 8, 9, 9, 10, 10, 11,
                    11, 12, 12, 13, 13,
                ];
                loop {
                    let sym = lit_tree.decode(&mut reader)?;
                    if sym < 256 {
                        if out.len() + 1 > max_output {
                            return Err("inflated data exceeds size limit".to_string());
                        }
                        out.push(sym as u8);
                    } else if sym == 256 {
                        break;
                    } else if sym <= 285 {
                        let idx = (sym - 257) as usize;
                        let len =
                            LEN_BASE[idx] as usize + reader.read_bits(LEN_EXTRA[idx])? as usize;
                        let dsym = dist_tree.decode(&mut reader)? as usize;
                        if dsym >= 30 {
                            return Err("invalid distance symbol".to_string());
                        }
                        let dist =
                            DIST_BASE[dsym] as usize + reader.read_bits(DIST_EXTRA[dsym])? as usize;
                        if dist == 0 || dist > out.len() {
                            return Err("invalid back-reference distance".to_string());
                        }
                        if out.len() + len > max_output {
                            return Err("inflated data exceeds size limit".to_string());
                        }
                        for _ in 0..len {
                            let b = out[out.len() - dist];
                            out.push(b);
                        }
                    } else {
                        return Err("invalid literal/length symbol".to_string());
                    }
                }
            }
            _ => return Err("invalid DEFLATE block type".to_string()),
        }
        if final_block {
            break;
        }
    }
    Ok(out)
}

fn paeth(a: u8, b: u8, c: u8) -> u8 {
    let p = a as i32 + b as i32 - c as i32;
    let pa = (p - a as i32).abs();
    let pb = (p - b as i32).abs();
    let pc = (p - c as i32).abs();
    if pa <= pb && pa <= pc {
        a
    } else if pb <= pc {
        b
    } else {
        c
    }
}

/// Decodes a PNG into RGBA8 pixels (row-major, top row first).
pub fn decode_rgba(bytes: &[u8]) -> Result<(usize, usize, Vec<[u8; 4]>), String> {
    if bytes.len() < 8 || bytes[..8] != SIGNATURE {
        return Err("not a PNG file (bad signature)".to_string());
    }
    let mut pos = 8usize;
    let mut width = 0usize;
    let mut height = 0usize;
    let mut bit_depth = 0u8;
    let mut color_type = 0u8;
    let mut interlace = 0u8;
    let mut palette: Vec<[u8; 3]> = Vec::new();
    let mut trns: Vec<u8> = Vec::new();
    let mut idat: Vec<u8> = Vec::new();
    let mut seen_ihdr = false;
    let mut seen_iend = false;
    while pos + 8 <= bytes.len() {
        let len = u32::from_be_bytes(bytes[pos..pos + 4].try_into().unwrap()) as usize;
        let kind = &bytes[pos + 4..pos + 8];
        let data_start = pos + 8;
        let data_end = data_start
            .checked_add(len)
            .ok_or_else(|| "PNG chunk length overflow".to_string())?;
        if data_end + 4 > bytes.len() {
            return Err("truncated PNG chunk".to_string());
        }
        let data = &bytes[data_start..data_end];
        let stored_crc = u32::from_be_bytes(bytes[data_end..data_end + 4].try_into().unwrap());
        let actual_crc = crc32(&bytes[pos + 4..data_end]);
        if stored_crc != actual_crc {
            return Err(format!(
                "PNG CRC mismatch in chunk {}",
                String::from_utf8_lossy(kind)
            ));
        }
        match kind {
            b"IHDR" => {
                if seen_ihdr || len != 13 {
                    return Err("invalid IHDR chunk".to_string());
                }
                seen_ihdr = true;
                width = u32::from_be_bytes(data[0..4].try_into().unwrap()) as usize;
                height = u32::from_be_bytes(data[4..8].try_into().unwrap()) as usize;
                bit_depth = data[8];
                color_type = data[9];
                if data[10] != 0 || data[11] != 0 {
                    return Err("unsupported PNG compression or filter method".to_string());
                }
                interlace = data[12];
            }
            b"PLTE" => {
                if len % 3 != 0 {
                    return Err("invalid PLTE chunk".to_string());
                }
                palette = data.chunks_exact(3).map(|c| [c[0], c[1], c[2]]).collect();
            }
            b"tRNS" => trns = data.to_vec(),
            b"IDAT" => idat.extend_from_slice(data),
            b"IEND" => {
                seen_iend = true;
                break;
            }
            _ => {}
        }
        pos = data_end + 4;
    }
    if !seen_ihdr || !seen_iend {
        return Err("PNG is missing IHDR or IEND".to_string());
    }
    if width == 0 || height == 0 || width > 32768 || height > 32768 {
        return Err("invalid PNG dimensions".to_string());
    }
    if width
        .checked_mul(height)
        .map(|n| n > 64_000_000)
        .unwrap_or(true)
    {
        return Err("PNG image is too large".to_string());
    }
    if bit_depth != 8 {
        return Err(format!(
            "unsupported PNG bit depth {bit_depth} (only 8-bit is supported)"
        ));
    }
    if interlace != 0 {
        return Err("interlaced PNG files are not supported".to_string());
    }
    let channels = match color_type {
        0 => 1,
        2 => 3,
        3 => 1,
        4 => 2,
        6 => 4,
        _ => return Err(format!("unsupported PNG color type {color_type}")),
    };
    let stride = width * channels;
    let expected = height
        .checked_mul(stride + 1)
        .ok_or_else(|| "PNG size overflow".to_string())?;
    let raw = inflate_zlib(&idat, expected + 1024)?;
    if raw.len() < expected {
        return Err("PNG image data is truncated".to_string());
    }
    // Unfilter scanlines.
    let mut prev = vec![0u8; stride];
    let mut cur = vec![0u8; stride];
    let mut rows: Vec<Vec<u8>> = Vec::with_capacity(height);
    for y in 0..height {
        let base = y * (stride + 1);
        let filter = raw[base];
        let line = &raw[base + 1..base + 1 + stride];
        for x in 0..stride {
            let left = if x >= channels { cur[x - channels] } else { 0 };
            let up = prev[x];
            let up_left = if x >= channels { prev[x - channels] } else { 0 };
            let val = match filter {
                0 => line[x],
                1 => line[x].wrapping_add(left),
                2 => line[x].wrapping_add(up),
                3 => line[x].wrapping_add(((left as u16 + up as u16) / 2) as u8),
                4 => line[x].wrapping_add(paeth(left, up, up_left)),
                f => return Err(format!("invalid PNG filter type {f}")),
            };
            cur[x] = val;
        }
        rows.push(cur.clone());
        std::mem::swap(&mut prev, &mut cur);
    }
    let mut pixels = Vec::with_capacity(width * height);
    for row in &rows {
        for x in 0..width {
            let px = &row[x * channels..(x + 1) * channels];
            let rgba = match color_type {
                0 => {
                    let alpha = if trns.len() >= 2 && trns[0] == px[0] && trns[1] == 0 {
                        0
                    } else {
                        255
                    };
                    [px[0], px[0], px[0], alpha]
                }
                2 => {
                    let key = trns.len() >= 6
                        && px[0] == trns[1]
                        && px[1] == trns[3]
                        && px[2] == trns[5]
                        && trns[0] == 0
                        && trns[2] == 0
                        && trns[4] == 0;
                    [px[0], px[1], px[2], if key { 0 } else { 255 }]
                }
                3 => {
                    let idx = px[0] as usize;
                    let rgb = palette
                        .get(idx)
                        .copied()
                        .ok_or_else(|| "PNG palette index out of range".to_string())?;
                    let a = trns.get(idx).copied().unwrap_or(255);
                    [rgb[0], rgb[1], rgb[2], a]
                }
                4 => [px[0], px[0], px[0], px[1]],
                6 => [px[0], px[1], px[2], px[3]],
                _ => [0, 0, 0, 255],
            };
            pixels.push(rgba);
        }
    }
    Ok((width, height, pixels))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn roundtrip_small_image() {
        let pixels: Vec<[u8; 4]> = (0..(7 * 5))
            .map(|i| [(i * 7) as u8, (i * 3) as u8, 200, 255])
            .collect();
        let png = encode_rgba(7, 5, &pixels).unwrap();
        assert_eq!(&png[..8], &SIGNATURE);
        let (w, h, decoded) = decode_rgba(&png).unwrap();
        assert_eq!((w, h), (7, 5));
        assert_eq!(decoded, pixels);
    }

    #[test]
    fn rejects_corrupt_data() {
        assert!(decode_rgba(b"not a png").is_err());
        let pixels = vec![[1u8, 2, 3, 255]; 16];
        let mut png = encode_rgba(4, 4, &pixels).unwrap();
        let mid = png.len() / 2;
        png[mid] ^= 0xFF;
        assert!(decode_rgba(&png).is_err());
        assert!(encode_rgba(0, 1, &[]).is_err());
        assert!(encode_rgba(2, 2, &pixels).is_err());
    }

    #[test]
    fn inflate_stored_and_checks_limits() {
        // Manually built zlib stored stream for "hello".
        let mut z = vec![0x78, 0x01, 0x01, 5, 0, 0xFA, 0xFF];
        z.extend_from_slice(b"hello");
        z.extend_from_slice(&adler32(b"hello").to_be_bytes());
        assert_eq!(inflate_zlib(&z, 100).unwrap(), b"hello");
        assert!(inflate_zlib(&z, 2).is_err());
        let mut bad = z.clone();
        bad[1] ^= 0xFF;
        assert!(inflate_zlib(&bad, 100).is_err());
    }

    #[test]
    fn decodes_external_zlib_pngs() {
        // RGB image compressed with zlib's dynamic/fixed Huffman coder.
        let rgb = include_bytes!("../../tests/fixtures/external_rgb.png");
        let (w, h, px) = decode_rgba(rgb).expect("decode external RGB png");
        assert_eq!((w, h), (6, 4));
        assert_eq!(px[3 * 6 + 5], [200, 180, 160, 255]);
        assert_eq!(px[0], [0, 0, 0, 255]);
        // RGBA image with Sub filtering.
        let rgba = include_bytes!("../../tests/fixtures/external_rgba_sub.png");
        let (w, h, px) = decode_rgba(rgba).expect("decode external RGBA png");
        assert_eq!((w, h), (5, 3));
        assert_eq!(px[0], [0, 10, 180, 255]);
        assert_eq!(px[1 * 5 + 2], [100, 90, 180, 200]);
        assert_eq!(px[2 * 5 + 4], [200, 170, 180, 255]);
    }
}
