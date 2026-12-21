//! Part `c`: must not depend on `a`, and does.

pub fn g() -> u32 {
    let _ = alpha::api::make(1);
    0
}
