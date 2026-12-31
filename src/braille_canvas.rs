//! Minimal Unicode Braille dot-matrix canvas (`2x4` sub-pixels per char cell).

const DOT_BITS: [[u8; 4]; 2] = [[0x01, 0x02, 0x04, 0x40], [0x08, 0x10, 0x20, 0x80]];

pub(super) struct BrailleCanvas {
    pub(super) cols: usize,
    pub(super) rows: usize,
    cells: Vec<u8>,
}

impl BrailleCanvas {
    pub(super) fn new(cols: usize, rows: usize) -> Self {
        Self {
            cols,
            rows,
            cells: vec![0; cols * rows],
        }
    }

    pub(super) fn px_w(&self) -> usize {
        self.cols * 2
    }

    pub(super) fn px_h(&self) -> usize {
        self.rows * 4
    }

    pub(super) fn set(&mut self, px: usize, py: usize) {
        if px >= self.px_w() || py >= self.px_h() {
            return;
        }
        let idx = (py / 4) * self.cols + (px / 2);
        self.cells[idx] |= DOT_BITS[px % 2][py % 4];
    }

    pub(super) fn draw_line(&mut self, x0: usize, y0: usize, x1: usize, y1: usize) {
        let (mut cx, mut cy) = (to_i32(x0), to_i32(y0));
        let (tx, ty) = (to_i32(x1), to_i32(y1));
        let dx = (tx - cx).abs();
        let sx = if cx < tx { 1 } else { -1 };
        let dy = -(ty - cy).abs();
        let sy = if cy < ty { 1 } else { -1 };
        let mut err = dx + dy;
        loop {
            if cx >= 0 && cy >= 0 {
                // ALLOW: non-negative bounded pixel coordinates.
                #[allow(clippy::cast_sign_loss)]
                self.set(cx as usize, cy as usize);
            }
            if cx == tx && cy == ty {
                break;
            }
            let e2 = 2 * err;
            if e2 >= dy {
                err += dy;
                cx += sx;
            }
            if e2 <= dx {
                err += dx;
                cy += sy;
            }
        }
    }

    pub(super) fn render_lines(&self) -> Vec<String> {
        (0..self.rows)
            .map(|r| {
                let mut line = String::with_capacity(self.cols * 3);
                for c in 0..self.cols {
                    let bits = u32::from(self.cells[r * self.cols + c]);
                    line.push(char::from_u32(0x2800 + bits).unwrap_or(' '));
                }
                line
            })
            .collect()
    }
}

fn to_i32(v: usize) -> i32 {
    i32::try_from(v).unwrap_or(i32::MAX)
}
