use serde::{Deserialize, Serialize};
use ts_rs::TS;

/// เวลาในไฟล์สื่อ เป็นจำนวนเต็มหน่วย 1/705,600,000 วินาที
/// หารด้วยอัตราเฟรมและ sample rate ที่ใช้กันทั่วไปได้ลงตัว
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Default, Serialize, Deserialize, TS,
)]
#[ts(export, type = "number")]
pub struct Ticks(pub i64);

impl Ticks {
    pub const PER_SECOND: i64 = 705_600_000;

    pub fn from_seconds(seconds: f64) -> Self {
        Self((seconds * Self::PER_SECOND as f64).round() as i64)
    }

    pub fn as_seconds(self) -> f64 {
        self.0 as f64 / Self::PER_SECOND as f64
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn common_rates_divide_exactly() {
        let whole = [24, 25, 30, 50, 60, 44_100, 48_000].map(|n| (n, 1));
        let ntsc = [24_000, 30_000, 60_000].map(|n| (n, 1001));
        for (num, den) in whole.into_iter().chain(ntsc) {
            assert_eq!(Ticks::PER_SECOND * den % num, 0, "{num}/{den}");
        }
    }
}
