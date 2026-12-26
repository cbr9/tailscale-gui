use ksni::Icon;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TrayIconState {
    Connected,
    ExitNode,
    Disconnected,
    Warning,
}

/// Generates a crisp 32x32 ARGB32 icon (network byte order, per StatusNotifierItem spec)
/// depicting Tailscale's signature 3x3 dot matrix with state-aware active/dimmed dots and badge.
pub fn render_tray_icon(state: TrayIconState) -> Vec<Icon> {
    let size: i32 = 32;
    let mut data = vec![0u8; (size * size * 4) as usize];

    // 3x3 dot grid centered in 32x32
    let coords = [7.5f32, 16.0, 24.5];
    let radius = 3.1f32;

    // Tailscale logo pattern: top row dim, middle row bright, bottom-center bright
    let is_primary_dot = |row: usize, col: usize| -> bool {
        row == 1 || (row == 2 && col == 1)
    };

    for (row, &cy) in coords.iter().enumerate() {
        for (col, &cx) in coords.iter().enumerate() {
            let primary = is_primary_dot(row, col);
            let (a, r, g, b) = match state {
                TrayIconState::Connected => {
                    if primary {
                        (255, 245, 248, 255)
                    } else {
                        (105, 195, 205, 220)
                    }
                }
                TrayIconState::ExitNode => {
                    if primary {
                        (255, 74, 222, 128) // Vivid green for active exit node / Mullvad
                    } else {
                        (120, 148, 230, 180)
                    }
                }
                TrayIconState::Disconnected => {
                    if primary {
                        (120, 155, 165, 180)
                    } else {
                        (55, 130, 140, 155)
                    }
                }
                TrayIconState::Warning => {
                    if primary {
                        (255, 251, 191, 36) // Amber warning
                    } else {
                        (115, 217, 165, 70)
                    }
                }
            };

            draw_aa_circle(&mut data, size, cx, cy, radius, a, r, g, b);
        }
    }

    vec![Icon {
        width: size,
        height: size,
        data,
    }]
}

fn draw_aa_circle(
    buf: &mut [u8],
    size: i32,
    cx: f32,
    cy: f32,
    radius: f32,
    alpha: u8,
    r: u8,
    g: u8,
    b: u8,
) {
    for y in 0..size {
        for x in 0..size {
            let dx = (x as f32 + 0.5) - cx;
            let dy = (y as f32 + 0.5) - cy;
            let dist = (dx * dx + dy * dy).sqrt();
            if dist <= radius + 0.8 {
                let coverage = ((radius + 0.8 - dist) / 1.2).clamp(0.0, 1.0);
                let out_a = ((alpha as f32) * coverage).round() as u8;
                if out_a == 0 {
                    continue;
                }
                let idx = ((y * size + x) * 4) as usize;
                // StatusNotifierItem expects ARGB32 in network byte order (A, R, G, B)
                if out_a > buf[idx] {
                    buf[idx] = out_a;
                    buf[idx + 1] = r;
                    buf[idx + 2] = g;
                    buf[idx + 3] = b;
                }
            }
        }
    }
}
