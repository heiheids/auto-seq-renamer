// 图标生成器：零依赖，纯手工绘制 32x32 / 16x16 图标并封装为 .ico
// 设计：圆角蓝色渐变背景 + 白色文档页(带灰线) + 橙色圆形徽章内白色"#"序号符号
use std::env;
use std::fs;

fn set_px(px: &mut [u8], s: u32, x: i32, y: i32, r: u8, g: u8, b: u8, a: u8) {
    if x < 0 || y < 0 || (x as u32) >= s || (y as u32) >= s {
        return;
    }
    let i = ((y as u32 * s + x as u32) as usize) * 4;
    px[i] = b;
    px[i + 1] = g;
    px[i + 2] = r;
    px[i + 3] = a;
}

fn rect_f(px: &mut [u8], s: u32, x0: f64, y0: f64, x1: f64, y1: f64, r: u8, g: u8, b: u8, a: u8) {
    let y0i = y0.floor() as i32;
    let y1i = y1.ceil() as i32;
    let x0i = x0.floor() as i32;
    let x1i = x1.ceil() as i32;
    for y in y0i..=y1i {
        for x in x0i..=x1i {
            let cx = x as f64 + 0.5;
            let cy = y as f64 + 0.5;
            if cx >= x0 && cx <= x1 && cy >= y0 && cy <= y1 {
                set_px(px, s, x, y, r, g, b, a);
            }
        }
    }
}

fn draw_hash(px: &mut [u8], s: u32, cx: f64, cy: f64, ext: f64, stroke: f64) {
    let h = stroke / 2.0;
    for sign in [-1.0f64, 1.0] {
        let vx = cx + sign * ext;
        rect_f(px, s, vx - h, cy - ext, vx + h, cy + ext, 255, 255, 255, 255);
        let hy = cy + sign * ext;
        rect_f(px, s, cx - ext, hy - h, cx + ext, hy + h, 255, 255, 255, 255);
    }
}

fn build(s: u32) -> Vec<u8> {
    let sf = s as f64;
    let n = (s * s) as usize;
    let mut px = vec![0u8; n * 4]; // BGRA，自上而下

    // 圆角矩形背景 + 蓝色渐变
    let rad = sf * 0.18;
    let half = sf / 2.0;
    for y in 0..s as i32 {
        for x in 0..s as i32 {
            let cx = x as f64 + 0.5;
            let cy = y as f64 + 0.5;
            let dx = (cx - half).abs() - (half - rad);
            let dy = (cy - half).abs() - (half - rad);
            let dxx = if dx > 0.0 { dx } else { 0.0 };
            let dyy = if dy > 0.0 { dy } else { 0.0 };
            let dist = (dxx * dxx + dyy * dyy).sqrt();
            if dist <= rad {
                let t = cy / sf;
                let r = (59.0 + (30.0 - 59.0) * t) as u8;
                let g = (130.0 + (58.0 - 130.0) * t) as u8;
                let b = (246.0 + (138.0 - 246.0) * t) as u8;
                set_px(&mut px, s, x, y, r, g, b, 255);
            }
        }
    }

    if s >= 32 {
        // 白色文档页
        let px0 = 0.20 * sf;
        let px1 = 0.62 * sf;
        let py0 = 0.14 * sf;
        let py1 = 0.86 * sf;
        rect_f(&mut px, s, px0, py0, px1, py1, 255, 255, 255, 255);
        // 灰色文本线
        for f in [0.30f64, 0.44, 0.58] {
            let yy = f * sf;
            rect_f(&mut px, s, px0 + 3.0, yy, px1 - 3.0, yy + 2.0, 148, 163, 184, 255);
        }
        // 橙色徽章（白圈边）
        let bcx = 0.68 * sf;
        let bcy = 0.68 * sf;
        let brad = 0.31 * sf;
        for y in 0..s as i32 {
            for x in 0..s as i32 {
                let cx = x as f64 + 0.5;
                let cy = y as f64 + 0.5;
                let d = ((cx - bcx) * (cx - bcx) + (cy - bcy) * (cy - bcy)).sqrt();
                if d <= brad - 1.5 {
                    set_px(&mut px, s, x, y, 245, 158, 11, 255);
                } else if d <= brad {
                    set_px(&mut px, s, x, y, 255, 255, 255, 255);
                }
            }
        }
        // 徽章内白色 "#"
        draw_hash(&mut px, s, bcx, bcy, 0.16 * sf, 1.6);
    } else {
        // 16px 简化版：居中大 "#"
        draw_hash(&mut px, s, sf / 2.0, sf / 2.0, 0.24 * sf, 2.0);
    }

    // 输出 DIB（BITMAPINFOHEADER + 自下而上像素 + AND 掩码）
    let mut dib: Vec<u8> = Vec::new();
    dib.extend_from_slice(&40u32.to_le_bytes());
    dib.extend_from_slice(&s.to_le_bytes());
    dib.extend_from_slice(&(2 * s).to_le_bytes());
    dib.extend_from_slice(&[1, 0, 32, 0]);
    dib.extend_from_slice(&[0u8; 24]);
    for y in (0..s).rev() {
        for x in 0..s {
            let i = ((y * s + x) as usize) * 4;
            dib.extend_from_slice(&px[i..i + 4]);
        }
    }
    let row_bytes = ((s + 31) / 32) * 4;
    dib.extend_from_slice(&vec![0u8; row_bytes as usize * s as usize]);
    dib
}

// ---- 简易 PNG 输出（仅用于预览图标效果）----
fn crc32(data: &[u8]) -> u32 {
    let mut table = [0u32; 256];
    for i in 0..256u32 {
        let mut c = i;
        for _ in 0..8 {
            c = if c & 1 != 0 { 0xEDB88320 ^ (c >> 1) } else { c >> 1 };
        }
        table[i as usize] = c;
    }
    let mut crc = 0xFFFFFFFFu32;
    for &b in data {
        crc = table[((crc ^ b as u32) & 0xFF) as usize] ^ (crc >> 8);
    }
    crc ^ 0xFFFFFFFF
}

fn adler32(data: &[u8]) -> u32 {
    let mut a = 1u32;
    let mut b = 0u32;
    for &x in data {
        a = (a + x as u32) % 65521;
        b = (b + a) % 65521;
    }
    (b << 16) | a
}

fn chunk(tag: &[u8; 4], data: &[u8]) -> Vec<u8> {
    let mut out = Vec::new();
    out.extend_from_slice(&(data.len() as u32).to_be_bytes());
    out.extend_from_slice(tag);
    out.extend_from_slice(data);
    out.extend_from_slice(&crc32(&[tag, data].concat()).to_be_bytes());
    out
}

fn write_png(path: &str, s: u32, px: &mut [u8]) {
    // px 为 BGRA 自上而下；PNG 需 RGBA
    let mut rgba = Vec::with_capacity(px.len());
    for p in px.chunks(4) {
        rgba.extend_from_slice(&[p[2], p[1], p[0], p[3]]);
    }
    let mut raw = Vec::new();
    for row in rgba.chunks_exact((s as usize) * 4) {
        raw.push(0u8); // filter none
        raw.extend_from_slice(row);
    }
    // zlib: stored blocks
    let mut zlib = vec![0x78, 0x01];
    let mut pos = 0;
    while pos < raw.len() {
        let n = (raw.len() - pos).min(65535);
        let last = pos + n >= raw.len();
        zlib.push(if last { 1 } else { 0 });
        zlib.extend_from_slice(&(n as u16).to_le_bytes());
        zlib.extend_from_slice(&(!(n as u16)).to_le_bytes());
        zlib.extend_from_slice(&raw[pos..pos + n]);
        pos += n;
    }
    zlib.extend_from_slice(&adler32(&raw).to_be_bytes());

    let mut png: Vec<u8> = vec![0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A];
    let mut ihdr = Vec::new();
    ihdr.extend_from_slice(&s.to_be_bytes());
    ihdr.extend_from_slice(&s.to_be_bytes());
    ihdr.extend_from_slice(&[8, 6, 0, 0, 0]);
    png.extend_from_slice(&chunk(b"IHDR", &ihdr));
    png.extend_from_slice(&chunk(b"IDAT", &zlib));
    png.extend_from_slice(&chunk(b"IEND", &[]));
    fs::write(path, &png).unwrap();
    println!("preview written: {}", path);
}

fn main() {
    let out = env::args()
        .nth(1)
        .unwrap_or_else(|| "icon.ico".to_string());
    let mut imgs: Vec<(u32, Vec<u8>)> = Vec::new();
    for s in [32u32, 16u32] {
        imgs.push((s, build(s)));
    }
    // PNG 预览（32x32）
    {
        let mut px = vec![0u8; 32 * 32 * 4];
        let dib = build(32);
        // 从 DIB 中还原像素（跳过头部 40 字节，像素为自下而上，需翻转）
        for y in 0..32i32 {
            for x in 0..32i32 {
                let src = 40 + ((31 - y) * 32 + x) as usize * 4;
                let dst = ((y * 32 + x) as usize) * 4;
                px[dst..dst + 4].copy_from_slice(&dib[src..src + 4]);
            }
        }
        let preview = std::path::Path::new(&out)
            .with_file_name("icon_preview.png");
        write_png(&preview.to_string_lossy(), 32, &mut px);
    }
    let mut ico: Vec<u8> = vec![0, 0, 1, 0];
    ico.extend_from_slice(&(imgs.len() as u16).to_le_bytes());
    let mut off: u32 = 6 + 16 * imgs.len() as u32;
    for (s, d) in &imgs {
        ico.push(*s as u8);
        ico.push(*s as u8);
        ico.extend_from_slice(&[0, 0, 1, 0, 32, 0]);
        ico.extend_from_slice(&(d.len() as u32).to_le_bytes());
        ico.extend_from_slice(&off.to_le_bytes());
        off += d.len() as u32;
    }
    for (_, d) in &imgs {
        ico.extend_from_slice(d);
    }
    fs::write(&out, &ico).unwrap();
    println!("icon written: {} ({} bytes)", out, ico.len());
}
