//! Imagem RGBA do atlas e as ferramentas de pintura em pixel art.

use glam::Vec2;

pub type Rgba = [u8; 4];

#[derive(Clone, Debug, PartialEq)]
pub struct Image {
    pub w: u32,
    pub h: u32,
    pub px: Vec<u8>,
}

impl Image {
    pub fn new(w: u32, h: u32, fill: Rgba) -> Self {
        let mut px = Vec::with_capacity((w * h * 4) as usize);
        for _ in 0..w * h {
            px.extend_from_slice(&fill);
        }
        Image { w, h, px }
    }

    pub fn inside(&self, x: i32, y: i32) -> bool {
        x >= 0 && y >= 0 && (x as u32) < self.w && (y as u32) < self.h
    }

    pub fn get(&self, x: i32, y: i32) -> Rgba {
        if !self.inside(x, y) {
            return [0; 4];
        }
        let i = ((y as u32 * self.w + x as u32) * 4) as usize;
        [self.px[i], self.px[i + 1], self.px[i + 2], self.px[i + 3]]
    }

    pub fn set(&mut self, x: i32, y: i32, c: Rgba) {
        if self.inside(x, y) {
            let i = ((y as u32 * self.w + x as u32) * 4) as usize;
            self.px[i..i + 4].copy_from_slice(&c);
        }
    }

    pub fn fill_rect(&mut self, x: i32, y: i32, w: i32, h: i32, c: Rgba) {
        for yy in y..y + h {
            for xx in x..x + w {
                self.set(xx, yy, c);
            }
        }
    }

    /// Carimbo quadrado de lado `size` centrado no pixel.
    pub fn brush(&mut self, x: i32, y: i32, size: i32, c: Rgba, clip: Option<(i32, i32, i32, i32)>) {
        let o = (size - 1) / 2;
        for yy in y - o..y - o + size {
            for xx in x - o..x - o + size {
                if let Some((cx, cy, cw, ch)) = clip {
                    if xx < cx || yy < cy || xx >= cx + cw || yy >= cy + ch {
                        continue;
                    }
                }
                self.set(xx, yy, c);
            }
        }
    }

    pub fn line(&mut self, x0: i32, y0: i32, x1: i32, y1: i32, size: i32, c: Rgba, clip: Option<(i32, i32, i32, i32)>) {
        let (mut x, mut y) = (x0, y0);
        let dx = (x1 - x0).abs();
        let dy = -(y1 - y0).abs();
        let sx = if x0 < x1 { 1 } else { -1 };
        let sy = if y0 < y1 { 1 } else { -1 };
        let mut err = dx + dy;
        loop {
            self.brush(x, y, size, c, clip);
            if x == x1 && y == y1 {
                break;
            }
            let e2 = 2 * err;
            if e2 >= dy {
                err += dy;
                x += sx;
            }
            if e2 <= dx {
                err += dx;
                y += sy;
            }
        }
    }

    /// Balde: preenche a área contígua de mesma cor. `bounds` = (x, y, w, h) limita a área.
    pub fn flood_fill(&mut self, x: i32, y: i32, c: Rgba, bounds: Option<(i32, i32, i32, i32)>) {
        let (bx, by, bw, bh) = bounds.unwrap_or((0, 0, self.w as i32, self.h as i32));
        let ok = |x: i32, y: i32| x >= bx && y >= by && x < bx + bw && y < by + bh;
        if !self.inside(x, y) || !ok(x, y) {
            return;
        }
        let target = self.get(x, y);
        if target == c {
            return;
        }
        let mut stack = vec![(x, y)];
        while let Some((x, y)) = stack.pop() {
            if !self.inside(x, y) || !ok(x, y) || self.get(x, y) != target {
                continue;
            }
            self.set(x, y, c);
            stack.extend([(x + 1, y), (x - 1, y), (x, y + 1), (x, y - 1)]);
        }
    }

    /// Preenche todos os pixels tocados por um polígono em coordenadas de pixel.
    pub fn fill_polygon(&mut self, poly: &[Vec2], c: Rgba) {
        if poly.len() < 3 {
            return;
        }
        let mut lo = Vec2::splat(f32::MAX);
        let mut hi = Vec2::splat(f32::MIN);
        for p in poly {
            lo = lo.min(*p);
            hi = hi.max(*p);
        }
        let x0 = (lo.x + 0.01).floor() as i32;
        let y0 = (lo.y + 0.01).floor() as i32;
        let x1 = (hi.x - 0.01).ceil() as i32;
        let y1 = (hi.y - 0.01).ceil() as i32;
        for y in y0..y1.max(y0 + 1) {
            for x in x0..x1.max(x0 + 1) {
                let p = Vec2::new(x as f32 + 0.5, y as f32 + 0.5);
                if point_in_poly(p, poly) || dist_to_poly(p, poly) < 0.6 {
                    self.set(x, y, c);
                }
            }
        }
    }

    /// Muda o tamanho da tela mantendo o conteúdo no canto superior esquerdo.
    pub fn resize_canvas(&mut self, w: u32, h: u32) {
        let mut n = Image::new(w, h, [0; 4]);
        for y in 0..self.h.min(h) {
            let src = (y * self.w * 4) as usize;
            let dst = (y * w * 4) as usize;
            let len = (self.w.min(w) * 4) as usize;
            n.px[dst..dst + len].copy_from_slice(&self.px[src..src + len]);
        }
        *self = n;
    }

    pub fn to_png(&self) -> Result<Vec<u8>, String> {
        let mut out = std::io::Cursor::new(Vec::new());
        image::RgbaImage::from_raw(self.w, self.h, self.px.clone())
            .ok_or("imagem inválida")?
            .write_to(&mut out, image::ImageFormat::Png)
            .map_err(|e| e.to_string())?;
        Ok(out.into_inner())
    }

    pub fn from_png(bytes: &[u8]) -> Result<Image, String> {
        let img = image::load_from_memory(bytes).map_err(|e| e.to_string())?.to_rgba8();
        Ok(Image { w: img.width(), h: img.height(), px: img.into_raw() })
    }
}

pub fn point_in_poly(p: Vec2, poly: &[Vec2]) -> bool {
    let mut inside = false;
    let n = poly.len();
    let mut j = n - 1;
    for i in 0..n {
        let (a, b) = (poly[i], poly[j]);
        if (a.y > p.y) != (b.y > p.y) && p.x < (b.x - a.x) * (p.y - a.y) / (b.y - a.y) + a.x {
            inside = !inside;
        }
        j = i;
    }
    inside
}

pub fn dist_to_poly(p: Vec2, poly: &[Vec2]) -> f32 {
    let n = poly.len();
    let mut best = f32::MAX;
    for i in 0..n {
        let (a, b) = (poly[i], poly[(i + 1) % n]);
        let ab = b - a;
        let t = ((p - a).dot(ab) / ab.length_squared().max(1e-12)).clamp(0.0, 1.0);
        best = best.min((a + ab * t).distance(p));
    }
    best
}

/// Mapa de ocupação do atlas, usado para achar espaço livre para UVs novas.
pub struct Occupancy {
    pub w: u32,
    pub h: u32,
    grid: Vec<bool>,
}

impl Occupancy {
    pub fn new(w: u32, h: u32) -> Self {
        Occupancy { w, h, grid: vec![false; (w * h) as usize] }
    }

    pub fn mark(&mut self, x: i32, y: i32, w: i32, h: i32) {
        for yy in y.max(0)..(y + h).min(self.h as i32) {
            for xx in x.max(0)..(x + w).min(self.w as i32) {
                self.grid[(yy as u32 * self.w + xx as u32) as usize] = true;
            }
        }
    }

    /// Marca como ocupado todo pixel não transparente da imagem.
    pub fn mark_opaque(&mut self, img: &Image) {
        for y in 0..self.h.min(img.h) {
            for x in 0..self.w.min(img.w) {
                if img.px[((y * img.w + x) * 4 + 3) as usize] != 0 {
                    self.grid[(y * self.w + x) as usize] = true;
                }
            }
        }
    }

    /// O pixel está ocupado? Fora da área conta como ocupado.
    pub fn get(&self, x: i32, y: i32) -> bool {
        x < 0 || y < 0 || x >= self.w as i32 || y >= self.h as i32 || self.grid[(y as u32 * self.w + x as u32) as usize]
    }

    pub fn grow(&mut self, w: u32, h: u32) {
        let mut g = vec![false; (w * h) as usize];
        for y in 0..self.h.min(h) {
            for x in 0..self.w.min(w) {
                g[(y * w + x) as usize] = self.grid[(y * self.w + x) as usize];
            }
        }
        self.grid = g;
        self.w = w;
        self.h = h;
    }

    /// Primeiro retângulo livre de w×h, varrendo de cima para baixo.
    pub fn find(&self, w: u32, h: u32) -> Option<(u32, u32)> {
        if w > self.w || h > self.h {
            return None;
        }
        let sw = (self.w + 1) as usize;
        let mut sat = vec![0u32; sw * (self.h + 1) as usize];
        for y in 0..self.h as usize {
            let mut row = 0u32;
            for x in 0..self.w as usize {
                row += self.grid[y * self.w as usize + x] as u32;
                sat[(y + 1) * sw + x + 1] = sat[y * sw + x + 1] + row;
            }
        }
        let (w, h) = (w as usize, h as usize);
        for y in 0..=(self.h as usize - h) {
            for x in 0..=(self.w as usize - w) {
                let s = sat[(y + h) * sw + x + w] + sat[y * sw + x] - sat[y * sw + x + w] - sat[(y + h) * sw + x];
                if s == 0 {
                    return Some((x as u32, y as u32));
                }
            }
        }
        None
    }
}
