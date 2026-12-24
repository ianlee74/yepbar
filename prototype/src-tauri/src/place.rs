//! Where the panel goes, in physical pixels.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Area { pub x: i32, pub y: i32, pub w: i32, pub h: i32 }

impl Area {
    pub fn contains(&self, x: i32, y: i32) -> bool {
        x >= self.x && x < self.x + self.w && y >= self.y && y < self.y + self.h
    }
}

/// Centres the panel on the tray icon, then keeps it inside the monitor's work area.
/// The work area leaves out the taskbar, so this lands beside it whichever edge it is on.
pub fn panel(tray: Area, work: Area, w: i32, h: i32, gap: i32) -> (i32, i32) {
    let clamp = |v: i32, lo: i32, hi: i32| v.max(lo).min(hi.max(lo));
    (
        clamp(tray.x + tray.w / 2 - w / 2, work.x + gap, work.x + work.w - w - gap),
        clamp(tray.y + tray.h / 2 - h / 2, work.y + gap, work.y + work.h - h - gap),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    const TRAY: Area = Area { x: 1700, y: 1040, w: 24, h: 40 };

    #[test]
    fn sits_above_a_bottom_taskbar() {
        let work = Area { x: 0, y: 0, w: 1920, h: 1032 };
        assert_eq!(panel(TRAY, work, 390, 560, 8), (1517, 464));
    }
    #[test]
    fn works_on_a_monitor_left_of_the_main_one_at_150_percent() {
        let work = Area { x: -2560, y: 0, w: 2560, h: 1368 };
        let tray = Area { x: -200, y: 1380, w: 36, h: 60 };
        assert_eq!(panel(tray, work, 585, 840, 12), (-597, 516));
    }
    #[test]
    fn a_tiny_work_area_keeps_the_top_left_visible() {
        assert_eq!(panel(TRAY, Area { x: 0, y: 0, w: 300, h: 300 }, 390, 560, 8), (8, 8));
    }
}
