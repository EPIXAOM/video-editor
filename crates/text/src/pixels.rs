//! งานทีละพิกเซล ภาพเป็น BGRA แบบคูณ Alpha แล้ว

pub struct Shadow {
    pub color: [u8; 3],
    pub opacity: f64,
    pub dx: isize,
    pub dy: isize,
    pub radius: f64,
}

/// a × b ÷ 255 ปัดเศษ
fn times(a: u8, b: u32) -> u32 {
    (u32::from(a) * b + 127) / 255
}

/// วาง `under` ไว้ใต้ `picture`
pub fn put_under(picture: &mut [u8], under: &[u8]) {
    for (top, low) in picture
        .as_chunks_mut::<4>()
        .0
        .iter_mut()
        .zip(under.as_chunks::<4>().0)
    {
        let rest = 255 - u32::from(top[3]);
        if rest > 0 && low[3] > 0 {
            for (t, l) in top.iter_mut().zip(low) {
                *t = (u32::from(*t) + times(*l, rest)).min(255) as u8;
            }
        }
    }
}

/// เงาของสิ่งที่วาดแล้ว วางไว้ข้างใต้
pub fn add_shadow(picture: &mut [u8], width: usize, shadow: &Shadow) {
    let height = picture.len() / 4 / width;
    let mut mask = vec![0u8; width * height];
    for (y, row) in mask.chunks_exact_mut(width).enumerate() {
        let Some(from) = y.checked_add_signed(-shadow.dy).filter(|v| *v < height) else {
            continue;
        };
        for (x, value) in row.iter_mut().enumerate() {
            if let Some(from_x) = x.checked_add_signed(-shadow.dx).filter(|v| *v < width) {
                *value = picture[(from * width + from_x) * 4 + 3];
            }
        }
    }
    // เบลอแบบกล่องสามรอบใกล้เคียง Gaussian ที่ส่วนเบี่ยงเบนเท่ากับครึ่งหนึ่งของความนุ่ม
    let radius = (shadow.radius / 2.0).round() as usize;
    if radius > 0 {
        let mut other = vec![0u8; mask.len()];
        for _ in 0..3 {
            blur_rows(&mask, &mut other, width, radius);
            blur_columns(&other, &mut mask, width, radius);
        }
    }
    let opacity = (shadow.opacity * 255.0).round() as u32;
    let [r, g, b] = shadow.color;
    for (pixel, cover) in picture.as_chunks_mut::<4>().0.iter_mut().zip(&mask) {
        let rest = 255 - u32::from(pixel[3]);
        let cover = times(*cover, opacity);
        if rest == 0 || cover == 0 {
            continue;
        }
        let part = (cover * rest + 127) / 255;
        for (value, color) in pixel.iter_mut().zip([b, g, r, 255]) {
            *value = (u32::from(*value) + times(color, part)).min(255) as u8;
        }
    }
}

fn blur_rows(from: &[u8], to: &mut [u8], width: usize, radius: usize) {
    let size = 2 * radius as u32 + 1;
    for (row, target) in from.chunks_exact(width).zip(to.chunks_exact_mut(width)) {
        let mut sum: u32 = row.iter().take(radius).map(|v| u32::from(*v)).sum();
        for x in 0..width {
            sum += row.get(x + radius).map_or(0, |v| u32::from(*v));
            if x > radius {
                sum -= u32::from(row[x - radius - 1]);
            }
            target[x] = ((sum + size / 2) / size) as u8;
        }
    }
}

/// ทำทีละแถวเพื่อให้อ่านหน่วยความจำเรียงกัน
fn blur_columns(from: &[u8], to: &mut [u8], width: usize, radius: usize) {
    let size = 2 * radius as u32 + 1;
    let height = from.len() / width;
    let mut sums = vec![0u32; width];
    let row = |y: usize| &from[y * width..][..width];
    for y in 0..radius.min(height) {
        sums.iter_mut()
            .zip(row(y))
            .for_each(|(s, v)| *s += u32::from(*v));
    }
    for (y, target) in to.chunks_exact_mut(width).enumerate() {
        if y + radius < height {
            let next = row(y + radius);
            sums.iter_mut()
                .zip(next)
                .for_each(|(s, v)| *s += u32::from(*v));
        }
        if y > radius {
            let old = row(y - radius - 1);
            sums.iter_mut()
                .zip(old)
                .for_each(|(s, v)| *s -= u32::from(*v));
        }
        for (value, sum) in target.iter_mut().zip(&sums) {
            *value = ((sum + size / 2) / size) as u8;
        }
    }
}

/// BT.709 ช่วงจำกัด เหมือนที่ FFmpeg ส่งภาพของคลิปอื่น
fn yuv([r, g, b]: [f32; 3]) -> [f32; 3] {
    let y = 0.2126 * r + 0.7152 * g + 0.0722 * b;
    [
        16.0 + y * 219.0 / 255.0,
        128.0 + (b - y) / 1.8556 * 224.0 / 255.0,
        128.0 + (r - y) / 1.5748 * 224.0 / 255.0,
    ]
}

/// แปลงเป็น YUV420 ที่ยังไม่คูณ Alpha ตามด้วย Alpha พิกเซลโปร่งใสใช้สี `edge`
/// สีของกลุ่มสี่พิกเซลถ่วงน้ำหนักด้วย Alpha ขอบตัวอักษรจึงไม่เพี้ยนเป็นสีของที่ว่าง
pub fn write_layer(picture: &[u8], width: usize, height: usize, edge: [u8; 3], out: &mut Vec<u8>) {
    let luma = width * height;
    let start = out.len();
    out.resize(start + luma * 5 / 2, 0);
    let (y_plane, rest) = out[start..].split_at_mut(luma);
    let (u_plane, rest) = rest.split_at_mut(luma / 4);
    let (v_plane, alpha) = rest.split_at_mut(luma / 4);
    let empty = yuv(edge.map(f32::from));
    let byte = |v: f32| (v + 0.5) as u8;
    y_plane.fill(byte(empty[0]));
    u_plane.fill(byte(empty[1]));
    v_plane.fill(byte(empty[2]));
    for (i, pixel) in picture.as_chunks::<4>().0.iter().enumerate() {
        let a = pixel[3];
        if a > 0 {
            alpha[i] = a;
            let scale = 255.0 / f32::from(a);
            let full = |v: u8| (f32::from(v) * scale).min(255.0);
            y_plane[i] = byte(yuv([full(pixel[2]), full(pixel[1]), full(pixel[0])])[0]);
        }
    }
    for cy in 0..height / 2 {
        for cx in 0..width / 2 {
            let mut sum = [0u32; 4];
            let at = (cy * 2 * width + cx * 2) * 4;
            for offset in [0, 4, width * 4, width * 4 + 4] {
                let pixel = &picture[at + offset..][..4];
                sum.iter_mut()
                    .zip(pixel)
                    .for_each(|(s, v)| *s += u32::from(*v));
            }
            if sum[3] > 0 {
                let full = |v: u32| (v as f32 * 255.0 / sum[3] as f32).min(255.0);
                let [_, u, v] = yuv([full(sum[2]), full(sum[1]), full(sum[0])]);
                let i = cy * (width / 2) + cx;
                (u_plane[i], v_plane[i]) = (byte(u), byte(v));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn colours_become_limited_bt709() {
        let picture: Vec<u8> = [0u8, 0, 255, 255].repeat(4);
        let mut out = Vec::new();
        write_layer(&picture, 2, 2, [0; 3], &mut out);
        // แดงล้วนใน BT.709 คือ 63, 102, 240
        assert_eq!(out, [63, 63, 63, 63, 102, 240, 255, 255, 255, 255]);
        out.clear();
        write_layer(&[0; 16], 2, 2, [255; 3], &mut out);
        assert_eq!(out, [235, 235, 235, 235, 128, 128, 0, 0, 0, 0]);
    }

    #[test]
    fn half_covered_edges_keep_their_colour() {
        // ขาวครึ่งโปร่งใส: ค่าที่คูณ Alpha แล้วคือ 128 แต่สีจริงคือขาว
        let mut out = Vec::new();
        write_layer(&[128; 16], 2, 2, [0; 3], &mut out);
        assert_eq!(&out[..4], [235; 4]);
        assert_eq!(&out[6..], [128; 4]);
    }

    #[test]
    fn a_shadow_falls_where_it_should() {
        let (w, h) = (40, 40);
        let mut picture = vec![0; w * h * 4];
        picture[(20 * w + 10) * 4..][..4].copy_from_slice(&[255; 4]);
        let hard = Shadow {
            color: [200, 0, 0],
            opacity: 1.0,
            dx: 5,
            dy: -3,
            radius: 0.0,
        };
        let mut one = picture.clone();
        add_shadow(&mut one, w, &hard);
        assert_eq!(&one[(17 * w + 15) * 4..][..4], [0, 0, 200, 255]);
        assert_eq!(one.iter().filter(|v| **v > 0).count(), 4 + 2);
        // เบลอแล้วหมึกรวมใกล้เคียงเดิมและจุดกลางยังอยู่ที่เดิม
        picture = vec![0; w * h * 4];
        for y in 15..25 {
            picture[(y * w + 10) * 4..][..40].fill(255);
        }
        let mut alpha = vec![0u8; w * h];
        for (a, p) in alpha.iter_mut().zip(picture.as_chunks::<4>().0) {
            *a = p[3];
        }
        let mut once = vec![0; w * h];
        blur_rows(&alpha, &mut once, w, 3);
        blur_columns(&once, &mut alpha, w, 3);
        let sum: u32 = alpha.iter().map(|v| u32::from(*v)).sum();
        assert!((sum as i64 - 100 * 255).abs() < 400, "{sum}");
        assert_eq!(alpha[20 * w + 9], alpha[20 * w + 20], "symmetric");
    }
}
