//! `powf`, `atan2` and `hypot` are not rounded the same way everywhere: Rust takes them
//! from the C library of the system, and in the browser from its own. The review then
//! differed in the last digit between the two. So I calculate in f64 and round once
//! at the end. An f64 result that is off in its last digit almost never changes the
//! f32 that comes out. Square roots are exact by the standard, so they are fine.

pub fn powf(x: f32, y: f32) -> f32 {
    f64::from(x).powf(y.into()) as f32
}

pub fn atan2_degrees(y: f32, x: f32) -> f32 {
    f64::from(y).atan2(x.into()).to_degrees() as f32
}

pub fn hypot(x: f32, y: f32) -> f32 {
    (f64::from(x) * f64::from(x) + f64::from(y) * f64::from(y)).sqrt() as f32
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn known_values() {
        assert_eq!(powf(2.0, 0.5), std::f32::consts::SQRT_2);
        assert_eq!(atan2_degrees(1.0, 1.0), 45.0);
        assert_eq!(atan2_degrees(0.0, -1.0), 180.0);
        assert_eq!(hypot(3.0, -4.0), 5.0);
    }
}
